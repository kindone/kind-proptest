use kind_proptest::prelude::*;

#[test]
fn passing_property_passes() {
    for_all(zip(integral::<i32>(), integral::<i32>()), |(a, b)| {
        a.wrapping_add(*b) == b.wrapping_add(*a)
    });
}

#[test]
fn integer_failure_shrinks_to_boundary() {
    let failure = Property::new()
        .seed(1)
        .check(integral::<i32>(), |x| *x < 100)
        .unwrap_err();
    assert_eq!(*failure.shrunk, 100);
}

#[test]
fn negative_failure_shrinks_to_boundary() {
    let failure = Property::new()
        .seed(2)
        .check(integral::<i32>(), |x| *x > -50)
        .unwrap_err();
    assert_eq!(*failure.shrunk, -50);
}

#[test]
fn vec_failure_shrinks_to_single_element() {
    let failure = Property::new()
        .seed(3)
        .check(vec_of(int_range(0i32, 1000), 0, 30), |v| {
            v.iter().all(|x| *x < 10)
        })
        .unwrap_err();
    assert_eq!(*failure.shrunk, vec![10]);
}

#[test]
fn vec_sum_failure_shrinks_small() {
    let failure = Property::new()
        .seed(4)
        .check(vec_of(int_range(0i32, 100), 0, 40), |v| {
            v.iter().sum::<i32>() < 150
        })
        .unwrap_err();
    assert_eq!(failure.shrunk.iter().sum::<i32>(), 150);
    assert!(failure.shrunk.len() <= 3, "got {:?}", failure.shrunk);
}

#[test]
fn panics_count_as_failures() {
    let failure = Property::new()
        .seed(5)
        .check(int_range(0u32, 50), |x| {
            assert!(*x < 7, "too big");
        })
        .unwrap_err();
    assert_eq!(*failure.shrunk, 7);
    assert!(failure.message.contains("too big"));
}

#[test]
fn result_returning_property() {
    let failure = Property::new()
        .seed(6)
        .check(int_range(0u8, 255), |x| -> Result<(), String> {
            if *x >= 200 {
                Err(format!("{x} too large"))
            } else {
                Ok(())
            }
        })
        .unwrap_err();
    assert_eq!(*failure.shrunk, 200);
}

#[test]
fn option_shrinks_to_none_first() {
    let failure = Property::new()
        .seed(7)
        .check(option_of(int_range(0i32, 10)), |_| false)
        .unwrap_err();
    assert_eq!(*failure.shrunk, None);
}

#[test]
fn same_seed_reproduces_failure() {
    let run = || {
        Property::new()
            .seed(99)
            .check(vec_of(integral::<i16>(), 0, 20), |v| v.len() < 8)
            .unwrap_err()
    };
    let (a, b) = (run(), run());
    assert_eq!(*a.original, *b.original);
    assert_eq!(*a.shrunk, *b.shrunk);
    assert_eq!(a.shrunk.len(), 8);
}

#[test]
fn flat_map_shrinks_reproducibly() {
    let g = int_range(1usize, 10).flat_map(|n| vec_of(int_range(0u8, 9), *n, *n));
    let failure = Property::new()
        .seed(8)
        .check(g, |v| v.len() < 4)
        .unwrap_err();
    assert_eq!(failure.shrunk.len(), 4);
}
