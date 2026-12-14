//! Concurrency testing through the public API: several threads hammer one
//! shared, synchronised structure, and a final-state invariant is checked.

use kind_proptest::prelude::*;
use std::sync::Mutex;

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
    .threads(4)
    .action_count(0, 10)
    .retries(6)
    .postcheck(move |m: &Mutex<Vec<u8>>| {
        let want = issued_check.load(Ordering::SeqCst);
        assert_eq!(m.lock().unwrap().len(), want, "lost a push");
    })
    .seed(1)
    .runs(20)
    .run();
}
