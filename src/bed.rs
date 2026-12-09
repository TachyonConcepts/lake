// The lake bed: a bump pointer and the bounds of the memory it walks over.
// `Lake`, `LakeView` and `Sea` are all a bed with a different owner.
//
// The position and the end live right here, in the struct. Arenas that
// grow keep them in a chunk header and reach it through a pointer first;
// here they are one load away, for a sea too: when a sea moves on to a new
// chunk, it copies the bounds of that chunk in. That is one dependent load
// less on every allocation.

use core::cell::Cell;
use core::fmt;
use core::ptr::NonNull;

pub(crate) struct Bed {
    /// Address of the next free byte. Never below `base`, never past `end`.
    pos: Cell<usize>,
    /// Address one past the last byte.
    end: Cell<usize>,
    /// The first byte. Every pointer handed out is made from this one with
    /// `with_addr`, so it carries the provenance of the whole buffer.
    base: Cell<NonNull<u8>>,
    /// In a sea, the chunk being filled. Always `None` in a lake, which
    /// never grows; nothing on the fast path looks at it.
    #[cfg(feature = "alloc")]
    shore: Cell<Option<NonNull<Shore>>>,
    /// In a sea, an empty chunk kept after a rewind, for the next time it
    /// grows.
    #[cfg(feature = "alloc")]
    spare: Cell<Option<NonNull<Shore>>>,
}

/// The header at the start of every chunk of a sea, a cache line long so
/// that the memory after it starts on one too.
///
/// It sits before the memory and not after it, which keeps the chunks
/// apart: two chunks can be neighbours in the address space, but between
/// the end of one and the first free byte of the next there is always a
/// header. So an address that is the top of one chunk is never the top of
/// another, and a droplet that sees the position at its own end knows it
/// is still in its own chunk.
#[cfg(feature = "alloc")]
#[repr(C, align(64))]
pub(crate) struct Shore {
    /// The chunk filled before this one.
    pub(crate) prev: Option<NonNull<Shore>>,
    /// The whole chunk, this header included.
    pub(crate) size: usize,
}

/// Where a sea stands, as values: the chunk being filled and the position
/// in it.
///
/// The slow path of a sea gets its chunks and hands one of these back,
/// instead of getting the address of the bed. A call that never sees that
/// address cannot change the bed, so in a loop of allocations the compiler
/// keeps the position in a register right across it, as in a lake. Given
/// `&Bed`, it wrote the position back to memory and read it again on every
/// allocation, and a sea was 40% slower than a lake.
#[cfg(feature = "alloc")]
#[derive(Clone, Copy)]
pub(crate) struct Tide {
    pub(crate) pos: usize,
    pub(crate) end: usize,
    pub(crate) base: NonNull<u8>,
    pub(crate) shore: NonNull<Shore>,
}

#[cfg(feature = "alloc")]
impl Tide {
    /// The chunk behind `shore`, empty.
    ///
    /// # Safety
    ///
    /// `shore` heads a live chunk.
    #[inline]
    pub(crate) unsafe fn empty(shore: NonNull<Shore>) -> Self {
        // SAFETY: the caller vouches for the chunk, which is longer than
        // its header.
        unsafe {
            let size = shore.as_ref().size;
            let base = shore.cast::<u8>().add(size_of::<Shore>());
            Self {
                pos: base.as_ptr() as usize,
                end: shore.as_ptr() as usize + size,
                base,
                shore,
            }
        }
    }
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
            end: Cell::new(start + len),
            base: Cell::new(base),
            #[cfg(feature = "alloc")]
            shore: Cell::new(None),
            #[cfg(feature = "alloc")]
            spare: Cell::new(None),
        }
    }

    /// Moves the bed to the chunk behind `shore`, emptied. The spare stays
    /// as it is.
    ///
    /// # Safety
    ///
    /// `shore` heads a live chunk that belongs to this bed, and nothing
    /// allocated from the chunk it leaves may be in use, unless that chunk
    /// stays alive.
    #[cfg(feature = "alloc")]
    #[inline]
    pub(crate) unsafe fn enter(&self, shore: NonNull<Shore>) {
        // SAFETY: the caller vouches for the chunk.
        unsafe { self.set_tide(Tide::empty(shore)) }
    }

    /// Moves the bed to where the slow path of a sea left it, in a chunk
    /// it grew into. That took the spare, if there was one: it was used, or
    /// given back.
    ///
    /// # Safety
    ///
    /// As for [`enter`](Self::enter), and `tide.pos` is inside that chunk.
    #[cfg(feature = "alloc")]
    #[inline(always)]
    pub(crate) unsafe fn flow(&self, tide: Tide) {
        // SAFETY: the caller vouches for the chunk.
        unsafe { self.set_tide(tide) }
        self.spare.set(None);
    }

    #[cfg(feature = "alloc")]
    #[inline(always)]
    unsafe fn set_tide(&self, tide: Tide) {
        self.pos.set(tide.pos);
        self.end.set(tide.end);
        self.base.set(tide.base);
        self.shore.set(Some(tide.shore));
    }

    #[cfg(feature = "alloc")]
    #[inline(always)]
    pub(crate) fn shore(&self) -> Option<NonNull<Shore>> {
        self.shore.get()
    }

    #[cfg(feature = "alloc")]
    #[inline(always)]
    pub(crate) fn spare(&self) -> Option<NonNull<Shore>> {
        self.spare.get()
    }

    #[cfg(feature = "alloc")]
    #[inline(always)]
    pub(crate) fn set_spare(&self, spare: Option<NonNull<Shore>>) {
        self.spare.set(spare);
    }

    #[inline(always)]
    pub(crate) fn start(&self) -> usize {
        self.base.get().as_ptr() as usize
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
        debug_assert!(self.start() <= pos && pos <= self.end());
        self.pos.set(pos);
    }

    #[inline(always)]
    pub(crate) fn end(&self) -> usize {
        self.end.get()
    }

    #[inline(always)]
    pub(crate) fn capacity(&self) -> usize {
        self.end() - self.start()
    }

    #[inline(always)]
    pub(crate) fn used(&self) -> usize {
        self.pos.get() - self.start()
    }

    #[inline(always)]
    pub(crate) fn remaining(&self) -> usize {
        self.end() - self.pos.get()
    }

    /// A pointer to `addr`, with the buffer's provenance.
    #[inline(always)]
    pub(crate) fn at(&self, addr: usize) -> *mut u8 {
        self.base.get().as_ptr().with_addr(addr)
    }

    /// Takes `size` bytes aligned to `align` off the top, or says no.
    ///
    /// `size` must be at most `isize::MAX` and `align` a power of two,
    /// which every `Layout` and every slice in memory already are.
    ///
    /// The next position comes out of this one in two instructions, an
    /// add and a mask, so one allocation in a loop waits for the one
    /// before it only that long. The checks are off that path: the carry
    /// of the add, and one comparison with the end.
    #[inline(always)]
    pub(crate) fn bump(&self, size: usize, align: usize) -> Option<NonNull<u8>> {
        let pos = self.pos.get();
        if align == 1 {
            // Bytes and strings: nothing to round, and `end - pos` cannot
            // wrap, so one subtraction and one comparison say it all. The
            // checked add below would be two flags merged into one branch.
            if size > self.end() - pos {
                return None;
            }
            self.pos.set(pos + size);
            // SAFETY: as below.
            return Some(unsafe { NonNull::new_unchecked(self.at(pos)) });
        }
        let mask = !(align - 1);
        let (at, new) = if size & (align - 1) == 0 {
            // A type's size is always a multiple of its alignment, and
            // then rounding the end up is the same as rounding the start
            // up and adding: one step instead of two. With constants the
            // other branch is gone at compile time.
            //
            // `size + (align - 1)` does not overflow: a size rounded up to
            // its alignment fits in an isize. Adding it to `pos` with
            // `checked_add` keeps it in one piece, so the compiler cannot
            // fold half of it into the chain from one position to the next.
            let new = pos.checked_add(size + (align - 1))? & mask;
            (new - size, new)
        } else {
            let at = pos.checked_add(align - 1)? & mask;
            (at, at.checked_add(size)?)
        };
        // No wrap-around, so the end of the new allocation is past `pos`
        // and comparing it with the end of the lake is all that is left.
        // The old way, `new - pos > end - pos`, took two subtractions and
        // two copies more on x86.
        if new > self.end() {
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
        debug_assert!(at + size <= self.end(), "bump_unchecked past the end");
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
