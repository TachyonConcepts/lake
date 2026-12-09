use core::fmt::Write as _;

use lake::{Full, SmallLake};

#[test]
fn writes_a_response() {
    let mut out = SmallLake::<128>::new();
    assert!(out.is_empty());
    assert_eq!(out.capacity(), 128);
    out.push_str("HTTP/1.1 200 OK\r\nContent-Length: ");
    out.write_u64_padded(13, 2);
    out.push_str("\r\n\r\n");
    out.write(b"Hello, World!");
    assert_eq!(
        out.as_bytes(),
        b"HTTP/1.1 200 OK\r\nContent-Length: 13\r\n\r\nHello, World!"
    );
    assert_eq!(out.len(), 52);
    assert_eq!(out.remaining(), 128 - 52);
    out.clear();
    assert!(out.is_empty());
}

#[test]
fn full_small_lakes() {
    let mut out = SmallLake::<8>::new();
    out.push_str("12345");
    assert_eq!(out.try_write(b"6789"), Err(Full));
    assert_eq!(out.as_bytes(), b"12345");
    out.write_u64(678);
    assert_eq!(out.as_str(), Ok("12345678"));
    assert_eq!(out.try_write(b""), Ok(()));
    assert!(write!(out, "x").is_err());
}

#[test]
#[should_panic(expected = "the lake is full: asked for 1 bytes, 0 left")]
fn push_panics_when_full() {
    let mut out = SmallLake::<2>::new();
    out.push(b'a');
    out.push(b'b');
    out.push(b'c');
}

#[test]
fn truncate_unchecked_and_friends() {
    let mut out = SmallLake::<32>::default();
    out.push_str("keep this, not that");
    out.truncate(9);
    assert_eq!(out.as_bytes(), b"keep this");
    out.truncate(100);
    assert_eq!(out.len(), 9);
    assert!(out.remaining() >= 1);
    // SAFETY: checked just above.
    unsafe { out.write_unchecked(b"!") };
    out.as_bytes_mut()[0] = b'K';
    assert_eq!(out.as_ref(), b"Keep this!");

    let copy = out;
    out.clear();
    assert_eq!(copy.as_bytes(), b"Keep this!");
    assert!(out.is_empty());
    assert_eq!(format!("{copy:?}"), "SmallLake(\"Keep this!\")");
}

#[test]
fn formats_through_fmt_and_io() {
    let mut out = SmallLake::<64>::new();
    write!(out, "{}:{:02}", 9, 5).unwrap();
    std::io::Write::write_all(&mut out, b" am").unwrap();
    assert_eq!(out.as_str(), Ok("9:05 am"));
    out.push(0xC0);
    assert!(out.as_str().is_err());
}

#[test]
fn zero_sized_small_lake() {
    let mut out = SmallLake::<0>::new();
    assert_eq!(out.try_write(b""), Ok(()));
    assert_eq!(out.try_write(b"a"), Err(Full));
    assert!(out.as_bytes().is_empty());
}

#[test]
fn writing_into_the_spare_room_like_a_vec() {
    let mut s = SmallLake::<16>::new();
    s.push_str("ab");
    assert_eq!(s.spare_capacity_mut().len(), 14);
    s.spare_capacity_mut()[0].write(b'c');
    // SAFETY: one byte written.
    unsafe { s.set_len(3) };
    assert_eq!(s.as_bytes(), b"abc");
    assert_eq!(s.try_reserve(13), Ok(()));
    assert_eq!(s.try_reserve(14), Err(Full));
}
