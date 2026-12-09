// Before racing, make sure everybody runs the same race: every contender
// has to hand over exactly what lake does.

use lake::SmallLake;
use lake_race::*;

macro_rules! same_values {
    ($module:ident) => {{
        let mut expected = Vec::new();
        $module::lake(&mut lake(), |x| expected.push(*x));
        assert_eq!(expected.len(), N);

        let mut got = Vec::new();
        $module::sea(&mut sea(), |x| got.push(*x));
        assert_eq!(got, expected, "sea");
        got.clear();
        $module::bumpalo(&mut bumpalo(), |x| got.push(*x));
        assert_eq!(got, expected, "bumpalo");
        got.clear();
        $module::bump_scope(&mut bump_scope(), |x| got.push(*x));
        assert_eq!(got, expected, "bump-scope");
        got.clear();
        $module::blink(&mut blink(), |x| got.push(*x));
        assert_eq!(got, expected, "blink-alloc");
        got.clear();
        $module::typed_arena(|x| got.push(*x));
        assert_eq!(got, expected, "typed-arena");
        got.clear();
        $module::boxed(&mut Vec::new(), |x| got.push(*x));
        assert_eq!(got, expected, "Box");
    }};
}

#[test]
fn values() {
    same_values!(bytes);
    same_values!(words);
    same_values!(points);
}

#[test]
fn strings() {
    let src = lake_race::strings();
    let mut expected = Vec::new();
    strs::lake(&mut lake(), &src, |s| expected.push(s.to_owned()));
    assert_eq!(expected, src);

    let mut got = Vec::new();
    strs::sea(&mut sea(), &src, |s| got.push(s.to_owned()));
    assert_eq!(got, expected, "sea");
    got.clear();
    strs::bumpalo(&mut bumpalo(), &src, |s| got.push(s.to_owned()));
    assert_eq!(got, expected, "bumpalo");
    got.clear();
    strs::bump_scope(&mut bump_scope(), &src, |s| got.push(s.to_owned()));
    assert_eq!(got, expected, "bump-scope");
    got.clear();
    strs::blink(&mut blink(), &src, |s| got.push(s.to_owned()));
    assert_eq!(got, expected, "blink-alloc");
    got.clear();
    strs::typed_arena(&src, |s| got.push(s.to_owned()));
    assert_eq!(got, expected, "typed-arena");
    got.clear();
    strs::string(&mut Vec::new(), &src, |s| got.push(s.to_owned()));
    assert_eq!(got, expected, "String");
}

#[test]
fn slices() {
    let src = lake_race::slices();
    let mut expected = Vec::new();
    slices::lake(&mut lake(), &src, |s| expected.push(s.to_vec()));
    assert_eq!(expected, src);

    let mut got = Vec::new();
    slices::sea(&mut sea(), &src, |s| got.push(s.to_vec()));
    assert_eq!(got, expected, "sea");
    got.clear();
    slices::bumpalo(&mut bumpalo(), &src, |s| got.push(s.to_vec()));
    assert_eq!(got, expected, "bumpalo");
    got.clear();
    slices::bump_scope(&mut bump_scope(), &src, |s| got.push(s.to_vec()));
    assert_eq!(got, expected, "bump-scope");
    got.clear();
    slices::blink(&mut blink(), &src, |s| got.push(s.to_vec()));
    assert_eq!(got, expected, "blink-alloc");
    got.clear();
    slices::typed_arena(&src, |s| got.push(s.to_vec()));
    assert_eq!(got, expected, "typed-arena");
    got.clear();
    slices::boxed(&mut Vec::new(), &src, |s| got.push(s.to_vec()));
    assert_eq!(got, expected, "Box");
}

#[test]
fn vectors() {
    let expected: Vec<u32> = (0..N as u32).collect();
    let mut got = Vec::new();
    vector::lake(&mut lake(), |s| got.push(s.to_vec()));
    vector::lake_vec(&mut lake(), |s| got.push(s.to_vec()));
    vector::sea(&mut sea(), |s| got.push(s.to_vec()));
    vector::bumpalo(&mut bumpalo(), |s| got.push(s.to_vec()));
    vector::bump_scope(&mut bump_scope(), |s| got.push(s.to_vec()));
    vector::blink(&mut blink(), |s| got.push(s.to_vec()));
    vector::std(&mut Vec::new(), |s| got.push(s.to_vec()));
    assert_eq!(got, vec![expected; 7]);
}

#[test]
fn lists() {
    let expected = (0..N as u64).sum::<u64>();
    let mut got = Vec::new();
    list::lake(&mut lake(), |s| got.push(s));
    list::sea(&mut sea(), |s| got.push(s));
    list::bumpalo(&mut bumpalo(), |s| got.push(s));
    list::bump_scope(&mut bump_scope(), |s| got.push(s));
    list::blink(&mut blink(), |s| got.push(s));
    list::typed_arena(|s| got.push(s));
    list::boxed(|s| got.push(s));
    assert_eq!(got, [expected; 7]);
}

#[test]
fn responses() {
    let expected = format!(
        "{}{}{}Content-Length: 13\r\n\r\nHello, World!",
        response::STATUS,
        response::SERVER,
        response::DATE
    );
    assert!(
        expected.len() <= response::GUESS,
        "the guess is too small: {}",
        expected.len()
    );
    let mut got = Vec::new();
    // Twice each, to see that the second round starts clean.
    let mut l = lake();
    let mut sw = sea();
    let mut small = SmallLake::<256>::new();
    let mut b = bumpalo();
    let mut s = bump_scope();
    let mut string = String::new();
    for _ in 0..2 {
        response::lake(&mut l, |r| got.push(r.to_vec()));
        response::sea(&mut sw, |r| got.push(r.to_vec()));
        response::small_lake(&mut small, |r| got.push(r.to_vec()));
        response::bumpalo(&mut b, |r| got.push(r.to_vec()));
        response::bump_scope(&mut s, |r| got.push(r.to_vec()));
        response::string(&mut string, |r| got.push(r.to_vec()));
    }
    assert_eq!(got.len(), 12);
    for r in got {
        assert_eq!(String::from_utf8(r).unwrap(), expected);
    }
}
