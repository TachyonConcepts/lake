use core::fmt;
use core::mem::{ManuallyDrop, MaybeUninit};
use core::ptr::NonNull;

use crate::bed::Bed;
use crate::writer::{writer_api, writer_traits};

/// Bytes growing at the top of a lake: an HTTP response, a JSON body, a
/// line of a log. Made with [`Lake::droplet`](crate::Lake::droplet), or
/// the same method of a view or a [`Sea`](crate::Sea).
///
/// While the droplet is the last thing in the lake, every write lands
/// right after the previous one and the droplet grows in place: no
/// capacity to guess, no reallocation, no copy. If something else is
/// allocated from the lake in between, the next write moves the droplet up
/// once and goes on from there. In a sea, a droplet that reaches the end of
/// a chunk moves on to the next one, so it never runs dry.
///
/// [`finish`](Droplet::finish) leaves the bytes in the lake and hands them
/// out. A droplet dropped without finishing gives its bytes back, when it
/// is still on top.
///
/// ```
/// let lake = lake::Lake::new(1024);
/// let mut line = lake.droplet();
/// line.push_str("took ");
/// line.write_u64(1500);
/// line.push_str(" ns");
/// assert_eq!(line.finish(), b"took 1500 ns");
/// ```
pub struct Droplet<'a> {
    bed: &'a Bed,
    /// The first byte, with the provenance of the whole lake.
    start: NonNull<u8>,
    len: usize,
    /// The lake's end, kept here. Read through `bed` it would be loaded
    /// again after every write, since the compiler cannot tell the bytes
    /// written from the lake itself.
    end: usize,
}

impl<'a> Droplet<'a> {
    #[inline(always)]
    pub(crate) fn new(bed: &'a Bed) -> Self {
        // SAFETY: the position is inside the lake, which is never at null.
        let start = unsafe { NonNull::new_unchecked(bed.at(bed.pos())) };
        Self {
            bed,
            start,
            len: 0,
            end: bed.end(),
        }
    }

    /// Address one past the last byte written.
    #[inline(always)]
    fn top(&self) -> usize {
        self.start.as_ptr() as usize + self.len
    }

    /// How many bytes are written.
    #[inline(always)]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether nothing is written yet.
    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// How many more bytes fit where the droplet is, if nothing else is
    /// allocated meanwhile. In a lake that is all; in a sea, the droplet
    /// moves on to a new chunk after that.
    #[inline(always)]
    pub fn remaining(&self) -> usize {
        let pos = self.bed.pos();
        let room = self.bed.end() - pos;
        if pos == self.top() {
            room
        } else {
            // Not on top: the next write moves the bytes up first.
            room.saturating_sub(self.len)
        }
    }

    /// The bytes written so far.
    #[inline(always)]
    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: `len` bytes at `start` were written and belong to us.
        unsafe { core::slice::from_raw_parts(self.start.as_ptr(), self.len) }
    }

    /// The bytes written so far, to change in place.
    #[inline(always)]
    pub fn as_bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: as in `as_bytes`, and `&mut self` makes it unique.
        unsafe { core::slice::from_raw_parts_mut(self.start.as_ptr(), self.len) }
    }

    /// Keeps the first `len` bytes and forgets the rest, which go back to
    /// the lake if nothing was allocated after them. Does nothing if there
    /// are fewer.
    #[inline(always)]
    pub fn truncate(&mut self, len: usize) {
        if len < self.len {
            // SAFETY: shorter, so nothing unwritten is kept.
            unsafe { self.set_len(len) }
        }
    }

    /// The room after the bytes, as far as the lake goes, for writing into
    /// before [`set_len`](Self::set_len). Nothing, when something was
    /// allocated after the droplet: [`reserve`](Self::reserve) moves it up.
    #[inline(always)]
    pub fn spare_capacity_mut(&mut self) -> &mut [MaybeUninit<u8>] {
        let top = self.top();
        let room = if self.bed.pos() == top {
            self.end - top
        } else {
            0
        };
        // SAFETY: on top, everything up to the end of the lake is free and
        // nobody else's; otherwise the slice is empty.
        unsafe { core::slice::from_raw_parts_mut(self.start.as_ptr().add(self.len).cast(), room) }
    }

    /// Sets the number of bytes.
    ///
    /// # Safety
    ///
    /// `len` must be at most [`len`](Self::len) plus the length of
    /// [`spare_capacity_mut`](Self::spare_capacity_mut), and every byte up
    /// to it written.
    #[inline(always)]
    pub unsafe fn set_len(&mut self, len: usize) {
        // Only a droplet on top has spare room, so a longer one is on top;
        // a shorter one gives its tail back only if it is.
        let on_top = len > self.len || self.bed.pos() == self.top();
        self.len = len;
        if on_top {
            // SAFETY: on top, and the caller vouches for the new end.
            unsafe { self.bed.set_pos(self.top()) }
        }
    }

    /// Forgets everything written. The bytes go back to the lake, if
    /// nothing was allocated after them.
    #[inline(always)]
    pub fn clear(&mut self) {
        if self.bed.pos() == self.top() {
            // SAFETY: on top, and the bytes are ours to give back.
            unsafe { self.bed.set_pos(self.start.as_ptr() as usize) }
        }
        self.len = 0;
    }

    /// Leaves the bytes in the lake and hands them out, for as long as the
    /// lake is borrowed.
    #[inline(always)]
    pub fn finish(self) -> &'a mut [u8] {
        let this = ManuallyDrop::new(self);
        // SAFETY: the bytes were written, are below the lake's position,
        // and nothing else points to them.
        unsafe { core::slice::from_raw_parts_mut(this.start.as_ptr(), this.len) }
    }

    /// [`finish`](Self::finish) as a `str`, checked to be UTF-8. Strings
    /// and numbers always are; only [`write`](Self::write) and
    /// [`push`](Self::push) can make it otherwise.
    #[inline]
    pub fn finish_str(self) -> Result<&'a mut str, core::str::Utf8Error> {
        core::str::from_utf8_mut(self.finish())
    }

    /// Room for `max` more bytes at the end.
    ///
    /// # Safety
    ///
    /// The bytes written there have to be passed to `advance`.
    #[inline(always)]
    unsafe fn spare(&mut self, max: usize) -> Option<*mut u8> {
        let top = self.top();
        // On top, and enough room: two comparisons. Right after a write
        // the compiler knows the first one holds and drops it.
        if self.bed.pos() != top || max > self.end - top {
            self.start = move_up(self.bed, self.start, self.len, max)?;
            // A sea may have moved on to a new chunk.
            self.end = self.bed.end();
        }
        // SAFETY: `len` bytes past the start are inside the lake.
        Some(unsafe { self.start.as_ptr().add(self.len) })
    }

    /// The first `n` spare bytes are written.
    ///
    /// # Safety
    ///
    /// `n` at most what `spare` was asked for, and written.
    #[inline(always)]
    unsafe fn advance(&mut self, n: usize) {
        self.len += n;
        // SAFETY: `spare` made sure the room is there and on top.
        unsafe { self.bed.set_pos(self.top()) }
    }

    writer_api!();
}

writer_traits!([] Droplet<'_>);

/// The slow way to room at the end: something was allocated after the
/// droplet, or the lake is nearly full. Moves the bytes up to the top if
/// they and `max` more fit there; in a sea that is out of room, to the
/// start of a new chunk. Returns where they are now.
///
/// A free function and not a method, so that the droplet itself never has
/// its address taken and stays in registers on the fast path.
#[cold]
#[inline(never)]
fn move_up(bed: &Bed, start: NonNull<u8>, len: usize, max: usize) -> Option<NonNull<u8>> {
    let pos = bed.pos();
    let on_top = pos == start.as_ptr() as usize + len;
    let room = bed.end() - pos;
    if on_top || len > room || max > room - len {
        // On top already, or no room up there either. A lake gives up; a
        // sea takes in a chunk with room for all of it.
        #[cfg(feature = "alloc")]
        let grown = crate::sea::grow(bed, len.checked_add(max)?);
        #[cfg(not(feature = "alloc"))]
        let grown = false;
        if !grown {
            return None;
        }
    }
    let pos = bed.pos();
    let to = bed.at(pos);
    // SAFETY: the old bytes are ours, the new place above `pos` is free,
    // and the two do not overlap since everything at and above `pos` is,
    // in the same chunk or in a new one.
    unsafe {
        core::ptr::copy_nonoverlapping(start.as_ptr(), to, len);
        bed.set_pos(pos + len);
        Some(NonNull::new_unchecked(to))
    }
}

impl Drop for Droplet<'_> {
    /// Gives the bytes back, if nothing was allocated after them.
    #[inline]
    fn drop(&mut self) {
        if self.bed.pos() == self.top() {
            // SAFETY: the droplet is on top, and its bytes go with it.
            unsafe { self.bed.set_pos(self.start.as_ptr() as usize) }
        }
    }
}

impl AsRef<[u8]> for Droplet<'_> {
    fn as_ref(&self) -> &[u8] {
        self.as_bytes()
    }
}

impl fmt::Debug for Droplet<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        crate::writer::debug_bytes(f, "Droplet", self.as_bytes())
    }
}
