<p align="center">
  <img src="https://raw.githubusercontent.com/TachyonConcepts/lake/main/assets/lake.png" width="180" alt="Lake">
</p>

# Lake

[![crates.io](https://img.shields.io/crates/v/lake.svg)](https://crates.io/crates/lake)
[![docs.rs](https://img.shields.io/docsrs/lake)](https://docs.rs/lake)
[![CI](https://github.com/TachyonConcepts/lake/actions/workflows/ci.yml/badge.svg)](https://github.com/TachyonConcepts/lake/actions/workflows/ci.yml)
[![Benchmarks](https://github.com/TachyonConcepts/lake/actions/workflows/bench.yml/badge.svg)](https://github.com/TachyonConcepts/lake/actions/workflows/bench.yml)
[![speed](https://img.shields.io/badge/speed-fastest_until_proven_otherwise-brightgreen)](#speed)
[![no_std](https://img.shields.io/badge/no__std-yes-blue)](#features)
[![MSRV](https://img.shields.io/badge/MSRV-1.85-blue)](#minimum-rust-version)
[![license](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-blue)](#license)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/TachyonConcepts/lake/badge)](https://scorecard.dev/viewer/?uri=github.com/TachyonConcepts/lake)

> Not just an allocator, but a memory lake.

**Lake** is a bump arena: one block of memory, taken from the system once,
handed out by moving a pointer and emptied all at once. As fast as I could
make it. An allocation is a few instructions, and the next one waits for it
only two of them.

It grows no further. What you get is a still, peaceful lake, not a swampy
heap. This is not a GC, not a toy arena, and not another abstraction. This
is your memory, and you're in charge.

And for when the worst case is anyone's guess, there is the `Sea`: the same
lake on the way in, which takes in more water when it runs out.

```toml
[dependencies]
lake = "1"
```

```rust
use lake::Lake;

let mut lake = Lake::new(1 << 20);
for request in 0..3u64 {
    let id = lake.alloc(request);
    let path = lake.alloc_str("/api/users");
    let mut body = lake.droplet();
    body.push_str("{\"id\":");
    body.write_u64(*id);
    body.push(b'}');
    send(path, body.finish());
    lake.reset(); // one store, and the lake is empty again
}
```

## What's in it

**`Lake`** owns its memory. `alloc(value)` moves a value in and hands back
`&mut T`. There are `alloc_str`, `alloc_slice_copy`, `alloc_slice_clone`,
`alloc_slice_fill_with`, uninitialized versions of all that, `alloc_layout`
for raw memory, and `try_` versions that return `Err(Full)` instead of
panicking. Allocations borrow the lake as `&self`, so you hold as many as
you like at once.

**`Droplet`** is bytes growing at the top of the lake: an HTTP response, a
JSON body, a log line. While it is the last thing in the lake, every write
lands right after the previous one: no capacity to guess, no reallocation,
no copy. If something else is allocated in between, the next write moves
the droplet up once and goes on from there. It writes strings, bytes and
integers, and does `fmt::Write` and `io::Write`.

**`SmallLake<N>`** is the same writer over `N` bytes inside its owner, on
the stack or in a struct. No heap at all.

**`LakeView`** is a lake over memory that belongs to somebody else: a
buffer on the stack, or a piece of a lake from `split`, which can be
emptied on its own.

**`Sea`** is a lake that never runs dry. When a chunk is full it takes in a
new one, twice as big, and goes on; a droplet that reaches the end of a
chunk moves on with it. Growing is the slow path, out of line, so on the
way in a sea is a lake: the same instructions, the same speed. `reset`
leaves one chunk that holds everything the round took, and gives the rest
back, so a sea emptied every round grows in the first big one and then
never calls the allocator again.

```rust
let mut sea = Sea::new(); // 4 KiB to start with, no guessing
for request in requests {
    let parsed = parse(&sea, request); // takes what it takes
    respond(parsed);
    sea.reset(); // after the first big request, one store
}
```

**Taking it back.** `reset` empties the lake. `snapshot` and `rewind` go
back to some point. `scope(|lake| ...)` runs a closure and takes back
everything it allocated:

```rust
let total = lake.scope(|lake| {
    let squares = lake.alloc_slice_fill_with(10, |i| i * i);
    squares.iter().sum::<usize>()
});
```

**`with_lake(|lake| ...)`** gives every thread a lake of its own, made on
first use and emptied for every call. Scratch memory for one request, one
message, one frame, with no setup and no locks.

**`FBC!`**, Forget-but-Controlled, moves a value to the heap for good and
hands back a `&'static mut`. For configuration and other things that live
as long as the program.

### Respect the lake. Know where you're swimming.

- The compiler guards the water. Every allocation borrows the lake and
  emptying it takes `&mut`, so a reference into a lake cannot outlive what
  it points to. That costs nothing at run time.
- A lake does not grow. When it runs dry, an allocation panics, or the
  `try_` version says `Full`. Size it for the worst case, or take a `Sea`.
- Destructors never run. A lake is for plain data, like an arena should be:
  a `String` put in a lake leaks its heap buffer.

## Speed

As far as I know, this is the fastest arena in Rust. It stays the fastest
until proven otherwise ;) Found something quicker? Add it to
[`race/contenders.rs`](race/contenders.rs) and send a PR.
It goes into the table, and I go looking for the next trick.

The proof is in the repository:

```sh
cargo test -p lake_race    # everyone hands out the same values
cargo bench -p lake_race   # and here is how fast
```

Every contender does the same work, the fastest way its API allows, and
the test checks that they all hand out the same values. Everybody starts
with a megabyte of room and is reset before every round, except the sea,
which starts with its default 4 KiB and grows to fit: its row is what a sea
costs once it has grown. typed-arena cannot be reset, so it gets a new
arena of the right size every round. `Box` and `String` are the heap, for
scale.

Measured with criterion on an i9-10900KF under Windows 10, pinned to one
core. Nanoseconds per round, lower is better.

One machine proves little, so GitHub runs the same race on its Linux
(x86_64 and ARM), macOS and Windows machines after every change to the code.
The tables are on the summary page of each
[Benchmarks run](https://github.com/TachyonConcepts/lake/actions/workflows/bench.yml).
Shared runners are noisy, so trust the order more than the digits.

**1000 × `u8`**

| | Windows |
|---|---:|
| **sea**, grown to fit | **797** |
| **lake** | **837** |
| blink-alloc | 1,141 |
| bumpalo | 1,154 |
| bump-scope | 1,196 |
| typed-arena | 1,254 |
| Box, the heap, for scale | 63,856 |

**1000 × `u64`**

| | Windows |
|---|---:|
| **lake** | **791** |
| **sea**, grown to fit | **809** |
| bumpalo | 1,188 |
| bump-scope | 1,294 |
| blink-alloc | 1,301 |
| typed-arena | 1,470 |
| Box, the heap, for scale | 63,376 |

**1000 × a 24-byte struct**

| | Windows |
|---|---:|
| **sea**, grown to fit | **1,022** |
| **lake** | **1,029** |
| bumpalo | 1,288 |
| blink-alloc | 1,380 |
| bump-scope | 1,407 |
| typed-arena | 1,652 |
| Box, the heap, for scale | 63,607 |

**1000 short strings**, HTTP header names and values

| | Windows |
|---|---:|
| **lake** | **1,665** |
| **sea**, grown to fit | **1,669** |
| bump-scope | 2,257 |
| blink-alloc | 2,261 |
| bumpalo | 2,345 |
| typed-arena | 11,514 |
| String, for scale | 67,566 |

**1000 slices** of 1 to 16 `u32`

| | Windows |
|---|---:|
| **lake** | **2,380** |
| **sea**, grown to fit | **2,382** |
| blink-alloc | 2,808 |
| bump-scope | 2,835 |
| bumpalo | 2,957 |
| typed-arena | 8,843 |
| Box, the heap, for scale | 69,686 |

**A linked list of 1000 nodes**, built and walked: what a parser does with its tree

| | Windows |
|---|---:|
| **lake** | **1,590** |
| **sea**, grown to fit | **1,605** |
| bumpalo | 2,089 |
| blink-alloc | 2,137 |
| bump-scope | 2,166 |
| typed-arena | 2,362 |
| Box, the heap, for scale | 53,313 |

**One HTTP response**, about 130 bytes with a number in the middle

| | Windows |
|---|---:|
| **lake, SmallLake** | **5.2** |
| **sea, Droplet** | **6.1** |
| **lake, Droplet** | **6.2** |
| bumpalo | 9.5 |
| bump-scope | 11.5 |
| String, reused | 7.4 |

In the last table the droplet grows in the lake with nothing to guess.
bumpalo gets a `String` with room for 256 bytes up front, bump-scope gets
its `MutBumpString`, which takes the rest of the chunk the way a droplet
does. `SmallLake` and the reused `String` keep their buffer between rounds
and allocate nothing at all. Numbers go through itoa for everyone but lake.

On slices the copying is most of the work, which is why the gap is
smallest there. The sea and the lake run the same instructions in all of
these loops: the few percent between them, either way, are where the code
happened to land in memory.

## How

**The position lives in the lake.** Arenas that grow keep their position
and end in a chunk header and reach it through a pointer first. A lake does
not grow, so the position, the end and the start are right there in the
struct: one dependent load less on every allocation. In a loop the compiler
keeps them in registers.

**Two instructions between allocations.** The next position is computed
from this one with an add and a mask: a type's size is always a multiple of
its alignment, so rounding the end up is the same as rounding the start up
and adding. Most arenas take three to five dependent steps there, and in a
loop of allocations that chain is what sets the pace. The bounds check sits
off that chain: the carry of that same add, and one comparison with the
end. For bytes and strings, which need no rounding, it is a subtraction and
a comparison.

**No `memcpy` for short things.** Strings and slices up to 64 bytes are
copied with two overlapping loads and stores of the right width, so a
header name or a small slice never pays for a function call. And they go
straight from register to memory: copied as values, the compiler parked
them on the stack first in a loop, which cost a tenth on slices.

**Droplets stay in registers.** A droplet keeps its own copy of where the
lake ends and never has its address taken on the fast path, so the
compiler sees through it. Right after a write it knows the droplet is still
on top, and drops that check: a run of `push_str` comes out as the stores
themselves, one comparison each, and one store of the new position.

**Numbers go straight into place.** Two digits at a time from a table of
pairs, the same one as in NanoClock and tachyon_json, written into the
lake where they belong. No temporary buffer, no `fmt`. Faster than itoa at
every length, from 10% on two digits to 30% on eight. The rare write that
finds no room for the longest number goes out of line, which took the code
of a whole HTTP response from 1,300 instructions to 900.

**The sea grows off the fast path.** A sea keeps the bounds of its current
chunk right in the struct, as a lake does, and copies the new ones in when
it moves on. Its allocations are the lake's few instructions and a call
that only happens once per chunk. Adding it cost the lake nothing: every
allocation in a `Lake` compiles to the same instructions as before the sea
was there, give or take the names of registers, checked in the assembly.

**The sea never gives its address away.** Not even on a slow path:
growing, `reset` and `rewind` get the chunks as values and hand the new
place back the same way. One call that took `&mut self`, anywhere in a
function, even in a branch never taken, and the compiler had to assume
that anything opaque could change the sea: the position went to memory
and back on every allocation, and a sea was 40% slower than a lake.

**Nothing is touched in advance.** `Lake::new` takes the memory from the
system and does not zero it, so a big lake costs nothing until it is used.

### About `unsafe`

Speed comes first in the Tachyon projects, so the `unsafe` stays wherever
it buys some: writes into room checked once instead of per byte, unaligned
loads and stores, handing out memory the borrow checker cannot see into.
Every pointer carries the provenance of the whole buffer, and the copies
are `memcpy` of a fixed size, so padding stays padding and pointers stay
pointers. Every `unsafe` block says why it holds, and CI runs the tests
under Miri, with strict provenance, under both the stacked and the tree
borrows rules, and on a big-endian machine.

What reaches the public API is two functions that say `unsafe` on the tin:
`alloc_unchecked`, for a batch whose room was checked once, and
`SmallLake::write_unchecked`. Everything else is safe to call.

### What was wrong with 0.2

0.2 was written in a hurry, and in a bad time, and it showed. `split`
handed out a view that outlived its lake. Droplets kept a raw pointer to a
lake that could move. `alloc_struct` handed out `&mut T` to whatever bytes
were there before, `deserialize` read any type out of any bytes, and
`Void<T>` sent the same `&mut T` to several threads at once. `SmallLake`
quietly wrapped around and wrote over its own data when it was full. The
thread lake never emptied. And it was all built with `target-cpu=native`,
with a benchmark that compared different work, so the speed in its README
was the speed of nothing in particular.

1.0 keeps the ideas and the name. The whole list, and how to move over, is
in the [changelog](CHANGELOG.md).

## Features

- `std` (default): `with_lake`, and `io::Write` for the writers.
- `alloc`: `Lake` and `Sea`, which take their memory from the global
  allocator.

Without them the crate is `no_std` and allocates nothing itself:
`LakeView` runs over a buffer you give it, `SmallLake` over its own.

## Minimum Rust version

1.85 (edition 2024). CI builds and tests the library with it. The race in
`race/` brings along the other crates, and some of them want newer Rust.

## License

MIT or Apache-2.0, at your option.
