use core::alloc::Layout;
use core::marker::PhantomData;
use core::mem::MaybeUninit;
use core::ptr::NonNull;

use crate::bed::{Bed, Full, Shore, Tide};
use crate::brook::Brook;
use crate::droplet::Droplet;
use crate::lake::{LakeView, Snapshot, lake_api};
use crate::raw;

/// A lake that never runs dry: when a chunk is full, the sea takes in a new
/// one, twice as big, and goes on.
///
/// On the way in it is a lake: the same few instructions per allocation,
/// the position and the end kept right in the struct. Growing is the slow
/// path, out of line, and it is taken once per chunk.
///
/// [`reset`](Sea::reset) leaves one chunk, big enough for everything the
/// round took, and gives the rest back. So a sea that is emptied every
/// round, for every request or every frame, grows in the first big round,
/// and from then on it is a lake of just the right size: a round no bigger
/// than that one never calls the allocator.
///
/// ```
/// use lake::Sea;
///
/// let mut sea = Sea::new();
/// for round in 0..3 {
///     // Far more than the first chunk holds: the sea grows to fit.
///     let squares = sea.alloc_slice_fill_with(10_000, |i| (i * i) as u64);
///     assert_eq!(squares[100], 10_000);
///     let mut line = sea.droplet();
///     line.push_str("round ");
///     line.write_u64(round);
///     assert!(line.finish().starts_with(b"round"));
///     sea.reset(); // one chunk for all of it, so round two allocates nothing
/// }
/// ```
///
/// Use a [`Lake`](crate::Lake) when the worst case is known: it costs the
/// same per allocation and never touches the allocator after `new`. Use a
/// sea when it is not, instead of guessing high.
///
/// Destructors are never run, as in a lake.
pub struct Sea {
    bed: Bed,
}

// SAFETY: a sea owns its chunks like a Vec owns its buffer. The allocations
// in it borrow the sea, so none of them can be around while it changes
// threads.
unsafe impl Send for Sea {}

/// Chunks are aligned to a cache line, like lakes.
const ALIGN: usize = 64;
/// The header at the start of every chunk.
const HEADER: usize = size_of::<Shore>();
/// The whole first chunk of [`Sea::new`], header included, and the least a
/// sea grows by.
const FIRST: usize = 4096;
/// The biggest chunk a `Layout` allows: a multiple of `ALIGN`, at most
/// `isize::MAX`.
const MAX_CHUNK: usize = isize::MAX as usize & !(ALIGN - 1);

impl Sea {
    /// A sea with a first chunk of 4 KiB, which grows as needed.
    pub fn new() -> Self {
        Self::with_capacity(FIRST - HEADER)
    }

    /// A sea with room for `capacity` bytes in its first chunk.
    ///
    /// # Panics
    ///
    /// If `capacity` is more than a chunk can be, `isize::MAX` bytes or so.
    pub fn with_capacity(capacity: usize) -> Self {
        let Some(size) = chunk_size(capacity) else {
            panic!("a sea of {capacity} bytes is too big")
        };
        let shore = chunk(size);
        // SAFETY: dangling for an empty bed, which `enter` replaces at once.
        let bed = unsafe { Bed::new(NonNull::dangling(), 0) };
        // SAFETY: a fresh chunk, ours.
        unsafe { bed.enter(shore) };
        Self { bed }
    }

    /// The bytes in all the chunks the sea is made of, used or not. Walks
    /// the chunks, of which there are a few at most.
    #[inline]
    pub fn capacity(&self) -> usize {
        // SAFETY: the sea's own chunks.
        unsafe { room(Some(self.shore())) }
    }

    /// How many bytes are taken, padding included, and so are the unused
    /// ends of full chunks. Walks the chunks.
    #[inline]
    pub fn used(&self) -> usize {
        // SAFETY: the sea's own chunks.
        self.bed.used() + unsafe { room(self.shore().as_ref().prev) }
    }

    /// How many bytes are left in the chunk being filled, before the sea
    /// grows. Enough to check for [`alloc_unchecked`](Self::alloc_unchecked).
    #[inline(always)]
    pub fn remaining(&self) -> usize {
        self.bed.remaining()
    }

    /// Whether nothing is allocated.
    #[inline]
    pub fn is_empty(&self) -> bool {
        // SAFETY: the chunk being filled is alive.
        self.bed.used() == 0 && unsafe { self.shore().as_ref().prev.is_none() }
    }

    /// Empties the sea, and leaves it one chunk, which holds as much as
    /// was allocated: the biggest the sea has, or a new one if that is too
    /// small.
    ///
    /// Once the sea is a single chunk, this is one store and two checks.
    #[inline]
    pub fn reset(&mut self) {
        let shore = self.shore();
        // SAFETY: the chunk being filled is alive.
        if unsafe { shore.as_ref().prev.is_none() } && self.bed.spare().is_none() {
            // SAFETY: the start is a valid position, and `&mut self` means
            // no allocation is alive.
            unsafe { self.bed.set_pos(self.bed.start()) }
        } else {
            // SAFETY: the sea's own chunks, and `&mut self` means no
            // allocation is alive.
            unsafe {
                let tide = drain(shore, self.bed.spare(), self.bed.used());
                self.bed.flow(tide);
            }
        }
    }

    /// The current water level, to [`rewind`](Self::rewind) to later.
    #[inline(always)]
    pub fn snapshot(&self) -> Snapshot {
        Snapshot(self.bed.pos())
    }

    /// Goes back to a [`snapshot`](Self::snapshot): everything allocated
    /// since is gone. Chunks taken in since then go back to the allocator,
    /// but for the biggest, which the sea keeps for the next time it grows.
    ///
    /// # Panics
    ///
    /// If the snapshot was taken of another sea, or of this one in a chunk
    /// it has since let go of.
    #[inline]
    #[track_caller]
    pub fn rewind(&mut self, snapshot: Snapshot) {
        let pos = snapshot.0;
        if self.bed.start() <= pos && pos <= self.bed.end() {
            // SAFETY: inside the chunk being filled, and `&mut self` means
            // no allocation is alive.
            unsafe { self.bed.set_pos(pos) }
        } else {
            // SAFETY: the sea's own chunks, and `&mut self` means no
            // allocation is alive.
            unsafe {
                let (tide, spare) = rewind_far(self.shore(), self.bed.spare(), pos);
                self.bed.flow(tide);
                self.bed.set_spare(spare);
            }
        }
    }

    /// Runs `f` and then takes back everything it allocated, as
    /// [`Lake::scope`](crate::Lake::scope) does.
    ///
    /// ```
    /// let mut sea = lake::Sea::new();
    /// let total = sea.scope(|sea| {
    ///     let squares = sea.alloc_slice_fill_with(10_000, |i| i as u64);
    ///     squares.iter().sum::<u64>()
    /// });
    /// assert_eq!(total, 49_995_000);
    /// assert!(sea.is_empty());
    /// ```
    #[inline]
    pub fn scope<R>(&mut self, f: impl FnOnce(&Self) -> R) -> R {
        let snapshot = self.snapshot();
        let result = f(self);
        self.rewind(snapshot);
        result
    }

    lake_api!(
        "sea",
        "let water = lake::Sea::new();",
        "Only when asked for more than any chunk can be, around `isize::MAX` bytes. \
         When the allocator has no memory left, the program aborts, as a `Vec` does."
    );

    #[inline(always)]
    #[track_caller]
    fn take(&self, size: usize, align: usize) -> NonNull<u8> {
        match self.bed.bump(size, align) {
            Some(p) => p,
            None => {
                // The chunks in, the new place out: the sea's address stays
                // here. See `Tide` for why.
                let (p, tide) = flood(self.shore(), self.bed.spare(), size, align);
                // SAFETY: a new chunk of this sea, and the old one stays.
                unsafe { self.bed.flow(tide) }
                p
            }
        }
    }

    #[inline(always)]
    fn try_take(&self, size: usize, align: usize) -> Option<NonNull<u8>> {
        match self.bed.bump(size, align) {
            Some(p) => Some(p),
            None => {
                let (p, tide) = try_flood(self.shore(), self.bed.spare(), size, align)?;
                // SAFETY: as in `take`.
                unsafe { self.bed.flow(tide) }
                Some(p)
            }
        }
    }

    #[inline(always)]
    #[track_caller]
    fn no_room(&self, size: usize) -> ! {
        too_big(size)
    }

    #[inline(always)]
    fn shore(&self) -> NonNull<Shore> {
        // SAFETY: a sea always has a chunk.
        unsafe { self.bed.shore().unwrap_unchecked() }
    }
}

#[cfg(feature = "allocator-api2")]
crate::allocator::allocator!(allocator_api2, [] Sea);
#[cfg(feature = "allocator-api2-04")]
crate::allocator::allocator!(allocator_api2_04, [] Sea);

impl Default for Sea {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Sea {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: the sea's chunks, which nothing can use any more.
        unsafe { dry(self.shore(), self.bed.spare()) }
    }
}

impl core::fmt::Debug for Sea {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let chunks = core::iter::successors(Some(self.shore()), |c| {
            // SAFETY: every chunk in the list is alive while the sea is.
            unsafe { c.as_ref().prev }
        })
        .count();
        write!(
            f,
            "Sea({} of {} bytes used, {chunks} chunk{})",
            self.used(),
            self.capacity(),
            if chunks == 1 { "" } else { "s" }
        )
    }
}

// Everything below goes on outside the sea: the chunks and the place in
// them come in as values, and the new place goes back the same way. The
// sea never hands out its own address, not even on the slow paths, and so
// the compiler is sure that nothing else changes it. One call that took
// `&mut self` anywhere in a function, even in a branch never taken, and
// the position went back to memory on every allocation in it.

/// The data bytes in `from` and every chunk before it.
///
/// # Safety
///
/// The chunks are alive.
unsafe fn room(from: Option<NonNull<Shore>>) -> usize {
    let mut room = 0;
    let mut next = from;
    while let Some(c) = next {
        // SAFETY: as the caller says.
        unsafe {
            room += c.as_ref().size - HEADER;
            next = c.as_ref().prev;
        }
    }
    room
}

/// The slow half of `reset`: leaves one chunk that holds everything the
/// round took, so that the next round like it runs in that chunk alone.
/// The biggest chunk there is, if it is big enough; a new one if not. The
/// rest go back, and the spare is used or goes back too.
///
/// # Safety
///
/// The chunks of a sea, `newest` being filled with `used` bytes, and none
/// of them used any more.
#[cold]
#[inline(never)]
unsafe fn drain(newest: NonNull<Shore>, spare: Option<NonNull<Shore>>, used: usize) -> Tide {
    let mut need = used;
    let mut biggest = spare;
    let mut next = Some(newest);
    while let Some(c) = next {
        // SAFETY: each chunk is alive until freed here, once.
        unsafe {
            next = c.as_ref().prev;
            if c != newest {
                need += c.as_ref().size - HEADER;
            }
            biggest = Some(match biggest {
                Some(b) if b.as_ref().size >= c.as_ref().size => {
                    free(c);
                    b
                }
                Some(b) => {
                    free(b);
                    c
                }
                None => c,
            });
        }
    }
    // SAFETY: there was at least the chunk being filled.
    let mut keep = unsafe { biggest.unwrap_unchecked() };
    // SAFETY: `keep` is alive.
    if unsafe { keep.as_ref().size } - HEADER < need {
        // Rounded up to a power of two, which allocators like, and which
        // leaves some room for a round a little bigger.
        let fresh = chunk_size(need)
            .and_then(usize::checked_next_power_of_two)
            .filter(|&size| size <= MAX_CHUNK)
            .and_then(try_chunk);
        if let Some(fresh) = fresh {
            // SAFETY: the old chunk is ours and nothing uses it.
            unsafe { free(keep) };
            keep = fresh;
        }
    }
    // SAFETY: the one chunk left, alive.
    unsafe {
        (*keep.as_ptr()).prev = None;
        Tide::empty(keep)
    }
}

/// The slow half of `rewind`: `pos` is in an older chunk. Returns the
/// place in it, and the new spare: the biggest of the newer chunks and the
/// old spare. The others go back.
///
/// # Safety
///
/// As for [`drain`].
#[cold]
#[inline(never)]
#[track_caller]
unsafe fn rewind_far(
    newest: NonNull<Shore>,
    spare: Option<NonNull<Shore>>,
    pos: usize,
) -> (Tide, Option<NonNull<Shore>>) {
    // Find the chunk first, and only then let go of anything.
    let mut found = None;
    // SAFETY: every chunk in the list is alive.
    let mut c = unsafe { newest.as_ref().prev };
    while let Some(chunk) = c {
        let (start, end) = bounds(chunk);
        if start <= pos && pos <= end {
            found = Some(chunk);
            break;
        }
        // SAFETY: as above.
        c = unsafe { chunk.as_ref().prev };
    }
    let Some(found) = found else {
        panic!("rewind to a snapshot of another sea")
    };
    let mut spare = spare;
    let mut c = newest;
    while c != found {
        // SAFETY: each newer chunk is alive and freed once.
        unsafe {
            let prev = c.as_ref().prev.unwrap_unchecked();
            spare = Some(match spare {
                Some(s) if s.as_ref().size >= c.as_ref().size => {
                    free(c);
                    s
                }
                Some(s) => {
                    free(s);
                    c
                }
                None => c,
            });
            c = prev;
        }
    }
    if let Some(s) = spare {
        // SAFETY: a chunk on its own now.
        unsafe { (*s.as_ptr()).prev = None };
    }
    // SAFETY: `found` is alive, and `pos` is inside it.
    let mut tide = unsafe { Tide::empty(found) };
    tide.pos = pos;
    (tide, spare)
}

/// Gives every chunk back.
///
/// # Safety
///
/// The chunks of a sea that is gone.
#[inline(never)]
unsafe fn dry(newest: NonNull<Shore>, spare: Option<NonNull<Shore>>) {
    let mut next = Some(newest);
    while let Some(c) = next {
        // SAFETY: each chunk is alive until freed here, once.
        unsafe {
            next = c.as_ref().prev;
            free(c);
        }
    }
    if let Some(s) = spare {
        // SAFETY: the spare is alive and in no list.
        unsafe { free(s) }
    }
}

/// The size of a chunk with room for `data` bytes: the header added, and a
/// multiple of 64. `None` past what a chunk can be.
fn chunk_size(data: usize) -> Option<usize> {
    let size = data.checked_add(HEADER + ALIGN - 1)? & !(ALIGN - 1);
    (size <= MAX_CHUNK).then_some(size)
}

/// A new chunk of `size` bytes, a multiple of 64 and at most `MAX_CHUNK`,
/// or `None` if the allocator has no memory for it.
fn try_chunk(size: usize) -> Option<NonNull<Shore>> {
    debug_assert!(size % ALIGN == 0 && size <= MAX_CHUNK);
    // SAFETY: a valid layout, as the caller makes sure, of more than zero
    // bytes.
    unsafe {
        let layout = Layout::from_size_align_unchecked(size, ALIGN);
        let shore = NonNull::new(alloc::alloc::alloc(layout))?.cast::<Shore>();
        shore.write(Shore { prev: None, size });
        Some(shore)
    }
}

/// A new chunk of `size` bytes; out of memory aborts.
fn chunk(size: usize) -> NonNull<Shore> {
    match try_chunk(size) {
        Some(c) => c,
        // SAFETY: as in `try_chunk`.
        None => alloc::alloc::handle_alloc_error(unsafe {
            Layout::from_size_align_unchecked(size, ALIGN)
        }),
    }
}

/// Gives a chunk back to the allocator.
///
/// # Safety
///
/// `shore` heads a live chunk, which nothing uses any more.
unsafe fn free(shore: NonNull<Shore>) {
    // SAFETY: allocated in `try_chunk` with this very layout.
    unsafe {
        let size = shore.as_ref().size;
        alloc::alloc::dealloc(
            shore.as_ptr().cast(),
            Layout::from_size_align_unchecked(size, ALIGN),
        );
    }
}

/// The first and the last position in a chunk.
fn bounds(shore: NonNull<Shore>) -> (usize, usize) {
    // SAFETY: the caller's chunk is alive.
    let size = unsafe { shore.as_ref().size };
    let start = shore.as_ptr() as usize;
    (start + HEADER, start + size)
}

/// The chunk to fill after `current`, with room for `need` bytes at its
/// start: the spare, if it is big enough, or a new one, twice the size of
/// `current` at least. A spare too small goes back to the allocator.
///
/// `None` if no chunk can hold `need`, and then the spare is left alone.
///
/// # Safety
///
/// `current` and `spare` are live chunks of the same sea. When this says
/// `Some`, the spare is used or freed, and the sea has to forget it.
unsafe fn rise(
    current: NonNull<Shore>,
    spare: Option<NonNull<Shore>>,
    need: usize,
) -> Option<NonNull<Shore>> {
    let want = chunk_size(need)?;
    // SAFETY: the chunks are alive, as the caller says.
    unsafe {
        let next = match spare {
            Some(spare) if spare.as_ref().size >= want => spare,
            spare => {
                if let Some(s) = spare {
                    free(s);
                }
                let doubled = current.as_ref().size.saturating_mul(2).max(FIRST);
                let big = want.max(doubled).min(MAX_CHUNK);
                // Twice as big if the allocator has it, just big enough if
                // not.
                match (big > want).then(|| try_chunk(big)).flatten() {
                    Some(c) => c,
                    None => chunk(want),
                }
            }
        };
        (*next.as_ptr()).prev = Some(current);
        Some(next)
    }
}

/// Moves the bed of a sea on to a chunk with room for `need` bytes at its
/// start. The old chunk stays, with everything in it. For droplets, which
/// have the bed at hand anyway.
///
/// Returns `false` for a lake, which never grows, and for a `need` no chunk
/// can hold.
#[cold]
#[inline(never)]
pub(crate) fn grow(bed: &Bed, need: usize) -> bool {
    let Some(current) = bed.shore() else {
        return false;
    };
    // SAFETY: the bed's own chunks; on `Some` the spare is gone, and
    // `flow` forgets it.
    unsafe {
        let Some(next) = rise(current, bed.spare(), need) else {
            return false;
        };
        bed.flow(Tide::empty(next));
    }
    true
}

/// `take` once the chunk being filled is full: grows, and takes from the
/// new chunk. Gets the chunks and hands back where the sea stands now,
/// for `take` to store.
#[cold]
#[inline(never)]
#[track_caller]
fn flood(
    current: NonNull<Shore>,
    spare: Option<NonNull<Shore>>,
    size: usize,
    align: usize,
) -> (NonNull<u8>, Tide) {
    match try_flood(current, spare, size, align) {
        Some(r) => r,
        None => too_big(size),
    }
}

#[cold]
#[inline(never)]
fn try_flood(
    current: NonNull<Shore>,
    spare: Option<NonNull<Shore>>,
    size: usize,
    align: usize,
) -> Option<(NonNull<u8>, Tide)> {
    // A new chunk starts on a cache line, so only an alignment above that
    // can need padding at the start, and never more than the difference.
    let need = size.checked_add(align.saturating_sub(ALIGN))?;
    // SAFETY: the chunks of the sea that called.
    let mut tide = unsafe { Tide::empty(rise(current, spare, need)?) };
    // The start is a multiple of 64, and so is the padding when `align` is
    // more, and less than `align`: at most `align - 64`, which `need` made
    // room for. Below 64 there is none. No overflow, no second check.
    let pad = tide.pos.wrapping_neg() & (align - 1);
    // SAFETY: `pad + size` is at most `need`, which fits in the chunk.
    let p = unsafe { tide.base.add(pad) };
    tide.pos += pad + size;
    debug_assert!(tide.pos <= tide.end, "a fresh chunk too small");
    Some((p, tide))
}

#[cold]
#[inline(never)]
#[track_caller]
fn too_big(size: usize) -> ! {
    panic!("no sea holds {size} bytes")
}
