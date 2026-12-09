// Every number the writers print has to be the one `Display` prints.

use lake::{Lake, SmallLake};

fn interesting_u64() -> Vec<u64> {
    let mut all = vec![
        0,
        u64::MAX,
        u64::MAX - 1,
        u32::MAX as u64,
        u32::MAX as u64 + 1,
    ];
    let mut p = 1u64;
    loop {
        all.extend([p - 1, p, p + 1]);
        all.push(p / 2 * 3);
        match p.checked_mul(10) {
            Some(next) => p = next,
            None => break,
        }
    }
    // A few thousand more from a cheap generator, spread over every
    // length.
    let n = if cfg!(miri) { 100 } else { 20_000 };
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    for i in 0..n {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        all.push(x >> (i % 64));
    }
    all
}

#[test]
fn u64_like_display() {
    let lake = Lake::new(1 << 20);
    for v in interesting_u64() {
        let mut d = lake.droplet();
        d.write_u64(v);
        assert_eq!(d.as_bytes(), v.to_string().as_bytes(), "{v}");

        let mut s = SmallLake::<20>::new();
        s.write_u64(v);
        assert_eq!(s.as_bytes(), v.to_string().as_bytes(), "{v}");
    }
}

#[test]
fn i64_like_display() {
    let lake = Lake::new(1 << 20);
    let mut all: Vec<i64> = vec![i64::MIN, i64::MIN + 1, i64::MAX, -1, 0, 1];
    all.extend(
        interesting_u64()
            .into_iter()
            .flat_map(|v| [v as i64, (v as i64).wrapping_neg()]),
    );
    for v in all {
        let mut d = lake.droplet();
        d.write_i64(v);
        assert_eq!(d.as_bytes(), v.to_string().as_bytes(), "{v}");

        let mut s = SmallLake::<20>::new();
        s.write_i64(v);
        assert_eq!(s.as_bytes(), v.to_string().as_bytes(), "{v}");
    }
}

#[test]
fn padded_keeps_the_last_digits() {
    let mut values = interesting_u64();
    values.truncate(if cfg!(miri) { 30 } else { 2000 });
    for v in values {
        let long = format!("{v:0>30}");
        for width in 0..=25 {
            let mut s = SmallLake::<32>::new();
            s.write_u64_padded(v, width);
            assert_eq!(s.as_bytes(), &long.as_bytes()[30 - width..], "{v} {width}");
        }
    }
}

/// A number that fits, but not with room to spare for the longest one,
/// takes the slow way through a buffer of its own.
#[test]
fn numbers_fit_with_just_enough_room() {
    let mut values = interesting_u64();
    values.truncate(if cfg!(miri) { 60 } else { 5000 });
    for v in values {
        let text = v.to_string();
        let mut s = SmallLake::<24>::new();
        s.write(&[b'.'; 24][..24 - text.len()]);
        s.write_u64(v);
        assert_eq!(&s.as_bytes()[24 - text.len()..], text.as_bytes());
        assert_eq!(s.remaining(), 0);

        let neg = format!("-{v}");
        if let Ok(signed @ ..0) = neg.parse::<i64>() {
            let mut s = SmallLake::<24>::new();
            s.write(&[b'.'; 24][..24 - neg.len()]);
            s.write_i64(signed);
            assert_eq!(&s.as_bytes()[24 - neg.len()..], neg.as_bytes());
        }

        let lake = Lake::new(64);
        let mut d = lake.droplet();
        d.write(&[b'.'; 64][..64 - text.len()]);
        d.write_u64(v);
        assert_eq!(&d.as_bytes()[64 - text.len()..], text.as_bytes());
        assert_eq!(d.remaining(), 0);
    }
}
