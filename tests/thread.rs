use lake::{DEFAULT_SIZE, thread_lake_init, with_lake};

#[test]
fn every_call_starts_empty() {
    for i in 0..3u64 {
        let used = with_lake(|lake| {
            assert!(lake.is_empty());
            assert_eq!(lake.capacity(), DEFAULT_SIZE);
            lake.alloc(i);
            lake.alloc_str("request");
            lake.used()
        });
        assert_eq!(used, 15);
    }
}

#[test]
fn init_changes_the_size() {
    std::thread::spawn(|| {
        thread_lake_init(1 << 20);
        assert_eq!(with_lake(|lake| lake.capacity()), 1 << 20);
    })
    .join()
    .unwrap();
}

#[test]
fn threads_have_lakes_of_their_own() {
    let handles: Vec<_> = (0..4u64)
        .map(|t| {
            std::thread::spawn(move || {
                with_lake(|lake| {
                    let mut d = lake.droplet();
                    d.push_str("thread ");
                    d.write_u64(t);
                    d.finish().to_vec()
                })
            })
        })
        .collect();
    for (t, h) in handles.into_iter().enumerate() {
        assert_eq!(h.join().unwrap(), format!("thread {t}").into_bytes());
    }
}

#[test]
#[should_panic(expected = "with_lake inside with_lake")]
fn nested_calls_panic() {
    with_lake(|_| with_lake(|_| ()));
}

#[test]
fn a_panic_inside_leaves_the_lake_usable() {
    let r = std::panic::catch_unwind(|| with_lake(|_| panic!("boom")));
    assert!(r.is_err());
    assert_eq!(with_lake(|lake| lake.alloc(5u8).to_owned()), 5);
}
