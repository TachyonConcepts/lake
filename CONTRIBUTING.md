# Contributing

Short version: make it faster without making it wrong.

## Making it faster

1. Run `cargo bench -p lake_race` on main and keep the numbers.
2. Change things.
3. Run `cargo test`. The tests check alignment for everything from `u8` to
   page-aligned structs, that allocations never overlap, that a full lake
   says no and takes nothing, that droplets keep their bytes when something
   lands on top of them, and that every number written is the one `Display`
   writes.
4. Run `cargo bench -p lake_race` again. Put both sets of numbers in the PR,
   with your CPU.

Criterion is noisy on laptops and in VMs. Anything under about 3% is
weather. On a busy machine, pin the benchmark to one core at high priority.

When the change is in the hot path, look at the assembly too. The whole
point of lake is how few instructions an allocation takes, and the
benchmark is not the only one who notices one more.

## About `unsafe`

Speed comes first here, so `unsafe` is welcome where it buys some: writes
into room checked once instead of per byte, unaligned loads and stores,
handing out memory the borrow checker cannot see into. It is not welcome
where safe code compiles to the same thing. Every `unsafe` block says in a
`SAFETY:` comment why it holds, and CI runs the tests under Miri, with
strict provenance and under both the stacked and the tree borrows rules,
and on a big-endian target.

## Adding a contender

Found an arena that is faster? The race lives in `race/`, a crate of its
own. Add a function for the newcomer to `race/contenders.rs`, next to the
others in the module for the job, and put it in `race/same_results.rs` and
`race/speed.rs`. `cargo test -p lake_race` then checks that it hands out
the same values as everybody else, and `cargo bench -p lake_race` races
it. If it wins, it goes into the README table and I have homework.

## Before sending a PR

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test
```

CI runs these on Linux (x86_64 and ARM), macOS and Windows, runs the
library's tests on 32-bit Linux, under Miri and with Rust 1.85, builds it
without `std` for a microcontroller and for wasm, and checks the public API
against the last release for breaking changes.

## License

Unless you say otherwise, anything you contribute is licensed as
MIT OR Apache-2.0, like the rest of the crate.
