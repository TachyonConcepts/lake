use core::fmt;
use core::marker::PhantomData;
use core::mem::{ManuallyDrop, MaybeUninit};
use core::ops::{Deref, DerefMut};
use core::ptr::NonNull;

use crate::bed::{Bed, Full, full};

/// Values growing at the top of a lake: a `Vec` that never reallocates.
/// Made with [`Lake::brook`](crate::Lake::brook), or the same method of a
/// view or a [`Sea`](crate::Sea).
///
/// It takes room from the lake ahead of time, like a `Vec`, twice as much
/// every time it runs out. A push is what it is in a `Vec`: a comparison,
/// a store, an add. But while the brook is the last thing in the lake, it
/// grows in place and never copies itself. Other things can be allocated
/// meanwhile: they go above the brook's room, and the brook moves up only
/// once that room is full. In a sea, a brook that reaches the end of a
/// chunk moves on to the next one.
///
/// [`finish`](Brook::finish) leaves the values in the lake, gives the room
/// it did not use back if the brook is still on top, and hands out the
/// slice. A brook dropped without finishing gives all of it back, when it
/// is still on top. Destructors are never run, as everywhere in a lake.
///
/// ```
/// let lake = lake::Lake::new(4096);
/// let mut squares = lake.brook();
/// for i in 0..10u32 {
///     squares.push(i * i);
/// }
/// assert_eq!(squares[3], 9);
/// let squares: &mut [u32] = squares.finish();
/// assert_eq!(squares.len(), 10);
/// ```
pub struct Brook<'a, T> {
    bed: &'a Bed,
    /// The first value, with the provenance of the whole lake. Dangling
    /// for zero-sized values, and for a brook that had no room at all yet.
    start: NonNull<T>,
    len: usize,
    /// How many values the room taken from the lake holds. When the brook
    /// is on top, the lake's position is right at its end.
    cap: usize,
    values: PhantomData<&'a mut [T]>,
}

/// The least room a brook takes, in bytes: a cache line.
const FIRST: usize = 64;

impl<'a, T> Brook<'a, T> {
    #[inline(always)]
    pub(crate) fn new(bed: &'a Bed) -> Self {
        let start = if size_of::<T>() == 0 {
            NonNull::dangling()
        } else {
            // Only the padding up to the alignment, so that the brook is on
            // top from the start. With no room even for that, the first
            // push finds out.
            match bed.bump(0, align_of::<T>()) {
                Some(p) => p.cast(),
                None => NonNull::dangling(),
            }
        };
        Self {
            bed,
            start,
            len: 0,
            cap: if size_of::<T>() == 0 { usize::MAX } else { 0 },
            values: PhantomData,
        }
    }

    /// Address one past the room, where the lake's position is when the
    /// brook is on top.
    #[inline(always)]
    fn room_end(&self) -> usize {
        self.start.as_ptr() as usize + self.cap * size_of::<T>()
    }

    /// Whether nothing was allocated after the brook's room.
    #[inline(always)]
    fn on_top(&self) -> bool {
        size_of::<T>() != 0 && self.bed.pos() == self.room_end()
    }

    /// How many values there are.
    #[inline(always)]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether there are none.
    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// How many values fit in the room the brook has taken, the ones in it
    /// included. It takes more when they do not.
    #[inline(always)]
    pub fn capacity(&self) -> usize {
        self.cap
    }

    /// Appends `value`.
    ///
    /// # Panics
    ///
    /// When the lake is full. A sea only panics for more than any chunk
    /// can hold.
    #[inline(always)]
    #[track_caller]
    pub fn push(&mut self, value: T) {
        if self.len == self.cap {
            self.make_room(1);
        }
        // SAFETY: room for one more.
        unsafe { self.push_unchecked(value) }
    }

    /// [`push`](Self::push) that returns [`Full`] instead of panicking,
    /// and drops `value` then.
    #[inline(always)]
    pub fn try_push(&mut self, value: T) -> Result<(), Full> {
        self.try_reserve(1)?;
        // SAFETY: room for one more.
        unsafe { self.push_unchecked(value) }
        Ok(())
    }

    /// Appends `value` without checking for room.
    ///
    /// # Safety
    ///
    /// There must be room for it: `len() < capacity()`, which
    /// [`reserve`](Self::reserve) makes sure of.
    #[inline(always)]
    pub unsafe fn push_unchecked(&mut self, value: T) {
        debug_assert!(self.len < self.cap, "push_unchecked past the end");
        // SAFETY: the room is the caller's promise.
        unsafe { self.start.as_ptr().add(self.len).write(value) };
        self.len += 1;
    }

    /// Makes sure `additional` more values fit, taking more room if they
    /// do not: in place when the brook is on top, higher up when not.
    ///
    /// # Panics
    ///
    /// When the lake is full.
    #[inline(always)]
    #[track_caller]
    pub fn reserve(&mut self, additional: usize) {
        if self.try_reserve(additional).is_err() {
            full(
                additional.saturating_mul(size_of::<T>()),
                self.bed.remaining(),
            );
        }
    }

    /// [`reserve`](Self::reserve) that returns [`Full`] instead of
    /// panicking, and leaves the brook as it is then.
    #[inline(always)]
    pub fn try_reserve(&mut self, additional: usize) -> Result<(), Full> {
        if additional <= self.cap - self.len {
            return Ok(());
        }
        self.widen(additional).ok_or(Full)
    }

    #[inline(always)]
    #[track_caller]
    fn make_room(&mut self, additional: usize) {
        if self.widen(additional).is_none() {
            full(
                additional.saturating_mul(size_of::<T>()),
                self.bed.remaining(),
            );
        }
    }

    /// Takes the slow way to room for `additional` more values: twice the
    /// room there is, or as many as asked for if that is more.
    #[inline(always)]
    fn widen(&mut self, additional: usize) -> Option<()> {
        let size = size_of::<T>();
        if size == 0 {
            // `usize::MAX` of them already.
            return None;
        }
        let need = self.len.checked_add(additional)?;
        let want = need.max(self.cap * 2).max(FIRST / size);
        // On top with room for all of it, which is how a brook grows nearly
        // every time: the room just gets longer, right here, without a call.
        let at = self.start.as_ptr() as usize;
        if self.bed.pos() == at + self.cap * size {
            if let Some(bytes) = want.checked_mul(size) {
                if bytes <= self.bed.end() - at {
                    // SAFETY: on top, so everything above is free, and the
                    // new end is inside the lake.
                    unsafe { self.bed.set_pos(at + bytes) }
                    self.cap = want;
                    return Some(());
                }
            }
        }
        let (to, cap) = widen(
            self.bed,
            self.start.cast(),
            self.len * size,
            self.cap * size,
            size,
            need.checked_mul(size)?,
            want.checked_mul(size).unwrap_or(need * size),
            align_of::<T>(),
        )?;
        self.start = to.cast();
        self.cap = cap / size;
        Some(())
    }

    /// Appends a copy of every value in `values`.
    ///
    /// # Panics
    ///
    /// When the lake is full.
    #[inline]
    #[track_caller]
    pub fn extend_from_slice(&mut self, values: &[T])
    where
        T: Copy,
    {
        self.reserve(values.len());
        // SAFETY: room for all of them, reserved just now, and a slice
        // never overlaps the brook's free room.
        unsafe {
            core::ptr::copy_nonoverlapping(
                values.as_ptr(),
                self.start.as_ptr().add(self.len),
                values.len(),
            );
        }
        self.len += values.len();
    }

    /// Takes the last value out.
    #[inline]
    pub fn pop(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        self.len -= 1;
        // SAFETY: the value was written, and is not ours any more.
        Some(unsafe { self.start.as_ptr().add(self.len).read() })
    }

    /// Keeps the first `len` values and forgets the rest. Does nothing if
    /// there are fewer. The room stays the brook's.
    #[inline]
    pub fn truncate(&mut self, len: usize) {
        self.len = self.len.min(len);
    }

    /// Forgets every value. The room stays the brook's.
    #[inline]
    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// Gives the room no value is in back to the lake, if the brook is on
    /// top. [`finish`](Self::finish) does it too.
    #[inline]
    pub fn shrink_to_fit(&mut self) {
        if self.on_top() {
            self.cap = self.len;
            // SAFETY: on top, and the values stay below.
            unsafe { self.bed.set_pos(self.room_end()) }
        }
    }

    /// The values.
    #[inline(always)]
    pub fn as_slice(&self) -> &[T] {
        // SAFETY: `len` values at `start` were written and belong to us.
        unsafe { core::slice::from_raw_parts(self.start.as_ptr(), self.len) }
    }

    /// The values, to change in place.
    #[inline(always)]
    pub fn as_mut_slice(&mut self) -> &mut [T] {
        // SAFETY: as in `as_slice`, and `&mut self` makes it unique.
        unsafe { core::slice::from_raw_parts_mut(self.start.as_ptr(), self.len) }
    }

    /// The room after the values, for writing into before
    /// [`set_len`](Self::set_len). [`reserve`](Self::reserve) makes it
    /// longer.
    #[inline(always)]
    pub fn spare_capacity_mut(&mut self) -> &mut [MaybeUninit<T>] {
        // SAFETY: the room is the brook's, and nothing else points there.
        unsafe {
            core::slice::from_raw_parts_mut(
                self.start.as_ptr().add(self.len).cast(),
                self.cap - self.len,
            )
        }
    }

    /// Sets the number of values.
    ///
    /// # Safety
    ///
    /// `len` must be at most [`capacity`](Self::capacity), and every value
    /// up to it written.
    #[inline(always)]
    pub unsafe fn set_len(&mut self, len: usize) {
        debug_assert!(len <= self.cap, "set_len past the capacity");
        self.len = len;
    }

    /// Leaves the values in the lake and hands them out, for as long as
    /// the lake is borrowed. The room no value is in goes back, if the
    /// brook is on top.
    #[inline(always)]
    pub fn finish(self) -> &'a mut [T] {
        let mut this = ManuallyDrop::new(self);
        this.shrink_to_fit();
        // SAFETY: the values were written, are below the lake's position,
        // and nothing else points to them.
        unsafe { core::slice::from_raw_parts_mut(this.start.as_ptr(), this.len) }
    }
}

/// The slow way to more room for a brook at `start`, `len` bytes in use of
/// the `cap` bytes it has, values `size` bytes long: `want` bytes in all,
/// at least `need`. Returns where the values are now, and the room they
/// have.
///
/// In place when the brook is on top and `want` fits; otherwise the
/// values move to the next place aligned to `align` at the top. When
/// `want` does not fit, a sea moves on to a new chunk that holds it, and a
/// lake, which has nowhere else, gives the brook all the room it has left.
/// Taking just `need` would bring the brook back here on the next push.
///
/// Not generic, so there is one of it, and a free function, so that the
/// brook itself never has its address taken and stays in registers.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn widen(
    bed: &Bed,
    start: NonNull<u8>,
    len: usize,
    cap: usize,
    size: usize,
    need: usize,
    want: usize,
    align: usize,
) -> Option<(NonNull<u8>, usize)> {
    #[cfg(feature = "alloc")]
    let sea = bed.shore().is_some();
    #[cfg(not(feature = "alloc"))]
    let sea = false;
    // How much to take of `room` bytes, if any.
    let take = |room: usize| {
        if want <= room {
            Some(want)
        } else if !sea && need <= room {
            Some(room - room % size)
        } else {
            None
        }
    };
    let pos = bed.pos();
    let at = start.as_ptr() as usize;
    if pos == at + cap {
        // On top: the room just gets longer. No copy.
        if let Some(take) = take(bed.end() - at) {
            // SAFETY: inside the lake, and above it is free.
            unsafe { bed.set_pos(at + take) }
            return Some((start, take));
        }
    }
    let room = bed.end() - pos;
    let pad = pos.wrapping_neg() & (align - 1);
    let take = match take(room.saturating_sub(pad)).filter(|_| pad <= room) {
        Some(take) => take,
        None => {
            // No room up there either. A lake gives up; a sea takes in a
            // chunk with room for all of it. A chunk starts on a cache
            // line, so only an alignment above that needs padding.
            #[cfg(feature = "alloc")]
            let grown = crate::sea::grow(bed, want.checked_add(align.saturating_sub(64))?);
            #[cfg(not(feature = "alloc"))]
            let grown = false;
            if !grown {
                return None;
            }
            want
        }
    };
    let pos = bed.pos();
    let at = pos + (pos.wrapping_neg() & (align - 1));
    let to = bed.at(at);
    // SAFETY: the old values are ours, the new place is free and has room
    // for `take` bytes, and the two do not overlap: everything at and
    // above the position is free, in the same chunk or in a new one.
    unsafe {
        core::ptr::copy_nonoverlapping(start.as_ptr(), to, len);
        bed.set_pos(at + take);
        Some((NonNull::new_unchecked(to), take))
    }
}

impl<T> Drop for Brook<'_, T> {
    /// Gives the memory back, if nothing was allocated after it. The
    /// values are not dropped.
    #[inline]
    fn drop(&mut self) {
        if self.on_top() {
            // SAFETY: on top, and the room goes with the brook.
            unsafe { self.bed.set_pos(self.start.as_ptr() as usize) }
        }
    }
}

impl<T> Deref for Brook<'_, T> {
    type Target = [T];

    #[inline(always)]
    fn deref(&self) -> &[T] {
        self.as_slice()
    }
}

impl<T> DerefMut for Brook<'_, T> {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut [T] {
        self.as_mut_slice()
    }
}

impl<T> AsRef<[T]> for Brook<'_, T> {
    fn as_ref(&self) -> &[T] {
        self.as_slice()
    }
}

impl<T> AsMut<[T]> for Brook<'_, T> {
    fn as_mut(&mut self) -> &mut [T] {
        self.as_mut_slice()
    }
}

impl<T> Extend<T> for Brook<'_, T> {
    #[inline]
    #[track_caller]
    fn extend<I: IntoIterator<Item = T>>(&mut self, iter: I) {
        let iter = iter.into_iter();
        self.reserve(iter.size_hint().0);
        for value in iter {
            self.push(value);
        }
    }
}

impl<'v, T: Copy + 'v> Extend<&'v T> for Brook<'_, T> {
    #[inline]
    #[track_caller]
    fn extend<I: IntoIterator<Item = &'v T>>(&mut self, iter: I) {
        self.extend(iter.into_iter().copied());
    }
}

impl<T: fmt::Debug> fmt::Debug for Brook<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Brook").field(&self.as_slice()).finish()
    }
}
