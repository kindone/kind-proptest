//! Concurrency testing through the public API: several threads hammer one
//! shared, synchronised structure, and a final-state invariant is checked.

use kind_proptest::prelude::*;
use std::sync::Mutex;

// --- Execution budgets ------------------------------------------------------
// A concurrency run spawns `runs × retries × threads` OS threads, so budgets
// are kept modest here; scale them up locally to chase rarer interleavings.
const CC_THREADS: usize = 4;
const CC_RUNS: usize = 20;
const CC_MAX_ACTIONS: usize = 10;
// A correctly-synchronised SUT reproduces on the first attempt; a real race is
// probabilistic, so it needs many attempts before the losing schedule occurs.
const CC_RETRIES_OK: usize = 6;
const CC_RETRIES_RACY: usize = 40;
// Fixed action count for the race test — enough concurrent ops to contend.
const CC_RACE_ACTIONS: usize = 8;

// Feature:  a correctly-locked structure keeps every concurrent operation.
// Spec:     ∀ seed, ∀ interleaving: a Mutex<Vec<u8>> pushed from several threads
//           ends with exactly as many elements as pushes were issued, and never
//           corrupts (no panic). A shared counter tracks the issued pushes.
// @type:    concurrency  @quality: thread-safety / consistency
#[test]
fn mutex_vec_keeps_every_concurrent_push() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let issued = Arc::new(AtomicUsize::new(0));
    let issued_action = issued.clone();
    let issued_check = issued.clone();

    concurrent(
        {
            let issued = issued.clone();
            move || {
                issued.store(0, Ordering::SeqCst);
                Mutex::new(Vec::<u8>::new())
            }
        },
        move || {
            let issued = issued_action.clone();
            int_range(0u8, 255).map(move |&v| {
                let issued = issued.clone();
                CcAction::new(format!("push({v})"), move |m: &Mutex<Vec<u8>>| {
                    issued.fetch_add(1, Ordering::SeqCst);
                    m.lock().unwrap().push(v);
                })
            })
        },
    )
    .threads(CC_THREADS)
    .action_count(0, CC_MAX_ACTIONS)
    .retries(CC_RETRIES_OK)
    .postcheck(move |m: &Mutex<Vec<u8>>| {
        let want = issued_check.load(Ordering::SeqCst);
        assert_eq!(m.lock().unwrap().len(), want, "lost a push");
    })
    .seed(1)
    .runs(CC_RUNS)
    .run();
}

// Feature:  a correctly-locked structure linearizes to a sequential model.
// Spec:     ∀ seed, ∀ interleaving: a Mutex<BTreeMap> under commutative
//           per-key additions ends equal — key for key, value for value — to
//           the model built by summing the same additions in any order. This is
//           a full-state model comparison, not just a scalar count: any lost,
//           duplicated, or mis-applied update makes the final map differ.
// @type:    concurrency  @quality: consistency (model comparison)
#[test]
fn concurrent_additive_map_matches_sequential_model() {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    type Map = Mutex<BTreeMap<u8, u8>>;
    // Every addition issued across all threads, so the model can be rebuilt.
    let log: Arc<Mutex<Vec<(u8, u8)>>> = Arc::new(Mutex::new(Vec::new()));
    let log_init = log.clone();
    let log_action = log.clone();
    let log_check = log.clone();

    concurrent(
        move || {
            log_init.lock().unwrap().clear();
            Mutex::new(BTreeMap::<u8, u8>::new())
        },
        move || {
            let log = log_action.clone();
            // few keys => lots of contention on the same entries
            tuple((int_range(0u8, 5), int_range(1u8, 9))).map(move |&(k, d)| {
                let log = log.clone();
                CcAction::new(format!("add({k},{d})"), move |m: &Map| {
                    {
                        let mut g = m.lock().unwrap();
                        let e = g.entry(k).or_insert(0);
                        *e = e.wrapping_add(d);
                    }
                    log.lock().unwrap().push((k, d));
                })
            })
        },
    )
    .threads(CC_THREADS)
    .action_count(0, CC_MAX_ACTIONS)
    .retries(CC_RETRIES_OK)
    .postcheck(move |m: &Map| {
        // Commutative sum of all issued additions, in log order — the result is
        // order-independent, so it is a valid oracle for any interleaving.
        let mut model = BTreeMap::<u8, u8>::new();
        for (k, d) in log_check.lock().unwrap().iter() {
            let e = model.entry(*k).or_insert(0);
            *e = e.wrapping_add(*d);
        }
        assert_eq!(
            *m.lock().unwrap(),
            model,
            "diverged from the commutative-sum model"
        );
    })
    .seed(2)
    .runs(CC_RUNS)
    .run();
}

// Feature:  a genuine data race is found through the public API and the report
//           names the concurrent schedule that triggered it.
// Spec:     a non-atomic read-modify-write loses updates under contention, so
//           `.check()` returns an error whose report carries the invariant
//           message and lists the front sequence plus one rear per thread.
// @type:    concurrency  @quality: bug-finding / diagnostics
#[test]
fn concurrent_data_race_is_found_and_reported() {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    let issued = Arc::new(AtomicU64::new(0));
    let issued_action = issued.clone();
    let issued_check = issued.clone();

    let failure = concurrent(
        {
            let issued = issued.clone();
            move || {
                issued.store(0, Ordering::SeqCst);
                AtomicU64::new(0)
            }
        },
        move || {
            let issued = issued_action.clone();
            just(CcAction::new("inc", move |a: &AtomicU64| {
                issued.fetch_add(1, Ordering::SeqCst);
                // non-atomic RMW with a widened window: safe Rust, wrong sync
                let v = a.load(Ordering::Relaxed);
                std::thread::yield_now();
                a.store(v + 1, Ordering::Relaxed);
            }))
        },
    )
    .threads(CC_THREADS)
    .action_count(CC_RACE_ACTIONS, CC_RACE_ACTIONS)
    .retries(CC_RETRIES_RACY)
    .postcheck(move |a: &AtomicU64| {
        let want = issued_check.load(Ordering::SeqCst);
        assert_eq!(
            a.load(Ordering::Relaxed),
            want,
            "lost an increment to a race"
        );
    })
    .seed(7)
    .runs(CC_RUNS)
    .check()
    .unwrap_err();

    assert!(
        failure.message.contains("lost an increment"),
        "report lacks the invariant: {failure}"
    );
    assert_eq!(
        failure.rears.len(),
        CC_THREADS,
        "report should list one rear sequence per thread: {failure}"
    );
    assert!(
        format!("{failure}").contains("thread"),
        "report should describe the per-thread schedule: {failure}"
    );
}
