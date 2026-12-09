use core::fmt;
use core::mem::MaybeUninit;

use crate::writer::{writer_api, writer_traits};

/// A little lake that lives inside its owner, on the stack or in a struct:
/// `N` bytes and a length, no heap at all. Made for building a response or
/// a header line and sending it off.
///
/// ```
/// use lake::SmallLake;
///
/// let mut out = SmallLake::<128>::new();
/// out.push_str("HTTP/1.1 200 OK\r\nContent-Length: ");
/// out.write_u64_padded(13, 2);
/// out.push_str("\r\n\r\nHello, World!");
/// assert_eq!(out.as_bytes(), b"HTTP/1.1 200 OK\r\nContent-Length: 13\r\n\r\nHello, World!");
/// out.clear();
/// ```
///
/// Writes check the room left once and copy short pieces without a call to
/// `memcpy`. A write that does not fit panics, or with
/// [`try_write`](Self::try_write) returns [`Full`](crate::Full) and writes
/// nothing.
#[derive(Clone, Copy)]
pub struct SmallLake<const N: usize> {
    len: usize,
    buf: [MaybeUninit<u8>; N],
}

impl<const N: usize> SmallLake<N> {
    /// An empty small lake. Nothing is zeroed, so it costs nothing.
    #[inline(always)]
    pub const fn new() -> Self {
        Self {
            len: 0,
            buf: [MaybeUninit::uninit(); N],
        }
    }

    /// Empties it.
    #[inline(always)]
    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// How many bytes are written.
    #[inline(always)]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether nothing is written.
    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// `N`.
    #[inline(always)]
    pub const fn capacity(&self) -> usize {
        N
    }

    /// How many more bytes fit.
    #[inline(always)]
    pub fn remaining(&self) -> usize {
        N - self.len
    }

    /// Keeps only the first `len` bytes. Does nothing if there are fewer.
    #[inline(always)]
    pub fn truncate(&mut self, len: usize) {
        self.len = self.len.min(len);
    }

    /// The room after the bytes, for writing into before
    /// [`set_len`](Self::set_len).
    #[inline(always)]
    pub fn spare_capacity_mut(&mut self) -> &mut [MaybeUninit<u8>] {
        &mut self.buf[self.len..]
    }

    /// Sets the number of bytes.
    ///
    /// # Safety
    ///
    /// `len` must be at most `N`, and every byte up to it written.
    #[inline(always)]
    pub unsafe fn set_len(&mut self, len: usize) {
        debug_assert!(len <= N, "set_len past the end");
        self.len = len;
    }

    /// The bytes written.
    #[inline(always)]
    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: the first `len` bytes were written.
        unsafe { core::slice::from_raw_parts(self.buf.as_ptr().cast(), self.len) }
    }

    /// The bytes written, to change in place.
    #[inline(always)]
    pub fn as_bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: as in `as_bytes`.
        unsafe { core::slice::from_raw_parts_mut(self.buf.as_mut_ptr().cast(), self.len) }
    }

    /// The bytes written as a `str`, checked to be UTF-8.
    #[inline]
    pub fn as_str(&self) -> Result<&str, core::str::Utf8Error> {
        core::str::from_utf8(self.as_bytes())
    }

    /// Appends `bytes` without checking for room.
    ///
    /// # Safety
    ///
    /// There must be room for them:
    /// `bytes.len() <= self.remaining()`.
    #[inline(always)]
    pub unsafe fn write_unchecked(&mut self, bytes: &[u8]) {
        debug_assert!(
            bytes.len() <= self.remaining(),
            "write_unchecked past the end"
        );
        // SAFETY: the room is the caller's promise.
        unsafe {
            crate::raw::copy(
                bytes.as_ptr(),
                self.buf.as_mut_ptr().add(self.len).cast(),
                bytes.len(),
            );
        }
        self.len += bytes.len();
    }

    #[inline(always)]
    unsafe fn spare(&mut self, max: usize) -> Option<*mut u8> {
        if max > N - self.len {
            return None;
        }
        // SAFETY: `len <= N`.
        Some(unsafe { self.buf.as_mut_ptr().add(self.len).cast() })
    }

    #[inline(always)]
    unsafe fn advance(&mut self, n: usize) {
        self.len += n;
    }

    writer_api!();
}

writer_traits!([const N: usize] SmallLake<N>);

impl<const N: usize> Default for SmallLake<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> AsRef<[u8]> for SmallLake<N> {
    fn as_ref(&self) -> &[u8] {
        self.as_bytes()
    }
}

impl<const N: usize> fmt::Debug for SmallLake<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        crate::writer::debug_bytes(f, "SmallLake", self.as_bytes())
    }
}
