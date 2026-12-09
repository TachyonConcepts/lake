use core::alloc::Layout;
use std::borrow::Cow;
use std::fmt::Write as _;

use lake::{Full, Sea};

#[test]
fn a_new_sea_is_empty() {
    let sea = Sea::new();
    assert!(sea.is_empty());
    assert_eq!(sea.used(), 0);
    assert!(sea.capacity() >= 4000);
    assert_eq!(sea.remaining(), sea.capacity());
}

#[test]
fn grows_past_the_first_chunk() {
    let n = if cfg!(miri) { 200 } else { 10_000 };
    let sea = Sea::with_capacity(64);
    let all: Vec<&mut u64> = (0..n as u64).map(|i| sea.alloc(i * 3)).collect();
    for (i, x) in all.iter().enumerate() {
        assert_eq!(**x, i as u64 * 3);
        assert_eq!(&**x as *const u64 as usize % 8, 0);
    }
    assert!(sea.capacity() >= n * 8);
    assert!(sea.used() >= n * 8);
    assert!(!sea.is_empty());
}

#[test]
fn every_kind_of_allocation_grows() {
    let sea = Sea::with_capacity(0);
    let a = sea.alloc_str("the first chunk holds nothing at all");
    let b = sea.alloc_slice_copy(&[7u32; 300]);
    let c = sea.alloc_slice_fill_with(500, |i| i as u16);
    // Cloned, not copied, and nothing on the heap: a sea runs no
    // destructors, and a `String` here would leak.
    let d = sea.alloc_slice_clone(&[Cow::Borrowed("x"), Cow::Borrowed("y")]);
    let e = sea.alloc_with(|| [9u8; 5000]);
    let f = sea.alloc_layout(Layout::from_size_align(10_000, 4096).unwrap());
    let g = sea.alloc_uninit::<[u64; 100]>();
    assert_eq!(&*a, "the first chunk holds nothing at all");
    assert!(b.iter().all(|&x| x == 7));
    assert_eq!(c[499], 499);
    assert_eq!(d[1], "y");
    assert!(e.iter().all(|&x| x == 9));
    assert_eq!(f.as_ptr() as usize % 4096, 0);
    g.write([1; 100]);
}

#[test]
fn reset_leaves_one_chunk_for_the_whole_round() {
    let mut sea = Sea::with_capacity(128);
    let n: u64 = if cfg!(miri) { 300 } else { 2000 };
    let round = |sea: &Sea, n: u64| {
        for i in 0..n {
            sea.alloc(i);
            sea.alloc_str("and a string");
        }
    };
    round(&sea, n);
    assert!(format!("{sea:?}").ends_with("chunks)"), "{sea:?}");
    let used = sea.used();
    sea.reset();
    assert!(sea.is_empty());
    assert!(format!("{sea:?}").ends_with(" 1 chunk)"), "{sea:?}");
    assert!(sea.remaining() >= used);
    // From now on a round like that fits in the one chunk, and so does a
    // smaller one: the sea stays as it is.
    let settled = sea.capacity();
    for k in [n, n / 2, n] {
        round(&sea, k);
        assert_eq!(sea.capacity(), settled);
        assert!(format!("{sea:?}").ends_with(" 1 chunk)"), "{sea:?}");
        sea.reset();
    }
}

#[test]
fn reset_keeps_a_big_enough_chunk() {
    // 4 KiB, then 8 KiB, which holds all of the 5,000 bytes: that one stays,
    // and nothing new is allocated.
    let mut sea = Sea::new();
    let first = sea.capacity();
    for i in 0..625u64 {
        sea.alloc(i);
    }
    let second = sea.capacity() - first;
    assert!(second > sea.used());
    sea.reset();
    assert_eq!(sea.capacity(), second);
}

#[test]
fn droplets_move_on_to_new_chunks() {
    let sea = Sea::with_capacity(16);
    let mut d = sea.droplet();
    let mut want = String::new();
    for i in 0..if cfg!(miri) { 300 } else { 5000 } {
        d.write_u64(i);
        d.push(b',');
        write!(want, "{i},").unwrap();
    }
    assert_eq!(d.as_bytes(), want.as_bytes());
    assert_eq!(d.finish(), want.as_bytes());
}

#[test]
fn droplets_and_allocations_take_turns_across_chunks() {
    let sea = Sea::with_capacity(32);
    let mut d = sea.droplet();
    let mut want = Vec::new();
    let mut others = Vec::new();
    for i in 0..if cfg!(miri) { 100 } else { 3000 } {
        d.push_str("ab");
        want.extend_from_slice(b"ab");
        others.push((sea.alloc(i as u32), i as u32));
        if i % 7 == 0 {
            others.push((&mut sea.alloc_slice_copy(&[i as u32; 40])[39], i as u32));
        }
    }
    assert_eq!(d.as_bytes(), &want[..]);
    for (x, v) in others {
        assert_eq!(*x, v);
    }
}

#[test]
fn a_droplet_dropped_in_an_old_chunk_gives_nothing_back() {
    let sea = Sea::with_capacity(64);
    let mut d = sea.droplet();
    d.push_str("on top of the first chunk");
    // This does not fit in the first chunk: the sea moves on.
    let big = sea.alloc_slice_copy(&[1u8; 1000]);
    let used = sea.used();
    drop(d);
    assert_eq!(sea.used(), used);
    assert!(big.iter().all(|&b| b == 1));
    let after = sea.alloc(5u8);
    assert_eq!(*after, 5);
}

#[test]
fn snapshot_and_rewind_across_chunks() {
    let mut sea = Sea::with_capacity(64);
    sea.alloc(1u64);
    let early = sea.snapshot();
    for i in 0..1000u64 {
        sea.alloc(i);
    }
    let capacity = sea.capacity();
    sea.rewind(early);
    assert_eq!(sea.used(), 8);
    assert!(sea.capacity() < capacity);
    // The spare is used for the next growth: no new chunk until it is full.
    for i in 0..1000u64 {
        assert_eq!(*sea.alloc(i), i);
    }
    sea.reset();
    assert!(sea.is_empty());
}

#[test]
fn rewind_in_the_same_chunk() {
    let mut sea = Sea::new();
    sea.alloc(1u32);
    let s = sea.snapshot();
    sea.alloc_str("gone soon");
    sea.rewind(s);
    assert_eq!(sea.used(), 4);
}

#[test]
#[should_panic(expected = "rewind to a snapshot of another sea")]
fn rewind_to_another_sea_panics() {
    let other = Sea::new();
    let mut sea = Sea::new();
    sea.rewind(other.snapshot());
}

#[test]
#[should_panic(expected = "rewind to a snapshot of another sea")]
fn rewind_to_a_chunk_let_go_of_panics() {
    let mut sea = Sea::with_capacity(64);
    let start = sea.snapshot();
    for i in 0..100u64 {
        sea.alloc(i);
    }
    let late = sea.snapshot();
    sea.alloc_slice_copy(&[0u8; 100_000]);
    sea.rewind(start);
    sea.alloc_slice_copy(&[0u8; 100_000]);
    sea.rewind(late);
}

#[test]
fn scope_takes_back_new_chunks_too() {
    let mut sea = Sea::with_capacity(256);
    let before = sea.capacity();
    let n = if cfg!(miri) { 2000 } else { 10_000 };
    let sum = sea.scope(|sea| {
        let big = sea.alloc_slice_fill_with(n, |i| i as u64);
        big.iter().sum::<u64>()
    });
    assert_eq!(sum, (n as u64) * (n as u64 - 1) / 2);
    assert!(sea.is_empty());
    assert_eq!(sea.capacity(), before);
    // And again: the spare chunk is enough this time.
    sea.scope(|sea| {
        sea.alloc_slice_fill_with(n, |i| i as u64);
    });
    assert!(sea.is_empty());
}

#[test]
#[should_panic(expected = "no sea holds")]
fn a_huge_slice_panics() {
    let sea = Sea::new();
    sea.alloc_slice_uninit::<u64>(usize::MAX / 4);
}

#[test]
#[should_panic(expected = "no sea holds")]
fn a_huge_layout_panics() {
    let sea = Sea::new();
    sea.alloc_layout(Layout::from_size_align(isize::MAX as usize - 63, 64).unwrap());
}

#[test]
fn try_says_no_only_to_the_impossible() {
    let sea = Sea::with_capacity(8);
    assert!(sea.try_alloc([0u8; 1000]).is_ok());
    assert!(sea.try_alloc_str("fine").is_ok());
    let huge = Layout::from_size_align(isize::MAX as usize - 63, 64).unwrap();
    assert_eq!(sea.try_alloc_layout(huge), Err(Full));
    let mut d = sea.droplet();
    assert!(d.try_write(&[1; 3000]).is_ok());
}

#[test]
fn a_split_from_a_sea() {
    let sea = Sea::with_capacity(100);
    let mut view = sea.split(10_000);
    for _ in 0..3 {
        view.alloc_slice_copy(&[3u8; 9000]);
        view.reset();
    }
    assert_eq!(view.capacity(), 10_000);
}

#[test]
fn unchecked_after_one_check() {
    let sea = Sea::new();
    assert!(sea.remaining() >= 10 * 8);
    for i in 0..10u64 {
        // SAFETY: room checked above.
        let x = unsafe { sea.alloc_unchecked(i) };
        assert_eq!(*x, i);
    }
}

#[test]
fn zero_sized_things_take_no_room() {
    let sea = Sea::with_capacity(0);
    sea.alloc(());
    sea.alloc_slice_copy::<()>(&[(); 1000]);
    assert!(sea.is_empty());
}

#[test]
fn debug_and_send() {
    fn send<T: Send>(_: &T) {}
    let sea = Sea::with_capacity(100);
    sea.alloc_slice_copy(&[0u8; 300]);
    send(&sea);
    let text = format!("{sea:?}");
    assert!(
        text.starts_with("Sea(") && text.ends_with("2 chunks)"),
        "{text}"
    );
    std::thread::spawn(move || drop(sea)).join().unwrap();
}

/// Random allocations, droplets, snapshots and rewinds over many chunks.
/// Every allocation is filled with its own pattern, and every one still
/// alive is checked at the end of each round: nothing may land on anything
/// else.
#[test]
fn nothing_lands_on_anything_else() {
    let rounds = if cfg!(miri) { 3 } else { 40 };
    let steps = if cfg!(miri) { 60 } else { 400 };
    let mut x = 0x0123_4567_89AB_CDEFu64;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let mut sea = Sea::with_capacity(32);
    for round in 0..rounds {
        if round % 2 == 1 {
            // Half of the rounds inside a scope, the rest reset at the end.
            let a = next();
            let b = next();
            sea.scope(|sea| one_round(sea, steps, a, b));
            assert!(sea.is_empty());
        } else {
            one_round(&sea, steps, next(), next());
            sea.reset();
        }
    }

    fn one_round(sea: &Sea, steps: usize, mut a: u64, b: u64) {
        let mut next = move || {
            a ^= a << 13;
            a ^= a >> 7;
            a ^= a << 17;
            a ^ b
        };
        let mut live: Vec<(&[u8], u8)> = Vec::new();
        let mut drops = Vec::new();
        let mut d = sea.droplet();
        let mut d_tag = 0u8;
        for step in 0..steps {
            let tag = (step % 251) as u8 + 1;
            match next() % 6 {
                0 | 1 => {
                    let len = (next() % 300) as usize;
                    let align = 1usize << (next() % 7);
                    let p = sea.alloc_layout(Layout::from_size_align(len, align).unwrap());
                    assert_eq!(p.as_ptr() as usize % align, 0);
                    // SAFETY: `len` fresh bytes.
                    let s = unsafe {
                        core::ptr::write_bytes(p.as_ptr(), tag, len);
                        core::slice::from_raw_parts(p.as_ptr(), len)
                    };
                    live.push((s, tag));
                }
                2 => {
                    let v = sea.alloc_slice_fill_with((next() % 64) as usize, |_| tag);
                    live.push((v, tag));
                }
                3 | 4 => {
                    if d_tag == 0 {
                        d_tag = tag;
                    }
                    let n = (next() % 200) as usize;
                    for _ in 0..n {
                        d.push(d_tag);
                    }
                }
                _ => {
                    let done = core::mem::replace(&mut d, sea.droplet());
                    if d_tag != 0 {
                        drops.push((done.finish(), d_tag));
                    }
                    d_tag = 0;
                }
            }
        }
        for (s, tag) in live.iter() {
            assert!(s.iter().all(|b| b == tag));
        }
        for (s, tag) in drops.iter() {
            assert!(s.iter().all(|b| b == tag));
        }
        assert!(d.as_bytes().iter().all(|&b| b == d_tag));
    }
}

#[test]
fn a_spare_too_small_goes_back() {
    let mut sea = Sea::new();
    let first = sea.capacity();
    let mark = sea.snapshot();
    for i in 0..2000u64 {
        sea.alloc(i);
    }
    // Back to the first chunk; the biggest of the newer ones is kept aside.
    sea.rewind(mark);
    assert_eq!(sea.capacity(), first);
    // Then more than that spare holds: it goes back, a new chunk comes in.
    let n = if cfg!(miri) { 40_000 } else { 100_000 };
    let big = sea.alloc_slice_fill_with(n, |i| i as u8);
    assert_eq!(big[n - 1], (n - 1) as u8);
    assert!(sea.capacity() >= first + n);
}

#[test]
#[should_panic(expected = "is too big")]
fn a_sea_too_big_to_start_with_panics() {
    Sea::with_capacity(usize::MAX);
}

#[test]
fn a_default_sea_is_a_new_one() {
    let sea = Sea::default();
    assert!(sea.is_empty());
    assert_eq!(sea.capacity(), Sea::new().capacity());
}
