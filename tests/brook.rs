use core::mem::MaybeUninit;
use std::borrow::Cow;

use lake::{Full, Lake, LakeView, Sea};

#[test]
fn on_top_it_grows_in_place_and_gives_the_rest_back() {
    let lake = Lake::new(1 << 16);
    let mut b = lake.brook();
    let first = b.as_ptr();
    for i in 0..1000u64 {
        b.push(i);
    }
    assert_eq!(b.len(), 1000);
    // Doubled every time it ran out, and never moved: the room it has is
    // all it took.
    assert_eq!(b.as_ptr(), first);
    assert_eq!(b.capacity(), 1024);
    assert_eq!(lake.used(), 1024 * 8);
    let all = b.finish();
    assert!(all.iter().copied().eq(0..1000));
    assert_eq!(lake.used(), 8000);
}

#[test]
fn others_go_above_its_room() {
    let lake = Lake::new(4096);
    let mut b = lake.brook();
    b.push(1u32);
    let room = b.capacity();
    let first = b.as_ptr();
    let word = lake.alloc_str("above");
    for i in 2..=room as u32 {
        b.push(i);
    }
    // All in the room it had: not a single move.
    assert_eq!(b.as_ptr(), first);
    b.push(room as u32 + 1);
    // Out of room, and not on top: up it goes, with twice the room.
    assert_ne!(b.as_ptr(), first);
    assert_eq!(b.capacity(), room * 2);
    assert!(b.iter().copied().eq(1..=room as u32 + 1));
    assert_eq!(&*word, "above");
}

#[test]
fn values_are_aligned() {
    let lake = Lake::new(4096);
    lake.alloc(1u8);
    let mut b = lake.brook();
    b.push(7u64);
    // 8 on most machines, 4 on 32-bit Linux.
    assert_eq!(b.as_ptr() as usize % align_of::<u64>(), 0);

    #[derive(Clone, Copy, Debug, PartialEq)]
    #[repr(align(64))]
    struct Line(u8);
    let mut lines = lake.brook();
    lake.alloc(1u8);
    for i in 0..10 {
        lines.push(Line(i));
        assert_eq!(lines.as_ptr() as usize % 64, 0);
    }
    assert!(lines.iter().enumerate().all(|(i, l)| l.0 == i as u8));
}

#[test]
fn a_brook_moves_up_past_other_allocations() {
    let lake = Lake::new(1 << 16);
    let mut b = lake.brook();
    b.extend_from_slice(&[1u32, 2, 3]);
    let marker = lake.alloc_str("in between");
    b.push(4);
    let other = lake.alloc(99u16);
    b.extend([5, 6]);
    assert_eq!(&*b, &[1, 2, 3, 4, 5, 6]);
    assert_eq!(&*marker, "in between");
    assert_eq!(*other, 99);
}

#[test]
fn a_brook_in_a_sea_never_runs_dry() {
    let n = if cfg!(miri) { 3000 } else { 100_000 };
    let sea = Sea::new();
    let mut b = sea.brook();
    for i in 0..n as u64 {
        b.push(i);
    }
    let all = b.finish();
    assert!(all.iter().copied().eq(0..n as u64));
    assert!(sea.capacity() >= n * 8);

    #[derive(Clone, Copy)]
    #[repr(align(128))]
    struct Wide(u64);
    let mut w = sea.brook();
    for i in 0..(n / 10) as u64 {
        w.push(Wide(i));
        assert_eq!(w.as_ptr() as usize % 128, 0);
    }
    assert!(w.iter().enumerate().all(|(i, x)| x.0 == i as u64));
}

#[test]
fn dropped_on_top_it_gives_the_room_back() {
    let lake = Lake::new(4096);
    let mut b = lake.brook();
    b.extend_from_slice(&[0u64; 32]);
    assert_eq!(lake.used(), 256);
    drop(b);
    assert_eq!(lake.used(), 0);

    let mut b = lake.brook();
    b.extend_from_slice(&[0u64; 32]);
    lake.alloc(1u8);
    drop(b);
    assert_eq!(lake.used(), 257);
}

#[test]
fn pop_truncate_clear_and_shrink() {
    let lake = Lake::new(4096);
    let mut b = lake.brook();
    b.extend(0..10u32);
    let room = lake.used();
    assert_eq!(room, b.capacity() * 4);
    assert_eq!(b.pop(), Some(9));
    b.truncate(4);
    assert_eq!(&*b, &[0, 1, 2, 3]);
    b.truncate(100);
    assert_eq!(b.len(), 4);
    // The room stays the brook's until it is given back.
    assert_eq!(lake.used(), room);
    b.shrink_to_fit();
    assert_eq!(lake.used(), 16);
    b.clear();
    assert!(b.is_empty());
    assert_eq!(b.pop(), None);
    b.shrink_to_fit();
    assert_eq!(lake.used(), 0);
    b.push(5);
    assert_eq!(&*b, &[5]);
}

#[test]
fn extending_from_iterators_and_references() {
    let lake = Lake::new(4096);
    let mut b = lake.brook();
    b.extend((1..=3).map(|i| i * 10));
    b.extend(&[40u16, 50]);
    b.extend_from_slice(&[60, 70]);
    assert_eq!(&*b, &[10, 20, 30, 40, 50, 60, 70]);
    b[0] = 11;
    b.as_mut_slice()[1] = 21;
    assert_eq!(b.as_slice()[..2], [11, 21]);
    assert_eq!(format!("{b:?}"), "Brook([11, 21, 30, 40, 50, 60, 70])");
}

#[test]
fn a_full_lake_says_so() {
    let mut buf = [MaybeUninit::uninit(); 64];
    let view = LakeView::new(&mut buf);
    let mut b = view.brook::<u8>();
    for i in 0..64 {
        assert_eq!(b.try_push(i), Ok(()));
    }
    assert_eq!(b.try_push(64), Err(Full));
    assert_eq!(b.try_reserve(1), Err(Full));
    assert_eq!(b.try_reserve(usize::MAX), Err(Full));
    assert_eq!(b.capacity(), 64);
    assert_eq!(b.len(), 64);

    let dry = Lake::new(0);
    let mut d = dry.brook::<u64>();
    assert_eq!(d.try_push(1), Err(Full));
    assert!(d.is_empty());
}

#[test]
#[should_panic(expected = "the lake is full")]
fn pushing_into_a_full_lake_panics() {
    let lake = Lake::new(16);
    let mut b = lake.brook();
    for i in 0..3u64 {
        b.push(i);
    }
}

#[test]
#[should_panic(expected = "the lake is full")]
fn reserving_too_much_panics() {
    let lake = Lake::new(16);
    lake.brook::<u32>().reserve(5);
}

#[test]
fn zero_sized_values_take_no_room() {
    let lake = Lake::new(64);
    let mut b = lake.brook();
    for _ in 0..1000 {
        b.push(());
    }
    assert_eq!(b.len(), 1000);
    assert_eq!(b.pop(), Some(()));
    assert_eq!(lake.used(), 0);
    assert_eq!(b.finish().len(), 999);
}

#[test]
fn writing_into_the_spare_room() {
    let lake = Lake::new(4096);
    let mut b = lake.brook::<u32>();
    b.reserve(8);
    let spare = b.spare_capacity_mut();
    assert!(spare.len() >= 8);
    for (i, slot) in spare[..8].iter_mut().enumerate() {
        slot.write(i as u32 * 3);
    }
    // SAFETY: eight values written just now.
    unsafe { b.set_len(8) };
    assert_eq!(&*b, &[0, 3, 6, 9, 12, 15, 18, 21]);
    assert_eq!(lake.used(), b.capacity() * 4);
    // Allocated above: the room left is still the brook's.
    let above = lake.alloc(0xFFu8);
    let cap = b.capacity();
    let left = b.spare_capacity_mut();
    assert_eq!(left.len(), cap - 8);
    left[0].write(99);
    // SAFETY: one more written.
    unsafe { b.set_len(9) };
    assert_eq!(b[8], 99);
    assert_eq!(*above, 0xFF);
}

#[test]
fn values_that_are_cloned_not_copied() {
    let lake = Lake::new(4096);
    let mut b = lake.brook();
    for word in ["lake", "sea", "brook"] {
        b.push(Cow::Borrowed(word));
    }
    b.push(Cow::Borrowed("droplet"));
    assert_eq!(b.join(" "), "lake sea brook droplet");
}

#[test]
fn brooks_droplets_and_allocations_take_turns() {
    // A little random program against a model: three brooks, a droplet
    // and plain allocations, in turns. Nothing may land on anything else.
    let rounds = if cfg!(miri) { 300 } else { 5000 };
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for sea_or_lake in [true, false] {
        let sea = Sea::with_capacity(256);
        let lake = Lake::new(1 << 20);
        let (mut a, mut b, mut c, mut d) = if sea_or_lake {
            (sea.brook(), sea.brook(), sea.brook(), sea.droplet())
        } else {
            (lake.brook(), lake.brook(), lake.brook(), lake.droplet())
        };
        let (mut ma, mut mb, mut mc, mut md) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut plain = Vec::new();
        for _ in 0..rounds {
            let r = next();
            let v = r >> 8;
            match r % 6 {
                0 => {
                    a.push(v as u8);
                    ma.push(v as u8);
                }
                1 => {
                    b.push(v as u32);
                    mb.push(v as u32);
                }
                2 => {
                    c.push(v);
                    mc.push(v);
                }
                3 => {
                    d.write_u64(v % 1000);
                    md.extend_from_slice((v % 1000).to_string().as_bytes());
                }
                4 => {
                    let x: &u64 = if sea_or_lake {
                        sea.alloc(v)
                    } else {
                        lake.alloc(v)
                    };
                    plain.push((x, v));
                }
                _ => {
                    if r % 7 == 0 {
                        a.pop();
                        ma.pop();
                    } else {
                        c.truncate(c.len() / 2);
                        mc.truncate(mc.len() / 2);
                    }
                }
            }
        }
        assert_eq!(&*a, &ma[..]);
        assert_eq!(&*b, &mb[..]);
        assert_eq!(&*c, &mc[..]);
        assert_eq!(d.as_bytes(), &md[..]);
        assert!(plain.iter().all(|(x, v)| **x == *v));
    }
}

#[test]
fn in_a_sea_it_moves_on_instead_of_crawling() {
    let mut sea = Sea::new();
    for round in 0..3 {
        let mut b = sea.brook();
        b.push(0u32);
        let first = b.as_ptr();
        for i in 1..1000 {
            b.push(i);
        }
        assert!(b.iter().copied().eq(0..1000));
        // The first round moves on to a chunk that holds it all, and
        // reset keeps that chunk: from then on, not a single move.
        if round > 0 {
            assert_eq!(b.as_ptr(), first, "round {round}");
        }
        drop(b);
        sea.reset();
    }
}

#[test]
fn in_a_lake_it_takes_what_is_left() {
    let lake = Lake::new(100);
    let mut b = lake.brook();
    for i in 0..25u32 {
        b.push(i);
    }
    // 16 values, then twice that did not fit: it took all 25 there were.
    assert_eq!(b.capacity(), 25);
    assert_eq!(b.try_push(25), Err(Full));
}
