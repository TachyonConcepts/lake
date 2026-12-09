// The race. Every round makes N = 1000 things, except `response`, which
// makes one HTTP response. Run with `cargo bench -p lake_race`.

use std::hint::black_box;
use std::time::Duration;

use criterion::{Criterion, criterion_group, criterion_main};
use lake::SmallLake;
use lake_race::*;

macro_rules! values {
    ($c:expr, $name:literal, $module:ident) => {{
        let mut g = $c.benchmark_group($name);
        let mut l = lake();
        g.bench_function("lake", |b| {
            b.iter(|| {
                $module::lake(&mut l, |x| {
                    black_box(x);
                })
            })
        });
        let mut sw = sea();
        g.bench_function("sea", |b| {
            b.iter(|| {
                $module::sea(&mut sw, |x| {
                    black_box(x);
                })
            })
        });
        let mut bump = bumpalo();
        g.bench_function("bumpalo", |b| {
            b.iter(|| {
                $module::bumpalo(&mut bump, |x| {
                    black_box(x);
                })
            })
        });
        let mut bs = bump_scope();
        g.bench_function("bump-scope", |b| {
            b.iter(|| {
                $module::bump_scope(&mut bs, |x| {
                    black_box(x);
                })
            })
        });
        let mut bl = blink();
        g.bench_function("blink-alloc", |b| {
            b.iter(|| {
                $module::blink(&mut bl, |x| {
                    black_box(x);
                })
            })
        });
        g.bench_function("typed-arena", |b| {
            b.iter(|| {
                $module::typed_arena(|x| {
                    black_box(x);
                })
            })
        });
        let mut all = Vec::with_capacity(N);
        g.bench_function("Box", |b| {
            b.iter(|| {
                $module::boxed(&mut all, |x| {
                    black_box(x);
                })
            })
        });
        g.finish();
    }};
}

fn plain_values(c: &mut Criterion) {
    values!(c, "u8", bytes);
    values!(c, "u64", words);
    values!(c, "struct", points);
}

fn strings_and_slices(c: &mut Criterion) {
    let src = strings();
    let mut g = c.benchmark_group("str");
    let mut l = lake();
    g.bench_function("lake", |b| {
        b.iter(|| {
            strs::lake(&mut l, &src, |x| {
                black_box(x);
            })
        })
    });
    let mut sw = sea();
    g.bench_function("sea", |b| {
        b.iter(|| {
            strs::sea(&mut sw, &src, |x| {
                black_box(x);
            })
        })
    });
    let mut bump = bumpalo();
    g.bench_function("bumpalo", |b| {
        b.iter(|| {
            strs::bumpalo(&mut bump, &src, |x| {
                black_box(x);
            })
        })
    });
    let mut bs = bump_scope();
    g.bench_function("bump-scope", |b| {
        b.iter(|| {
            strs::bump_scope(&mut bs, &src, |x| {
                black_box(x);
            })
        })
    });
    let mut bl = blink();
    g.bench_function("blink-alloc", |b| {
        b.iter(|| {
            strs::blink(&mut bl, &src, |x| {
                black_box(x);
            })
        })
    });
    g.bench_function("typed-arena", |b| {
        b.iter(|| {
            strs::typed_arena(&src, |x| {
                black_box(x);
            })
        })
    });
    let mut all = Vec::with_capacity(N);
    g.bench_function("String", |b| {
        b.iter(|| {
            strs::string(&mut all, &src, |x| {
                black_box(x);
            })
        })
    });
    g.finish();

    let src = slices();
    let mut g = c.benchmark_group("slice");
    let mut l = lake();
    g.bench_function("lake", |b| {
        b.iter(|| {
            slices::lake(&mut l, &src, |x| {
                black_box(x);
            })
        })
    });
    let mut sw = sea();
    g.bench_function("sea", |b| {
        b.iter(|| {
            slices::sea(&mut sw, &src, |x| {
                black_box(x);
            })
        })
    });
    let mut bump = bumpalo();
    g.bench_function("bumpalo", |b| {
        b.iter(|| {
            slices::bumpalo(&mut bump, &src, |x| {
                black_box(x);
            })
        })
    });
    let mut bs = bump_scope();
    g.bench_function("bump-scope", |b| {
        b.iter(|| {
            slices::bump_scope(&mut bs, &src, |x| {
                black_box(x);
            })
        })
    });
    let mut bl = blink();
    g.bench_function("blink-alloc", |b| {
        b.iter(|| {
            slices::blink(&mut bl, &src, |x| {
                black_box(x);
            })
        })
    });
    g.bench_function("typed-arena", |b| {
        b.iter(|| {
            slices::typed_arena(&src, |x| {
                black_box(x);
            })
        })
    });
    let mut all = Vec::with_capacity(N);
    g.bench_function("Box", |b| {
        b.iter(|| {
            slices::boxed(&mut all, &src, |x| {
                black_box(x);
            })
        })
    });
    g.finish();
}

fn vectors(c: &mut Criterion) {
    let mut g = c.benchmark_group("vector");
    let mut l = lake();
    g.bench_function("lake, Brook", |b| {
        b.iter(|| {
            vector::lake(&mut l, |x| {
                black_box(x);
            })
        })
    });
    g.bench_function("lake, allocator-api2 Vec", |b| {
        b.iter(|| {
            vector::lake_vec(&mut l, |x| {
                black_box(x);
            })
        })
    });
    let mut sw = sea();
    g.bench_function("sea, Brook", |b| {
        b.iter(|| {
            vector::sea(&mut sw, |x| {
                black_box(x);
            })
        })
    });
    let mut bump = bumpalo();
    g.bench_function("bumpalo", |b| {
        b.iter(|| {
            vector::bumpalo(&mut bump, |x| {
                black_box(x);
            })
        })
    });
    let mut bs = bump_scope();
    g.bench_function("bump-scope", |b| {
        b.iter(|| {
            vector::bump_scope(&mut bs, |x| {
                black_box(x);
            })
        })
    });
    let mut bl = blink();
    g.bench_function("blink-alloc", |b| {
        b.iter(|| {
            vector::blink(&mut bl, |x| {
                black_box(x);
            })
        })
    });
    let mut v = Vec::with_capacity(N);
    g.bench_function("Vec, reused", |b| {
        b.iter(|| {
            vector::std(&mut v, |x| {
                black_box(x);
            })
        })
    });
    g.finish();
}

fn lists(c: &mut Criterion) {
    let mut g = c.benchmark_group("list");
    let mut l = lake();
    g.bench_function("lake", |b| {
        b.iter(|| {
            list::lake(&mut l, |x| {
                black_box(x);
            })
        })
    });
    let mut sw = sea();
    g.bench_function("sea", |b| {
        b.iter(|| {
            list::sea(&mut sw, |x| {
                black_box(x);
            })
        })
    });
    let mut bump = bumpalo();
    g.bench_function("bumpalo", |b| {
        b.iter(|| {
            list::bumpalo(&mut bump, |x| {
                black_box(x);
            })
        })
    });
    let mut bs = bump_scope();
    g.bench_function("bump-scope", |b| {
        b.iter(|| {
            list::bump_scope(&mut bs, |x| {
                black_box(x);
            })
        })
    });
    let mut bl = blink();
    g.bench_function("blink-alloc", |b| {
        b.iter(|| {
            list::blink(&mut bl, |x| {
                black_box(x);
            })
        })
    });
    g.bench_function("typed-arena", |b| {
        b.iter(|| {
            list::typed_arena(|x| {
                black_box(x);
            })
        })
    });
    g.bench_function("Box", |b| {
        b.iter(|| {
            list::boxed(|x| {
                black_box(x);
            })
        })
    });
    g.finish();
}

fn responses(c: &mut Criterion) {
    let mut g = c.benchmark_group("response");
    let mut l = lake();
    g.bench_function("lake", |b| {
        b.iter(|| {
            response::lake(&mut l, |x| {
                black_box(x);
            })
        })
    });
    let mut small = SmallLake::<256>::new();
    g.bench_function("SmallLake", |b| {
        b.iter(|| {
            response::small_lake(&mut small, |x| {
                black_box(x);
            })
        })
    });
    let mut sw = sea();
    g.bench_function("sea", |b| {
        b.iter(|| {
            response::sea(&mut sw, |x| {
                black_box(x);
            })
        })
    });
    let mut bump = bumpalo();
    g.bench_function("bumpalo", |b| {
        b.iter(|| {
            response::bumpalo(&mut bump, |x| {
                black_box(x);
            })
        })
    });
    let mut bs = bump_scope();
    g.bench_function("bump-scope", |b| {
        b.iter(|| {
            response::bump_scope(&mut bs, |x| {
                black_box(x);
            })
        })
    });
    let mut s = String::with_capacity(256);
    g.bench_function("String", |b| {
        b.iter(|| {
            response::string(&mut s, |x| {
                black_box(x);
            })
        })
    });
    g.finish();
}

criterion_group! {
    name = race;
    config = Criterion::default()
        .warm_up_time(Duration::from_millis(500))
        .measurement_time(Duration::from_secs(2));
    targets = plain_values, strings_and_slices, vectors, lists, responses
}
criterion_main!(race);
