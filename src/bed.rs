// The lake bed: a bump pointer and the bounds of the memory it walks over.
// `Lake` and `LakeView` are both a bed with a different owner.
//
// The position and the end live right here, in the struct. Arenas that
// grow keep them in a chunk header and reach it through a pointer first;
// a lake does not grow, so it does not need the detour. That is one
// dependent load less on every allocation.

use core::cell::Cell;
use core::fmt;
use core::ptr::NonNull;

pub(crate) struct Bed {
    /// Address of the next free byte. Never below `base`, never past `end`.
    pos: Cell<usize>,
    /// Address one past the last byte.
    end: usize,
    /// The first byte. Every pointer handed out is made from this one with
    /// `with_addr`, so it carries the provenance of the whole buffer.
    base: NonNull<u8>,
}

impl Bed {
    /// # Safety
    ///
    /// `len` bytes at `base` must stay valid for writes for as long as the
    /// bed is used, and nothing else may touch them meanwhile.
    #[inline(always)]
    pub(crate) unsafe fn new(base: NonNull<u8>, len: usize) -> Self {
        let start = base.as_ptr() as usize;
        Self {
            pos: Cell::new(start),
            end: start + len,
            base,
        }
    }

    #[inline(always)]
    pub(crate) fn start(&self) -> usize {
        self.base.as_ptr() as usize
    }

    #[inline(always)]
    pub(crate) fn pos(&self) -> usize {
        self.pos.get()
    }

    /// # Safety
    ///
    /// `pos` must be between `start()` and `end()`, and no live allocation
    /// may reach past it.
    #[inline(always)]
    pub(crate) unsafe fn set_pos(&self, pos: usize) {
        debug_assert!(self.start() <= pos && pos <= self.end);
        self.pos.set(pos);
    }

    #[inline(always)]
    pub(crate) fn end(&self) -> usize {
        self.end
    }

    #[inline(always)]
    pub(crate) fn capacity(&self) -> usize {
        self.end - self.start()
    }

    #[inline(always)]
    pub(crate) fn used(&self) -> usize {
        self.pos.get() - self.start()
    }

    #[inline(always)]
    pub(crate) fn remaining(&self) -> usize {
        self.end - self.pos.get()
    }

    /// A pointer to `addr`, with the buffer's provenance.
    #[inline(always)]
    pub(crate) fn at(&self, addr: usize) -> *mut u8 {
        self.base.as_ptr().with_addr(addr)
    }

    /// Takes `size` bytes aligned to `align` off the top, or says no.
    ///
    /// `size` must be at most `isize::MAX` and `align` a power of two,
    /// which every `Layout` and every slice in memory already are.
    ///
    /// The next position comes out of this one in two instructions, an
    /// add and a mask, so one allocation in a loop waits for the one
    /// before it only that long. The check is off that path, and a single
    /// comparison.
    #[inline(always)]
    pub(crate) fn bump(&self, size: usize, align: usize) -> Option<NonNull<u8>> {
        let pos = self.pos.get();
        let mask = !(align - 1);
        let (at, new) = if size & (align - 1) == 0 {
            // A type's size is always a multiple of its alignment, and
            // then rounding the end up is the same as rounding the start
            // up and adding: one step instead of two. With constants the
            // other branch is gone at compile time.
            let new = pos.wrapping_add(align - 1 + size) & mask;
            (new.wrapping_sub(size), new)
        } else {
            let at = pos.wrapping_add(align - 1) & mask;
            (at, at.wrapping_add(size))
        };
        // Either addition can wrap around only near the top of the address
        // space, and then `new` lands below `pos`: the subtraction turns
        // that into a huge number, which fails the same comparison as
        // running past the end.
        if new.wrapping_sub(pos) > self.end - pos {
            return None;
        }
        self.pos.set(new);
        // SAFETY: `at` is inside the buffer, which does not start at null.
        Some(unsafe { NonNull::new_unchecked(self.at(at)) })
    }

    /// `bump` without asking.
    ///
    /// # Safety
    ///
    /// There must be room: `size` bytes after aligning to `align`.
    #[inline(always)]
    pub(crate) unsafe fn bump_unchecked(&self, size: usize, align: usize) -> NonNull<u8> {
        let at = (self.pos.get() + (align - 1)) & !(align - 1);
        debug_assert!(at + size <= self.end, "bump_unchecked past the end");
        self.pos.set(at + size);
        // SAFETY: as in `bump`, with the room vouched for by the caller.
        unsafe { NonNull::new_unchecked(self.at(at)) }
    }
}

impl fmt::Debug for Bed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} of {} bytes used", self.used(), self.capacity())
    }
}

/// The lake ran dry: there is not enough room left for what was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Full;

impl fmt::Display for Full {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the lake is full")
    }
}

impl core::error::Error for Full {}

/// The panic behind every allocation that does not fit. Out of line and
/// cold, so the fast path stays a few instructions long.
#[cold]
#[inline(never)]
#[track_caller]
pub(crate) fn full(asked: usize, left: usize) -> ! {
    panic!("the lake is full: asked for {asked} bytes, {left} left")
}
