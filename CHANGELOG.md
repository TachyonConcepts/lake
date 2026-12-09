# Changelog

## 1.0.0

Rewritten from scratch; the API is different.

- `Lake::new(capacity)` takes the size at run time, not as a const
  generic, and takes the memory from the system without zeroing it.
- Allocations borrow the lake as `&self`, so you can hold as many as you
  like at once, and emptying it (`reset`, `rewind`) takes `&mut self`, so the
  compiler rules out use after reset. No generation counters, no run-time
  checks for it.
- `alloc`, `alloc_with`, `alloc_uninit`, `alloc_str`, `alloc_slice_copy`,
  `alloc_slice_clone`, `alloc_slice_fill_with`, `alloc_slice_uninit`,
  `alloc_layout`, each with a `try_` version where it makes sense that
  returns `Err(Full)` instead of panicking. `alloc_unchecked` for a batch
  whose room was checked once.
- `Droplet`: bytes growing in place at the top of the lake, with no
  capacity to guess and no copy. It moves up once if something else is
  allocated meanwhile, and gives its bytes back when dropped on top. Writes
  strings, bytes and integers, and implements `fmt::Write` and `io::Write`.
- `Brook<T>`: values growing at the top of the lake, a `Vec` that never
  reallocates. It takes room ahead of time, twice as much every time it
  runs out, and grows in place while it is on top, so it never copies
  itself; other allocations go above its room meanwhile. `finish` gives
  the unused room back and hands out `&mut [T]`. `push`, `extend`,
  `extend_from_slice`, `pop`, `truncate`, `reserve`, `spare_capacity_mut`
  and `set_len`, as on a `Vec`.
- Droplets and small lakes have `reserve`, `try_reserve`,
  `spare_capacity_mut`, `set_len` and `truncate` too, for code that writes
  into the room itself, a JSON writer say.
- `allocator-api2` feature: `Allocator` for `&Lake`, `&LakeView` and
  `&Sea`, so that `Vec`, `Box` and hashbrown's `HashMap` live in a lake and
  go away with it in one `reset`. Growing the last allocation is in place,
  freeing it gives the memory back. `allocator-api2-04` does the same for
  allocator-api2 0.4.
- `SmallLake<N>`: the same writer over a buffer inside its owner.
- `LakeView` runs over memory you give it, a buffer on the stack or a piece
  of a lake from `split`. Everything a `Lake` does, a view does too.
- `Sea`: a lake that grows. When a chunk is full it takes in a new one,
  twice as big. On the way in it runs the lake's own code, so it is just as
  fast, and `reset` leaves one chunk that holds the whole round, so a sea
  emptied every round stops calling the allocator after the first big one.
  A droplet in a sea moves on to a new chunk when it reaches the end of
  one.
- `scope(|lake| ...)` takes back everything allocated inside.
  `snapshot` and `rewind` for the same by hand.
- `with_lake(|lake| ...)` gives every thread its own lake, set up on first
  use and emptied for every call.
- `FBC!` hands out a `&'static mut T` from a leaked `Box`.
- `no_std`: without the `std` feature there is no thread lake and no
  `io::Write`; without `alloc` there is no `Lake` and no `Sea`, but
  `LakeView` and `SmallLake` still work.
- 1.1 to 1.5 times as fast as the fastest of bumpalo, bump-scope and
  blink-alloc on every job in the race, and 1.4 times as fast as bumpalo at
  building an HTTP response (1.8 with `SmallLake`). A brook pushes 2.5
  times as fast as bumpalo's `Vec`. A `Sea` keeps the same pace once it has
  grown.
- MSRV is 1.85.

Fixed, from 0.2:

- `split` returned a `LakeView<'static>` into the lake's buffer, which
  outlived the lake when it was dropped.
- Droplets kept a raw pointer to their lake, which dangled as soon as the
  lake moved. `Lake` was `Clone`, which made that easy.
- `alloc_struct` and `alloc_slice` handed out `&mut T` to memory holding
  whatever was there before, which is undefined behavior for most types.
- `deserialize` read any `Copy` type out of raw bytes, without checking
  alignment or whether the bytes were valid for the type.
- `Droplet::leak` turned lake memory into `&'static`, which the next reset
  overwrote.
- `Void<T>` copied a `&mut T` and sent it to other threads.
- `SmallLake::write` silently wrapped around to the start when the data did
  not fit, `write_byte` did the same, and `write_num_str_fixed` did not
  check the room at all.
- `Lake::new` built the buffer on the stack first, which overflowed it for
  big lakes, and allocated a `Vec` for marks on every call.
- `process` made a `Vec` on the heap and copied it into the lake.
- `with_lake!` panicked unless `thread_lake_init` ran first, and never
  emptied the lake between calls, so it filled up and stayed full.
- `is_valid` printed to stdout.
- `.cargo/config.toml` built with `target-cpu=native` and AVX2, so the
  speed in the old README was the speed on my CPU, and the benchmark there
  compared different work. The new race is in `race/`, every contender does
  the same work, and a test checks that.
- CI never ran: `runs-on: rust:latest` is not a runner.

Moving from 0.2:

| 0.2 | 1.0 |
|---|---|
| `Lake::<SIZE>::new()` | `Lake::new(size)` |
| `lake.alloc::<N>()` → `Droplet<N>` | `lake.alloc_slice_uninit::<u8>(n)` or `lake.droplet()` |
| `lake.alloc_struct::<T>()` | `lake.alloc(value)`, `lake.alloc_uninit::<T>()` |
| `lake.alloc_slice::<T>(n)` | `lake.alloc_slice_fill_with(n, f)`, `alloc_slice_copy`, `alloc_slice_uninit` |
| `lake.process(\|max\| vec)` → `DropletDyn` | `let mut d = lake.droplet(); d.write(...)` |
| `mark`, `reset_to_mark`, `move_mark` | `snapshot`, `rewind`, `scope` |
| `sandbox()`, `commit()` | `scope`, or `snapshot` and `rewind` |
| `lake.split(len)?` | `lake.split(len)` |
| `thread_lake_init(); with_lake!(\|lake\| ...)` | `with_lake(\|lake\| ...)` |
| `droplet.leak()` | `droplet.finish()`, for as long as the lake is borrowed |
| `droplet.deserialize::<T>()` | gone; `bytemuck` or `zerocopy` do it soundly |
| `set_zeroing(true)` | gone |
| `SmallLake::build()` | `SmallLake::new()` |
| `small.reset_pos()` | `small.clear()` |
| `unsafe { small.write(ptr, len) }` | `small.write(bytes)`, `small.push_str(s)` |
| `unsafe { small.write_num_str(n) }` | `small.write_u64(n)` |
| `unsafe { small.write_num_str_fixed(n, width) }` | `small.write_u64_padded(n, width)` |
| `small.buf[..small.pos]`, `unsafe { small.as_slice() }` | `small.as_bytes()` |
| `FBC!(v)` → `Void<T>` | `FBC!(v)` → `&'static mut T` |
| `Void<T>` | gone |

## 0.2.0

Droplets with generation checks, `LakeView`, sandboxes, the thread lake,
`SmallLake`.

## 0.1.0

First release.
