use core::alloc::Layout;
use core::mem::MaybeUninit;

use lake::{Full, Lake, LakeView};

#[test]
fn a_new_lake_is_empty() {
    let lake = Lake::new(128);
    assert_eq!(lake.capacity(), 128);
    assert_eq!(lake.used(), 0);
    assert_eq!(lake.remaining(), 128);
    assert!(lake.is_empty());
}

#[test]
fn values_stay_where_they_were_put() {
    let lake = Lake::new(4096);
    let a = lake.alloc(1u8);
    let b = lake.alloc(0x0102_0304_0506_0708u64);
    let c = lake.alloc(u128::MAX - 7);
    let d = lake.alloc([3u16; 5]);
    let e = lake.alloc((true, 'x', -1.5f32));
    *a += 1;
    assert_eq!(*a, 2);
    assert_eq!(*b, 0x0102_0304_0506_0708);
    assert_eq!(*c, u128::MAX - 7);
    assert_eq!(*d, [3; 5]);
    assert_eq!(*e, (true, 'x', -1.5));
}

#[test]
fn everything_is_aligned() {
    #[repr(align(64))]
    struct Line([u8; 64]);
    #[repr(align(4096))]
    struct Page(u8);

    let lake = Lake::new(64 * 1024);
    for _ in 0..3 {
        let byte = lake.alloc(7u8);
        let word = lake.alloc(7u64);
        let line = lake.alloc(Line([1; 64]));
        let page = lake.alloc(Page(9));
        assert_eq!(*byte, 7);
        assert_eq!(word as *const u64 as usize % align_of::<u64>(), 0);
        assert_eq!(line as *const Line as usize % 64, 0);
        assert_eq!(page as *const Page as usize % 4096, 0);
        assert_eq!((line.0[63], page.0), (1, 9));
    }
}

#[test]
fn allocations_do_not_overlap() {
    let n = if cfg!(miri) { 64 } else { 1000 };
    let lake = Lake::new(n * 16);
    let all: Vec<&mut u32> = (0..n as u32).map(|i| lake.alloc(i)).collect();
    for (i, x) in all.iter().enumerate() {
        assert_eq!(**x, i as u32);
    }
    let mut addrs: Vec<usize> = all.iter().map(|x| &**x as *const u32 as usize).collect();
    addrs.sort_unstable();
    assert!(addrs.windows(2).all(|w| w[1] - w[0] >= 4));
}

#[test]
fn zero_sized_things_take_no_room() {
    let lake = Lake::new(64);
    lake.alloc(());
    lake.alloc([0u64; 0]);
    let units = lake.alloc_slice_copy(&[(); 5]);
    assert_eq!(units.len(), 5);
    assert_eq!(lake.alloc_slice_uninit::<u32>(0).len(), 0);
    assert_eq!(lake.alloc_str(""), "");
    assert!(lake.is_empty());
}

#[test]
fn a_dry_lake_holds_only_nothing() {
    let lake = Lake::new(0);
    assert_eq!(lake.capacity(), 0);
    lake.alloc(());
    assert_eq!(lake.try_alloc(1u8), Err(Full));
    assert_eq!(lake.try_alloc_str("x"), Err(Full));
    assert_eq!(lake.droplet().try_write(b"x"), Err(Full));
}

#[test]
fn try_alloc_says_no_and_takes_nothing() {
    let lake = Lake::new(16);
    assert!(lake.try_alloc(1u64).is_ok());
    assert!(lake.try_alloc(1u8).is_ok());
    let used = lake.used();
    assert_eq!(lake.try_alloc(1u64), Err(Full));
    assert_eq!(lake.try_alloc_slice_copy(&[1u8; 8]), Err(Full));
    assert_eq!(lake.try_alloc_layout(Layout::new::<[u8; 8]>()), Err(Full));
    assert_eq!(lake.used(), used);
    // It still fits what fits.
    assert_eq!(*lake.try_alloc_slice_copy(&[5u8; 7]).unwrap(), [5; 7]);
    assert_eq!(lake.remaining(), 0);
}

#[test]
#[should_panic(expected = "the lake is full: asked for 8 bytes, 4 left")]
fn alloc_panics_when_full() {
    let lake = Lake::new(12);
    lake.alloc(1u64);
    lake.alloc(1u64);
}

#[test]
#[should_panic(expected = "the lake is full")]
fn a_huge_slice_does_not_wrap_around() {
    let lake = Lake::new(64);
    lake.alloc_slice_uninit::<u64>(usize::MAX / 4);
}

#[test]
#[should_panic(expected = "the lake is full")]
fn a_huge_split_does_not_wrap_around() {
    let lake = Lake::new(64);
    lake.split(usize::MAX);
}

#[test]
#[should_panic(expected = "the lake is full")]
fn a_huge_layout_does_not_wrap_around() {
    let lake = Lake::new(64);
    lake.alloc(1u8);
    let size = isize::MAX as usize - 63;
    lake.alloc_layout(Layout::from_size_align(size, 64).unwrap());
}

/// Thousands of random sizes and alignments over a buffer that starts at
/// every offset, against the obvious way to do it: round the position up,
/// add the size, see if it fits.
#[test]
fn bump_agrees_with_the_obvious_way() {
    let rounds = if cfg!(miri) { 300 } else { 50_000 };
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let mut buf = [MaybeUninit::<u8>::uninit(); 1024 + 64];
    for offset in 0..64 {
        let len = 1024 - (next() % 64) as usize;
        let view = LakeView::new(&mut buf[offset..offset + len]);
        let start = view.alloc_layout(Layout::new::<()>()).as_ptr() as usize;
        let end = start + len;
        let mut pos = start;
        for _ in 0..rounds / 64 {
            let align = 1usize << (next() % 8);
            let size = match next() % 4 {
                0 => align * (next() % 4) as usize,
                1 => (next() % 40) as usize,
                2 => (next() % 400) as usize,
                _ => align * (next() % 64) as usize,
            };
            let layout = Layout::from_size_align(size, align).unwrap();
            let at = (pos + align - 1) & !(align - 1);
            let fits = at + size <= end;
            match view.try_alloc_layout(layout) {
                Ok(p) => {
                    assert!(fits, "{size} {align} at {pos:#x} should not fit");
                    assert_eq!(p.as_ptr() as usize, at, "{size} {align}");
                    pos = at + size;
                }
                Err(Full) => assert!(!fits, "{size} {align} at {pos:#x} should fit"),
            }
            assert_eq!(view.used(), pos - start);
        }
    }
}

#[test]
fn slices_of_every_short_length() {
    let lake = Lake::new(64 * 1024);
    let bytes: Vec<u8> = (0..200u8).collect();
    let words: Vec<u32> = (0..100u32).map(|i| i.wrapping_mul(0x9E37_79B9)).collect();
    for len in 0..bytes.len() {
        assert_eq!(lake.alloc_slice_copy(&bytes[..len]), &bytes[..len]);
    }
    for len in 0..words.len() {
        let copy = lake.alloc_slice_copy(&words[..len]);
        assert_eq!(copy, &words[..len]);
        assert_eq!(copy.as_ptr() as usize % 4, 0);
    }
}

#[test]
fn slices_with_padding_and_pointers_are_copied_whole() {
    let lake = Lake::new(4096);
    // (u8, u16) has a byte of padding, which must stay uninitialized.
    let padded: Vec<(u8, u16)> = (0..9).map(|i| (i as u8, i * 300)).collect();
    for len in 0..padded.len() {
        assert_eq!(lake.alloc_slice_copy(&padded[..len]), &padded[..len]);
    }
    // References keep pointing where they pointed.
    let words = ["still", "peaceful", "lake", "not", "a", "swampy", "heap"];
    for len in 0..words.len() {
        assert_eq!(lake.alloc_slice_copy(&words[..len]), &words[..len]);
    }
}

#[test]
fn clone_fill_and_uninit() {
    #[derive(Clone, Debug, PartialEq)]
    struct Pebble {
        weight: u32,
        name: &'static str,
    }

    let lake = Lake::new(4096);
    let pebbles = [
        Pebble {
            weight: 3,
            name: "flat",
        },
        Pebble {
            weight: 5,
            name: "round",
        },
    ];
    assert_eq!(lake.alloc_slice_clone(&pebbles), &pebbles);

    let squares = lake.alloc_slice_fill_with(10, |i| i * i);
    assert_eq!(squares.iter().sum::<usize>(), 285);

    let room = lake.alloc_slice_uninit::<u16>(4);
    for (i, slot) in room.iter_mut().enumerate() {
        slot.write(i as u16 * 2);
    }
    // SAFETY: all four were written.
    let room = unsafe { &*(room as *const [MaybeUninit<u16>] as *const [u16]) };
    assert_eq!(room, [0, 2, 4, 6]);

    let one = lake.alloc_uninit::<u64>();
    one.write(77);
    // SAFETY: written just now.
    assert_eq!(unsafe { one.assume_init() }, 77);
}

#[test]
fn big_values_are_made_in_place() {
    let lake = Lake::new(64 * 1024);
    let table = lake.alloc_with(|| [7u64; 1024]);
    assert!(table.iter().all(|&x| x == 7));
    assert_eq!(lake.used(), 8 * 1024);
}

#[test]
fn strings_and_layouts() {
    let lake = Lake::new(1024);
    let s = lake.alloc_str("Grace Hopper");
    s.make_ascii_uppercase();
    assert_eq!(s, "GRACE HOPPER");
    assert_eq!(lake.try_alloc_str("ünïcödé").unwrap(), "ünïcödé");

    let p = lake.alloc_layout(Layout::from_size_align(24, 32).unwrap());
    assert_eq!(p.as_ptr() as usize % 32, 0);
    // SAFETY: 24 bytes of ours.
    unsafe { p.as_ptr().write_bytes(0xAB, 24) };
}

#[test]
fn unchecked_after_one_check() {
    let lake = Lake::new(1024);
    let n = 16;
    assert!(lake.remaining() >= n * 8 + 8);
    let mut sum = 0;
    for i in 0..n as u64 {
        // SAFETY: room for all of them was checked above.
        sum += *unsafe { lake.alloc_unchecked(i) };
    }
    assert_eq!(sum, 120);
}

#[test]
fn reset_gives_the_same_memory_again() {
    let mut lake = Lake::new(256);
    let first = lake.alloc(1u64) as *const u64 as usize;
    lake.alloc_str("hello");
    assert!(!lake.is_empty());
    lake.reset();
    assert!(lake.is_empty());
    let again = lake.alloc(2u64) as *const u64 as usize;
    assert_eq!(first, again);
}

#[test]
fn snapshot_and_rewind() {
    let mut lake = Lake::new(1024);
    lake.alloc(1u32);
    let mark = lake.snapshot();
    let used = lake.used();
    lake.alloc([0u8; 100]);
    lake.alloc_str("thrown away");
    assert!(lake.used() > used);
    lake.rewind(mark);
    assert_eq!(lake.used(), used);
    assert_eq!(lake.snapshot(), mark);
}

#[test]
#[should_panic(expected = "rewind to a snapshot of another lake")]
fn rewind_to_another_lake_panics() {
    let one = Lake::new(64);
    let mut other = Lake::new(64);
    // One byte in, so that the mark cannot be the other lake's end even
    // if the two buffers happen to lie side by side.
    one.alloc(1u8);
    let mark = one.snapshot();
    other.rewind(mark);
}

#[test]
fn scope_takes_everything_back() {
    let mut lake = Lake::new(1024);
    lake.alloc(1u8);
    let used = lake.used();
    let total = lake.scope(|lake| {
        let a = lake.alloc_slice_fill_with(10, |i| i as u64);
        let b = lake.alloc_str("scratch");
        a.iter().sum::<u64>() + b.len() as u64
    });
    assert_eq!(total, 52);
    assert_eq!(lake.used(), used);
}

#[test]
fn a_split_is_a_lake_of_its_own() {
    let lake = Lake::new(4096);
    lake.alloc(1u8);
    let mut view = lake.split(1000);
    let after_split = lake.used();
    assert_eq!(view.capacity(), 1000);
    assert!(view.is_empty());
    for _ in 0..5 {
        view.alloc_str("tributary");
        view.alloc(3u64);
        assert!(!view.is_empty());
        view.reset();
    }
    assert_eq!(lake.used(), after_split);

    // Splits of splits.
    let inner = view.split(100);
    assert_eq!(*inner.alloc(9u32), 9);
    assert_eq!(inner.try_alloc([0u8; 101]), Err(Full));
    assert_eq!(view.used(), 100);
}

#[test]
fn a_view_over_the_stack() {
    let mut buf = [MaybeUninit::uninit(); 256];
    let mut view = LakeView::new(&mut buf);
    let p = view.alloc((1.5f64, -2.0f64));
    assert_eq!(*p, (1.5, -2.0));
    // A byte array can sit anywhere, so the floats may have needed some
    // padding first: 16 bytes and up to 7 more.
    let used = view.used();
    assert!((16..24).contains(&used), "{used}");
    let mark = view.snapshot();
    view.alloc_slice_copy(&[1u8; 50]);
    view.rewind(mark);
    assert_eq!(view.used(), used);
    let mut d = view.droplet();
    d.push_str("on the stack");
    assert_eq!(d.finish(), b"on the stack");
    view.reset();
    assert!(view.is_empty());
}

#[test]
fn debug_says_how_full() {
    let lake = Lake::new(64);
    lake.alloc(1u64);
    assert_eq!(format!("{lake:?}"), "Lake(8 of 64 bytes used)");
    let view = lake.split(16);
    assert_eq!(format!("{view:?}"), "LakeView(0 of 16 bytes used)");
    assert_eq!(Full.to_string(), "the lake is full");
}

#[test]
fn lakes_move_between_threads() {
    fn send<T: Send>(_: &T) {}
    let mut lake = Lake::new(64);
    send(&lake);
    let lake = std::thread::spawn(move || {
        lake.alloc(5u64);
        lake.reset();
        lake
    })
    .join()
    .unwrap();
    assert!(lake.is_empty());
}

#[test]
fn fbc_hands_out_a_static() {
    use std::sync::OnceLock;

    struct Config {
        workers: usize,
    }
    // Kept in a static, as such things are: then even Miri sees that the
    // memory is still in use, and not leaked.
    static CONFIG: OnceLock<&'static Config> = OnceLock::new();

    let config: &'static mut Config = lake::FBC!(Config { workers: 4 });
    config.workers *= 2;
    CONFIG.set(config).ok();
    std::thread::spawn(|| assert_eq!(CONFIG.get().unwrap().workers, 8))
        .join()
        .unwrap();
}
