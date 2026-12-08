use core::cell::RefCell;

use crate::Lake;

/// The size of the lake every thread gets, unless told otherwise with
/// [`thread_lake_init`].
pub const DEFAULT_SIZE: usize = 64 * 1024;

std::thread_local! {
    static THREAD_LAKE: RefCell<Lake> = RefCell::new(Lake::new(DEFAULT_SIZE));
}

/// Gives the thread's own lake of [`DEFAULT_SIZE`] bytes a different size.
/// Optional: the lake is made on first use anyway.
pub fn thread_lake_init(capacity: usize) {
    THREAD_LAKE.with(|lake| *lake.borrow_mut() = Lake::new(capacity));
}

/// Runs `f` with the thread's own lake, emptied first. No locks, no
/// sharing, no setup: scratch memory for one request, one message, one
/// frame.
///
/// ```
/// let len = lake::with_lake(|lake| {
///     let mut line = lake.droplet();
///     line.push_str("GET /");
///     line.write_u64(42);
///     line.finish().len()
/// });
/// assert_eq!(len, 7);
/// ```
///
/// Nothing allocated inside can leave the closure; the next call starts
/// from an empty lake.
///
/// # Panics
///
/// When called from inside `f`: the lake is busy.
#[inline]
pub fn with_lake<R>(f: impl FnOnce(&Lake) -> R) -> R {
    THREAD_LAKE.with(|lake| {
        let Ok(mut lake) = lake.try_borrow_mut() else {
            panic!("with_lake inside with_lake: the thread's lake is busy")
        };
        lake.reset();
        f(&lake)
    })
}
