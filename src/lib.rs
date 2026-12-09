//! A memory lake: a block of memory you allocate from by moving a pointer,
//! and empty all at once. As fast as I could make it.
//!
//! ```
//! use lake::Lake;
//!
//! let mut lake = Lake::new(1 << 20);
//! for request in 0..3 {
//!     let id = lake.alloc(request);
//!     let path = lake.alloc_str("/api/users");
//!     let mut body = lake.droplet();
//!     body.push_str("{\"id\":");
//!     body.write_u64(*id);
//!     body.push(b'}');
//!     assert!(path.starts_with("/api"));
//!     assert!(body.finish().starts_with(b"{\"id\":"));
//!     lake.reset(); // one store, and the lake is empty again
//! }
//! ```
//!
//! - [`Lake`] owns its memory, [`LakeView`] borrows it: a stack buffer, or a
//!   piece of a lake split off with [`Lake::split`].
//! - [`Sea`] is a lake that grows: when a chunk is full it takes in a new
//!   one, and on the way in it is exactly as fast as a lake.
//! - [`Droplet`] is bytes growing in place at the top of a lake, and
//!   [`Brook`] is values doing the same: a `Vec` that never reallocates.
//! - [`SmallLake`] is a fixed buffer inside its owner, for building
//!   responses without the heap.
//! - [`with_lake`] is a lake per thread, emptied for every call.
//! - [`Lake::snapshot`], [`Lake::rewind`] and [`Lake::scope`] take back
//!   what was allocated since some point.
//!
//! Every allocation borrows the lake and emptying it takes `&mut`, so the
//! compiler rules out use after reset. That check is free at run time,
//! which is what lets everything else be a few instructions long.
//!
//! # Features
//!
//! - `std` (default): [`with_lake`], and `std::io::Write` for the writers.
//! - `alloc`: [`Lake`] and [`Sea`], which take their memory from the global
//!   allocator.
//! - `allocator-api2`: `Allocator` from the
//!   [allocator-api2](https://docs.rs/allocator-api2) crate for `&Lake`,
//!   `&LakeView` and `&Sea`. Then `Vec`, `Box` and hashbrown's `HashMap`
//!   live in a lake, and go away with it in one `reset`.
//! - `allocator-api2-04`: the same for allocator-api2 0.4, which
//!   blink-alloc uses. The trait is the same, the crates are not.
//!
//! Without `std` and `alloc` the crate is `no_std` and allocates nothing itself:
//! [`LakeView`] runs over a buffer you give it, [`SmallLake`] over its own.

#![no_std]
#![warn(missing_docs)]

#[cfg(feature = "alloc")]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

#[cfg(any(feature = "allocator-api2", feature = "allocator-api2-04"))]
mod allocator;
mod bed;
mod brook;
mod droplet;
mod fbc;
mod lake;
mod raw;
#[cfg(feature = "alloc")]
mod sea;
mod small_lake;
#[cfg(feature = "std")]
mod thread;
mod writer;

pub use bed::Full;
pub use brook::Brook;
pub use droplet::Droplet;
#[cfg(feature = "alloc")]
pub use lake::Lake;
pub use lake::{LakeView, Snapshot};
#[cfg(feature = "alloc")]
pub use sea::Sea;
pub use small_lake::SmallLake;
#[cfg(feature = "std")]
pub use thread::{DEFAULT_SIZE, thread_lake_init, with_lake};

#[cfg(feature = "alloc")]
#[doc(hidden)]
pub mod __private {
    pub use alloc::boxed::Box;
}
