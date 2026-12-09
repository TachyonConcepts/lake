#![cfg(feature = "allocator-api2")]

use core::mem::MaybeUninit;

use allocator_api2::boxed::Box;
use allocator_api2::vec::Vec;
use hashbrown::HashMap;
use lake::{Lake, LakeView, Sea};

#[test]
fn a_vec_on_top_grows_in_place() {
    let lake = Lake::new(1 << 16);
    let mut v = Vec::new_in(&lake);
    for i in 0..1000u64 {
        v.push(i);
    }
    assert!(v.iter().copied().eq(0..1000));
    // Every time it doubled, it only got longer: no copy left behind.
    assert_eq!(lake.used(), v.capacity() * 8);
}

#[test]
fn a_vec_gives_its_memory_back_when_dropped_on_top() {
    let lake = Lake::new(4096);
    let before = lake.used();
    let mut v = Vec::with_capacity_in(100, &lake);
    v.extend_from_slice(&[7u32; 100]);
    assert_eq!(lake.used(), before + 400);
    drop(v);
    assert_eq!(lake.used(), before);
}

#[test]
fn a_vec_that_is_not_on_top_moves() {
    let lake = Lake::new(1 << 16);
    let mut v = Vec::with_capacity_in(4, &lake);
    v.extend_from_slice(&[1u16, 2, 3, 4]);
    let first = v.as_ptr();
    let marker = lake.alloc(0xAAu8);
    for i in 5..=100u16 {
        v.push(i);
    }
    assert_ne!(v.as_ptr(), first);
    assert!(v.iter().copied().eq(1..=100));
    assert_eq!(*marker, 0xAA);
    // The old place stays taken; it is not on top.
    drop(v);
    assert!(lake.used() > 8);
}

#[test]
fn shrinking_on_top_gives_the_tail_back() {
    let lake = Lake::new(4096);
    let mut v = Vec::with_capacity_in(256, &lake);
    v.extend_from_slice(&[1u8; 10]);
    assert_eq!(lake.used(), 256);
    v.shrink_to_fit();
    assert_eq!(lake.used(), 10);
    assert_eq!(&v[..], &[1u8; 10]);
}

#[test]
fn boxes_live_in_a_lake_too() {
    let lake = Lake::new(4096);
    let b = Box::new_in([3u64; 4], &lake);
    assert_eq!(*b, [3; 4]);
    assert_eq!(lake.used(), 32);
}

#[test]
fn a_hash_map_in_a_lake() {
    let n = if cfg!(miri) { 100 } else { 1000 };
    let lake = Lake::new(1 << 20);
    let mut m = HashMap::new_in(&lake);
    for i in 0..n {
        m.insert(i, i * i);
    }
    assert_eq!(m.len(), n);
    assert!((0..n).all(|i| m[&i] == i * i));
    assert!(lake.used() > 0);
}

#[test]
fn a_vec_in_a_sea_grows_across_chunks() {
    let n = if cfg!(miri) { 5000 } else { 100_000 };
    let sea = Sea::new();
    let mut v = Vec::new_in(&sea);
    for i in 0..n as u32 {
        v.push(i);
    }
    assert!(v.iter().copied().eq(0..n as u32));
    assert!(sea.capacity() >= n * 4);
    let mut m = HashMap::new_in(&sea);
    m.insert("key", 1);
    assert_eq!(m["key"], 1);
}

#[test]
fn a_full_view_says_no_instead_of_aborting() {
    let mut buf = [MaybeUninit::uninit(); 128];
    let view = LakeView::new(&mut buf);
    let mut v: Vec<u8, _> = Vec::new_in(&view);
    assert!(v.try_reserve(100).is_ok());
    v.extend_from_slice(&[9; 100]);
    assert!(v.try_reserve(1000).is_err());
    assert_eq!(v.len(), 100);
    assert!(v.iter().all(|&b| b == 9));
}

#[test]
fn alignment_is_kept() {
    #[derive(Clone, Copy)]
    #[repr(align(64))]
    struct Line([u8; 64]);

    let lake = Lake::new(1 << 16);
    lake.alloc(1u8);
    let mut v = Vec::new_in(&lake);
    for i in 0..50u8 {
        v.push(Line([i; 64]));
        assert_eq!(v.as_ptr() as usize % 64, 0);
    }
    assert!(v.iter().enumerate().all(|(i, l)| l.0[63] == i as u8));
}

#[test]
fn vecs_and_droplets_take_turns() {
    let lake = Lake::new(1 << 16);
    let mut v = Vec::new_in(&lake);
    let mut line = lake.droplet();
    for i in 0..100u32 {
        v.push(i);
        line.write_u64(i as u64);
        line.push(b' ');
    }
    assert!(v.iter().copied().eq(0..100));
    let text = line.finish_str().unwrap();
    assert!(text.starts_with("0 1 2 ") && text.ends_with("98 99 "));
}

#[test]
fn reset_after_the_borrows_end() {
    let mut lake = Lake::new(4096);
    {
        let mut v = Vec::new_in(&lake);
        v.extend_from_slice(&[1u64; 64]);
        core::mem::forget(v);
    }
    assert_eq!(lake.used(), 512);
    lake.reset();
    assert!(lake.is_empty());
}

#[cfg(feature = "allocator-api2-04")]
#[test]
fn allocator_api2_0_4_too() {
    let lake = Lake::new(4096);
    let mut v = allocator_api2_04::vec::Vec::new_in(&lake);
    v.extend_from_slice(&[1u32, 2, 3]);
    v.push(4);
    assert_eq!(&v[..], &[1, 2, 3, 4]);
    assert_eq!(lake.used(), v.capacity() * 4);
    let sea = Sea::new();
    let b = allocator_api2_04::boxed::Box::new_in(5u64, &sea);
    assert_eq!(*b, 5);
}
