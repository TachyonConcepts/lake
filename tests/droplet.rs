use core::fmt::Write as _;

use lake::{Full, Lake};

#[test]
fn grows_in_place() {
    let lake = Lake::new(1024);
    lake.alloc(1u8);
    let before = lake.used();
    let mut d = lake.droplet();
    assert!(d.is_empty());
    d.push_str("HTTP/1.1 200 OK\r\nContent-Length: ");
    d.write_u64(13);
    d.push_str("\r\n\r\n");
    d.write(b"Hello, World!");
    d.push(b'\n');
    assert_eq!(d.len(), 53);
    assert_eq!(lake.used(), before + 53);
    let start = d.as_bytes().as_ptr();
    let bytes = d.finish();
    assert_eq!(bytes.as_ptr(), start);
    assert_eq!(
        bytes,
        b"HTTP/1.1 200 OK\r\nContent-Length: 13\r\n\r\nHello, World!\n"
    );
    assert_eq!(lake.used(), before + 53);
}

#[test]
fn moves_up_when_something_lands_on_top() {
    let lake = Lake::new(1024);
    let mut d = lake.droplet();
    d.push_str("first half, ");
    let old = d.as_bytes().as_ptr();
    let stone = lake.alloc(0xFEED_u64);
    d.push_str("second half");
    assert_ne!(d.as_bytes().as_ptr(), old);
    assert_eq!(*stone, 0xFEED);
    d.push_str(", and more");
    assert_eq!(d.finish(), b"first half, second half, and more");
}

#[test]
fn dropping_on_top_gives_the_bytes_back() {
    let lake = Lake::new(1024);
    lake.alloc(1u32);
    let used = lake.used();
    {
        let mut d = lake.droplet();
        d.push_str("temporary");
        assert_eq!(lake.used(), used + 9);
    }
    assert_eq!(lake.used(), used);

    // Not on top: the bytes stay, nothing else is touched.
    let mut d = lake.droplet();
    d.push_str("under a stone");
    let stone = lake.alloc(7u8);
    let used = lake.used();
    drop(d);
    assert_eq!(lake.used(), used);
    assert_eq!(*stone, 7);
}

#[test]
fn clear_gives_the_bytes_back_too() {
    let lake = Lake::new(64);
    let mut d = lake.droplet();
    d.push_str("0123456789");
    d.clear();
    assert!(d.is_empty());
    assert_eq!(lake.used(), 0);
    d.push_str("abc");
    assert_eq!(d.as_bytes(), b"abc");
    assert_eq!(lake.used(), 3);
}

#[test]
fn two_droplets_take_turns() {
    let lake = Lake::new(1024);
    let mut a = lake.droplet();
    let mut b = lake.droplet();
    for i in 0..10 {
        a.write_u64(i);
        b.push(b'a' + i as u8);
    }
    let b = b.finish();
    let a = a.finish();
    assert_eq!(a, b"0123456789");
    assert_eq!(b, b"abcdefghij");
}

#[test]
fn full_droplets() {
    let lake = Lake::new(16);
    let mut d = lake.droplet();
    d.push_str("0123456789");
    assert_eq!(d.remaining(), 6);
    assert_eq!(d.try_write(b"too long"), Err(Full));
    assert_eq!(d.as_bytes(), b"0123456789");
    // Less room than the longest number, enough for these ones.
    d.write_u64(1234);
    d.write_i64(-1);
    assert_eq!(d.remaining(), 0);
    assert_eq!(d.finish(), b"01234567891234-1");
}

#[test]
#[should_panic(expected = "the lake is full: asked for 3 bytes, 2 left")]
fn write_panics_when_full() {
    let lake = Lake::new(10);
    let mut d = lake.droplet();
    d.push_str("12345678");
    d.push_str("abc");
}

#[test]
fn moving_up_needs_room_for_both() {
    let lake = Lake::new(32);
    let mut d = lake.droplet();
    d.push_str("0123456789");
    lake.alloc([0u8; 10]);
    // 12 left: the 10 bytes and 2 new ones fit, 3 do not.
    assert_eq!(d.remaining(), 2);
    assert_eq!(d.try_write(b"abc"), Err(Full));
    assert_eq!(d.try_write(b"ab"), Ok(()));
    assert_eq!(d.finish(), b"0123456789ab");
    assert_eq!(lake.remaining(), 0);
}

#[test]
fn a_huge_width_is_just_too_big() {
    let lake = Lake::new(64);
    let mut d = lake.droplet();
    d.push_str("x");
    lake.alloc(1u8);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        d.write_u64_padded(1, usize::MAX)
    }));
    assert!(r.is_err());
}

#[test]
fn formats_through_fmt_and_io() {
    let lake = Lake::new(256);
    let mut d = lake.droplet();
    write!(d, "{}-{:>4}|{:.2}", 7, "ab", 1.0f64 / 3.0).unwrap();
    std::io::Write::write_all(&mut d, b" io").unwrap();
    std::io::Write::flush(&mut d).unwrap();
    assert_eq!(d.finish_str().unwrap(), "7-  ab|0.33 io");

    let small = Lake::new(4);
    let mut d = small.droplet();
    assert!(write!(d, "{}", 123_456).is_err());
    assert!(std::io::Write::write_all(&mut d, b"12345").is_err());
}

#[test]
fn finish_str_checks_utf8() {
    let lake = Lake::new(64);
    let mut d = lake.droplet();
    d.push_str("ok ");
    d.push(0xFF);
    assert!(d.finish_str().is_err());
    let mut d = lake.droplet();
    d.push_str("ok");
    assert_eq!(d.finish_str().unwrap(), "ok");
}

#[test]
fn bytes_can_be_changed_in_place() {
    let lake = Lake::new(64);
    let mut d = lake.droplet();
    d.push_str("hello");
    d.as_bytes_mut()[0] = b'j';
    assert_eq!(d.as_ref(), b"jello");
    assert_eq!(format!("{d:?}"), "Droplet(\"jello\")");
    d.push(0xFF);
    assert_eq!(format!("{d:?}"), "Droplet([106, 101, 108, 108, 111, 255])");
}

#[test]
fn droplets_in_a_view() {
    let mut lake = Lake::new(1024);
    {
        let view = lake.split(64);
        let mut d = view.droplet();
        for i in 0..10 {
            d.write_u64(i);
        }
        assert_eq!(d.finish(), b"0123456789");
        assert_eq!(view.used(), 10);
    }
    lake.reset();
    assert!(lake.is_empty());
}

#[test]
fn writing_into_the_spare_room_like_a_vec() {
    let lake = Lake::new(1024);
    let mut d = lake.droplet();
    d.push_str("head ");
    d.reserve(8);
    let spare = d.spare_capacity_mut();
    assert!(spare.len() >= 8);
    for (slot, b) in spare.iter_mut().zip(b"12345678") {
        slot.write(*b);
    }
    // SAFETY: eight bytes written just now.
    unsafe { d.set_len(d.len() + 8) };
    assert_eq!(d.as_bytes(), b"head 12345678");
    assert_eq!(lake.used(), 13);

    // Something allocated after it: no spare room until it moves up.
    let marker = lake.alloc(7u8);
    assert!(d.spare_capacity_mut().is_empty());
    assert_eq!(d.try_reserve(4), Ok(()));
    assert!(d.spare_capacity_mut().len() >= 4);
    assert_eq!(d.as_bytes(), b"head 12345678");
    assert_eq!(*marker, 7);

    d.truncate(4);
    assert_eq!(d.as_bytes(), b"head");
    d.truncate(100);
    assert_eq!(d.len(), 4);
    assert_eq!(d.try_reserve(usize::MAX), Err(Full));
}

#[test]
fn truncate_on_top_gives_the_bytes_back() {
    let lake = Lake::new(64);
    let mut d = lake.droplet();
    d.push_str("0123456789");
    d.truncate(3);
    assert_eq!(lake.used(), 3);
    assert_eq!(d.finish(), b"012");
}

#[test]
#[should_panic(expected = "the lake is full")]
fn reserving_more_than_the_lake_panics() {
    let lake = Lake::new(16);
    lake.droplet().reserve(17);
}
