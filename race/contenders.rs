// The same work for every arena. The race in speed.rs and the check in
// same_results.rs run exactly this code: each function hands whatever it
// made to `see`, which is `black_box` in the race and a collector in the
// check.
//
// Everybody gets the same fair start: a megabyte of capacity up front,
// reset before every round, and the fastest call each crate offers for the
// job (bumpalo's `with_capacity_in`, bump-scope's `MutBumpString`,
// blink-alloc's `put_no_drop`). typed-arena cannot be reset, so it gets a
// new arena of the right size every round. The std rows are the heap, for
// scale.
//
// Except the sea, which starts with the default 4 KiB and grows to fit:
// it is in the race to show what growing costs once it has grown.

use std::hint::black_box;

use blink_alloc::{Blink, BlinkAlloc};
use bump_scope::{MutBumpString, MutBumpVec};
use lake::{Lake, Sea, SmallLake};
use typed_arena::Arena;

pub use bump_scope::Bump as BumpScope;
pub use bumpalo::Bump;

/// Allocations per round.
pub const N: usize = 1000;
/// What every arena starts with.
pub const CAPACITY: usize = 1 << 20;

pub fn lake() -> Lake {
    Lake::new(CAPACITY)
}

/// No capacity given: it grows to whatever a round takes.
pub fn sea() -> Sea {
    Sea::new()
}

pub fn bumpalo() -> Bump {
    Bump::with_capacity(CAPACITY)
}

pub fn bump_scope() -> BumpScope {
    BumpScope::with_size(CAPACITY)
}

pub fn blink() -> Blink {
    Blink::new_in(BlinkAlloc::with_chunk_size(CAPACITY))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub id: u32,
}

/// HTTP header names and values: short strings of every length.
pub fn strings() -> Vec<String> {
    let words = [
        "Host",
        "localhost:8080",
        "Accept",
        "*/*",
        "User-Agent",
        "Mozilla/5.0 (X11; Linux x86_64)",
        "Content-Type",
        "application/json; charset=utf-8",
        "Connection",
        "keep-alive",
        "Content-Length",
        "1234",
        "X-Request-Id",
        "9f8e7d6c-5b4a-3210-fedc-ba9876543210",
    ];
    (0..N).map(|i| words[i % words.len()].to_string()).collect()
}

/// Slices of 1 to 16 numbers.
pub fn slices() -> Vec<Vec<u32>> {
    (0..N)
        .map(|i| (0..(i % 16 + 1) as u32).map(|x| x * 7 + i as u32).collect())
        .collect()
}

// Plain values: a byte, a word, a 24-byte struct.
macro_rules! values {
    ($module:ident, $t:ty, $make:expr) => {
        pub mod $module {
            use super::*;

            // Only the index goes through `black_box`: a whole struct
            // would go through the stack, and the race would measure
            // that.
            #[inline(always)]
            fn make(i: usize) -> $t {
                $make(black_box(i))
            }

            #[inline]
            pub fn lake(lake: &mut Lake, mut see: impl FnMut(&$t)) {
                lake.reset();
                for i in 0..N {
                    see(lake.alloc(make(i)));
                }
            }

            #[inline]
            pub fn sea(sea: &mut Sea, mut see: impl FnMut(&$t)) {
                sea.reset();
                for i in 0..N {
                    see(sea.alloc(make(i)));
                }
            }

            #[inline]
            pub fn bumpalo(bump: &mut Bump, mut see: impl FnMut(&$t)) {
                bump.reset();
                for i in 0..N {
                    see(bump.alloc(make(i)));
                }
            }

            #[inline]
            pub fn bump_scope(bump: &mut BumpScope, mut see: impl FnMut(&$t)) {
                bump.reset();
                for i in 0..N {
                    see(&bump.alloc(make(i)));
                }
            }

            #[inline]
            pub fn blink(blink: &mut Blink, mut see: impl FnMut(&$t)) {
                blink.reset();
                for i in 0..N {
                    see(blink.put_no_drop(make(i)));
                }
            }

            #[inline]
            pub fn typed_arena(mut see: impl FnMut(&$t)) {
                let arena = Arena::with_capacity(N);
                for i in 0..N {
                    see(arena.alloc(make(i)));
                }
            }

            #[inline]
            pub fn boxed(all: &mut Vec<Box<$t>>, mut see: impl FnMut(&$t)) {
                all.clear();
                for i in 0..N {
                    let b = Box::new(make(i));
                    see(&b);
                    all.push(b);
                }
            }
        }
    };
}

values!(bytes, u8, |i| i as u8);
values!(words, u64, |i| i as u64);
values!(points, Point, |i| Point {
    x: 1.5,
    y: -2.5,
    id: i as u32
});

pub mod strs {
    use super::*;

    #[inline]
    pub fn lake(lake: &mut Lake, src: &[String], mut see: impl FnMut(&str)) {
        lake.reset();
        for s in src {
            see(lake.alloc_str(s));
        }
    }

    #[inline]
    pub fn sea(sea: &mut Sea, src: &[String], mut see: impl FnMut(&str)) {
        sea.reset();
        for s in src {
            see(sea.alloc_str(s));
        }
    }

    #[inline]
    pub fn bumpalo(bump: &mut Bump, src: &[String], mut see: impl FnMut(&str)) {
        bump.reset();
        for s in src {
            see(bump.alloc_str(s));
        }
    }

    #[inline]
    pub fn bump_scope(bump: &mut BumpScope, src: &[String], mut see: impl FnMut(&str)) {
        bump.reset();
        for s in src {
            see(&bump.alloc_str(s));
        }
    }

    #[inline]
    pub fn blink(blink: &mut Blink, src: &[String], mut see: impl FnMut(&str)) {
        blink.reset();
        for s in src {
            see(blink.copy_str(s));
        }
    }

    #[inline]
    pub fn typed_arena(src: &[String], mut see: impl FnMut(&str)) {
        let arena = Arena::<u8>::with_capacity(src.iter().map(String::len).sum());
        for s in src {
            see(arena.alloc_str(s));
        }
    }

    #[inline]
    pub fn string(all: &mut Vec<String>, src: &[String], mut see: impl FnMut(&str)) {
        all.clear();
        for s in src {
            let s = String::from(s.as_str());
            see(&s);
            all.push(s);
        }
    }
}

pub mod slices {
    use super::*;

    #[inline]
    pub fn lake(lake: &mut Lake, src: &[Vec<u32>], mut see: impl FnMut(&[u32])) {
        lake.reset();
        for s in src {
            see(lake.alloc_slice_copy(s));
        }
    }

    #[inline]
    pub fn sea(sea: &mut Sea, src: &[Vec<u32>], mut see: impl FnMut(&[u32])) {
        sea.reset();
        for s in src {
            see(sea.alloc_slice_copy(s));
        }
    }

    #[inline]
    pub fn bumpalo(bump: &mut Bump, src: &[Vec<u32>], mut see: impl FnMut(&[u32])) {
        bump.reset();
        for s in src {
            see(bump.alloc_slice_copy(s));
        }
    }

    #[inline]
    pub fn bump_scope(bump: &mut BumpScope, src: &[Vec<u32>], mut see: impl FnMut(&[u32])) {
        bump.reset();
        for s in src {
            see(&bump.alloc_slice_copy(s));
        }
    }

    #[inline]
    pub fn blink(blink: &mut Blink, src: &[Vec<u32>], mut see: impl FnMut(&[u32])) {
        blink.reset();
        for s in src {
            see(blink.copy_slice(s));
        }
    }

    #[inline]
    pub fn typed_arena(src: &[Vec<u32>], mut see: impl FnMut(&[u32])) {
        let arena = Arena::<u32>::with_capacity(src.iter().map(Vec::len).sum());
        for s in src {
            see(arena.alloc_extend(s.iter().copied()));
        }
    }

    #[inline]
    pub fn boxed(all: &mut Vec<Box<[u32]>>, src: &[Vec<u32>], mut see: impl FnMut(&[u32])) {
        all.clear();
        for s in src {
            let b = Box::<[u32]>::from(s.as_slice());
            see(&b);
            all.push(b);
        }
    }
}

/// A linked list built in the arena and walked once: what a parser does
/// with its tree.
pub mod list {
    use super::*;

    pub struct Node<'a> {
        pub value: u64,
        pub next: Option<&'a Node<'a>>,
    }

    pub struct BoxNode {
        pub value: u64,
        pub next: Option<Box<BoxNode>>,
    }

    #[inline(always)]
    fn walk(mut node: Option<&Node<'_>>) -> u64 {
        let mut sum = 0u64;
        while let Some(n) = node {
            sum = sum.wrapping_add(n.value);
            node = n.next;
        }
        sum
    }

    #[inline]
    pub fn lake(lake: &mut Lake, mut see: impl FnMut(u64)) {
        lake.reset();
        let mut head = None;
        for i in 0..N {
            head = Some(&*lake.alloc(Node {
                value: black_box(i as u64),
                next: head,
            }));
        }
        see(walk(head));
    }

    #[inline]
    pub fn sea(sea: &mut Sea, mut see: impl FnMut(u64)) {
        sea.reset();
        let mut head = None;
        for i in 0..N {
            head = Some(&*sea.alloc(Node {
                value: black_box(i as u64),
                next: head,
            }));
        }
        see(walk(head));
    }

    #[inline]
    pub fn bumpalo(bump: &mut Bump, mut see: impl FnMut(u64)) {
        bump.reset();
        let mut head = None;
        for i in 0..N {
            head = Some(&*bump.alloc(Node {
                value: black_box(i as u64),
                next: head,
            }));
        }
        see(walk(head));
    }

    #[inline]
    pub fn bump_scope(bump: &mut BumpScope, mut see: impl FnMut(u64)) {
        bump.reset();
        let mut head = None;
        for i in 0..N {
            let node = bump.alloc(Node {
                value: black_box(i as u64),
                next: head,
            });
            head = Some(&*bump_scope::BumpBox::leak(node));
        }
        see(walk(head));
    }

    #[inline]
    pub fn blink(blink: &mut Blink, mut see: impl FnMut(u64)) {
        blink.reset();
        let mut head = None;
        for i in 0..N {
            head = Some(&*blink.put_no_drop(Node {
                value: black_box(i as u64),
                next: head,
            }));
        }
        see(walk(head));
    }

    #[inline]
    pub fn typed_arena(mut see: impl FnMut(u64)) {
        let arena = Arena::with_capacity(N);
        let mut head = None;
        for i in 0..N {
            head = Some(&*arena.alloc(Node {
                value: black_box(i as u64),
                next: head,
            }));
        }
        see(walk(head));
    }

    #[inline]
    pub fn boxed(mut see: impl FnMut(u64)) {
        let mut head: Option<Box<BoxNode>> = None;
        for i in 0..N {
            head = Some(Box::new(BoxNode {
                value: black_box(i as u64),
                next: head,
            }));
        }
        let mut sum = 0u64;
        let mut node = head.as_deref();
        while let Some(n) = node {
            sum = sum.wrapping_add(n.value);
            node = n.next.as_deref();
        }
        see(sum);
        // Taken apart in a loop: the recursive drop of a long list is a
        // cost of its own, not the one measured here.
        while let Some(mut n) = head {
            head = n.next.take();
        }
    }
}

/// One HTTP response, built and handed over: the job lake was made for.
/// A vector of numbers, pushed one at a time with no size known in
/// advance: what a parser does with the items of a list. Everybody grows
/// it the way their vector grows.
pub mod vector {
    use super::*;

    #[inline(always)]
    fn value(i: usize) -> u32 {
        black_box(i as u32)
    }

    #[inline]
    pub fn lake(lake: &mut Lake, mut see: impl FnMut(&[u32])) {
        lake.reset();
        let mut v = lake.brook();
        for i in 0..N {
            v.push(value(i));
        }
        see(v.finish());
    }

    /// allocator-api2's `Vec` in a lake.
    #[inline]
    pub fn lake_vec(lake: &mut Lake, mut see: impl FnMut(&[u32])) {
        lake.reset();
        let mut v = allocator_api2::vec::Vec::new_in(&*lake);
        for i in 0..N {
            v.push(value(i));
        }
        see(&v);
    }

    #[inline]
    pub fn sea(sea: &mut Sea, mut see: impl FnMut(&[u32])) {
        sea.reset();
        let mut v = sea.brook();
        for i in 0..N {
            v.push(value(i));
        }
        see(v.finish());
    }

    #[inline]
    pub fn bumpalo(bump: &mut Bump, mut see: impl FnMut(&[u32])) {
        bump.reset();
        let mut v = bumpalo::collections::Vec::new_in(bump);
        for i in 0..N {
            v.push(value(i));
        }
        see(v.into_bump_slice());
    }

    /// The whole rest of the chunk is its room, as a brook's on top is.
    #[inline]
    pub fn bump_scope(bump: &mut BumpScope, mut see: impl FnMut(&[u32])) {
        bump.reset();
        let mut v = MutBumpVec::new_in(&mut *bump);
        for i in 0..N {
            v.push(value(i));
        }
        see(v.into_slice());
    }

    /// allocator-api2's `Vec` in blink-alloc.
    #[inline]
    pub fn blink(blink: &mut Blink, mut see: impl FnMut(&[u32])) {
        blink.reset();
        let mut v = allocator_api2_04::vec::Vec::new_in(blink.allocator());
        for i in 0..N {
            v.push(value(i));
        }
        see(&v);
    }

    /// A `Vec` that keeps its buffer between rounds and allocates
    /// nothing: the heap at its best, for scale.
    #[inline]
    pub fn std(v: &mut Vec<u32>, mut see: impl FnMut(&[u32])) {
        v.clear();
        for i in 0..N {
            v.push(value(i));
        }
        see(v);
    }
}

pub mod response {
    use super::*;

    pub const STATUS: &str = "HTTP/1.1 200 OK\r\n";
    pub const SERVER: &str = "Server: lake\r\nContent-Type: text/plain\r\n";
    pub const DATE: &str = "Date: Wed, 09 Dec 2026 12:00:00 GMT\r\n";
    pub const BODY: &str = "Hello, World!";

    /// How big a response gets, for those who need to say so up front.
    pub const GUESS: usize = 256;

    #[inline]
    pub fn lake(lake: &mut Lake, mut see: impl FnMut(&[u8])) {
        lake.reset();
        let mut r = lake.droplet();
        r.push_str(STATUS);
        r.push_str(SERVER);
        r.push_str(DATE);
        r.push_str("Content-Length: ");
        r.write_u64(black_box(BODY.len() as u64));
        r.push_str("\r\n\r\n");
        r.push_str(black_box(BODY));
        see(r.finish());
    }

    #[inline]
    pub fn sea(sea: &mut Sea, mut see: impl FnMut(&[u8])) {
        sea.reset();
        let mut r = sea.droplet();
        r.push_str(STATUS);
        r.push_str(SERVER);
        r.push_str(DATE);
        r.push_str("Content-Length: ");
        r.write_u64(black_box(BODY.len() as u64));
        r.push_str("\r\n\r\n");
        r.push_str(black_box(BODY));
        see(r.finish());
    }

    #[inline]
    pub fn small_lake(out: &mut SmallLake<256>, mut see: impl FnMut(&[u8])) {
        out.clear();
        out.push_str(STATUS);
        out.push_str(SERVER);
        out.push_str(DATE);
        out.push_str("Content-Length: ");
        out.write_u64(black_box(BODY.len() as u64));
        out.push_str("\r\n\r\n");
        out.push_str(black_box(BODY));
        see(out.as_bytes());
    }

    #[inline]
    pub fn bumpalo(bump: &mut Bump, mut see: impl FnMut(&[u8])) {
        bump.reset();
        let mut r = bumpalo::collections::String::with_capacity_in(GUESS, bump);
        r.push_str(STATUS);
        r.push_str(SERVER);
        r.push_str(DATE);
        r.push_str("Content-Length: ");
        r.push_str(itoa::Buffer::new().format(black_box(BODY.len())));
        r.push_str("\r\n\r\n");
        r.push_str(black_box(BODY));
        see(r.into_bump_str().as_bytes());
    }

    #[inline]
    pub fn bump_scope(bump: &mut BumpScope, mut see: impl FnMut(&[u8])) {
        bump.reset();
        let mut r = MutBumpString::new_in(&mut *bump);
        r.push_str(STATUS);
        r.push_str(SERVER);
        r.push_str(DATE);
        r.push_str("Content-Length: ");
        r.push_str(itoa::Buffer::new().format(black_box(BODY.len())));
        r.push_str("\r\n\r\n");
        r.push_str(black_box(BODY));
        see(r.into_str().as_bytes());
    }

    #[inline]
    pub fn string(r: &mut String, mut see: impl FnMut(&[u8])) {
        r.clear();
        r.push_str(STATUS);
        r.push_str(SERVER);
        r.push_str(DATE);
        r.push_str("Content-Length: ");
        r.push_str(itoa::Buffer::new().format(black_box(BODY.len())));
        r.push_str("\r\n\r\n");
        r.push_str(black_box(BODY));
        see(r.as_bytes());
    }
}
