use core::alloc::Layout;
use core::marker::PhantomData;
use core::mem::{MaybeUninit, size_of};
use core::ptr::NonNull;

use crate::bed::{Bed, Full, full};
use crate::brook::Brook;
use crate::droplet::Droplet;
use crate::raw;

/// A preallocated piece of memory that hands out allocations by moving a
/// pointer. Nothing is ever freed one by one: the whole lake is emptied at
/// once with [`reset`](Lake::reset), or rolled back to a
/// [`snapshot`](Lake::snapshot).
///
/// It grows no further. What you get is a still, peaceful lake, not a
/// swampy heap. When it runs dry, an allocation panics (or the `try_`
/// version returns [`Full`]); size it for the worst case.
///
/// ```
/// use lake::Lake;
///
/// let mut lake = Lake::new(64 * 1024);
/// let id = lake.alloc(42u64);
/// let name = lake.alloc_str("Grace Hopper");
/// let scores = lake.alloc_slice_copy(&[98, 87, 100]);
/// *id += 1;
/// assert_eq!((*id, &*name, &*scores), (43, "Grace Hopper", &[98, 87, 100][..]));
///
/// lake.reset(); // everything above is gone, the compiler makes sure of it
/// assert_eq!(lake.used(), 0);
/// ```
///
/// Allocations borrow the lake, and emptying it takes `&mut self`, so a
/// reference into a lake can never outlive what it points to. That check
/// costs nothing at run time. Destructors are never run: the lake is a
/// place for plain data, like an arena should be.
#[cfg(feature = "alloc")]
pub struct Lake {
    bed: Bed,
    /// What the buffer was allocated with. Size 0 means nothing was.
    layout: Layout,
}

/// A lake over memory that belongs to somebody else: a buffer on the stack,
/// or a piece of a bigger lake split off with [`Lake::split`].
///
/// Everything a [`Lake`] can do, a view can do too.
///
/// ```
/// use core::mem::MaybeUninit;
/// use lake::LakeView;
///
/// let mut buf = [MaybeUninit::uninit(); 256];
/// let view = LakeView::new(&mut buf);
/// let point = view.alloc((1.5f64, -2.0f64));
/// assert_eq!(*point, (1.5, -2.0));
/// ```
pub struct LakeView<'a> {
    pub(crate) bed: Bed,
    pub(crate) water: PhantomData<&'a mut [MaybeUninit<u8>]>,
}

/// The water level of a lake at some moment, to [`rewind`](Lake::rewind)
/// to later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot(pub(crate) usize);

// SAFETY: a lake owns its buffer like a Vec does. The allocations in it
// borrow the lake, so none of them can be around while it changes threads.
#[cfg(feature = "alloc")]
unsafe impl Send for Lake {}
// SAFETY: a view is a `&mut [MaybeUninit<u8>]` with a cursor.
unsafe impl Send for LakeView<'_> {}

/// Lakes come aligned to a cache line.
#[cfg(feature = "alloc")]
const ALIGN: usize = 64;

#[cfg(feature = "alloc")]
impl Lake {
    /// A lake of `capacity` bytes. The memory is taken from the system
    /// right away, and not touched: no zeroing, no page faults until used.
    pub fn new(capacity: usize) -> Self {
        let Ok(layout) = Layout::from_size_align(capacity, ALIGN) else {
            panic!("a lake of {capacity} bytes is too big")
        };
        if capacity == 0 {
            // A dry lake, aligned like a real one so that zero-sized things
            // still fit.
            let base = NonNull::new(core::ptr::without_provenance_mut(ALIGN)).unwrap();
            // SAFETY: zero bytes are always valid.
            return Self {
                bed: unsafe { Bed::new(base, 0) },
                layout,
            };
        }
        // SAFETY: the layout has a size above zero.
        let ptr = unsafe { alloc::alloc::alloc(layout) };
        let Some(base) = NonNull::new(ptr) else {
            alloc::alloc::handle_alloc_error(layout)
        };
        // SAFETY: `capacity` bytes, ours until `drop`.
        Self {
            bed: unsafe { Bed::new(base, capacity) },
            layout,
        }
    }
}

#[cfg(feature = "alloc")]
impl Drop for Lake {
    fn drop(&mut self) {
        if self.layout.size() > 0 {
            // SAFETY: allocated in `new` with this very layout.
            unsafe { alloc::alloc::dealloc(self.bed.at(self.bed.start()), self.layout) }
        }
    }
}

impl<'a> LakeView<'a> {
    /// A lake over `buf`. Uninitialized memory is fine, the view never
    /// reads anything it did not write.
    #[inline]
    pub fn new(buf: &'a mut [MaybeUninit<u8>]) -> Self {
        let len = buf.len();
        let base = NonNull::from(buf).cast::<u8>();
        // SAFETY: borrowed mutably for 'a, which the view lives no longer
        // than.
        Self {
            bed: unsafe { Bed::new(base, len) },
            water: PhantomData,
        }
    }
}

/// What is the same for a lake and a view of one: how full it is, and
/// emptying it. A sea has its own.
macro_rules! level_api {
    () => {
        /// The size of the lake in bytes.
        #[inline(always)]
        pub fn capacity(&self) -> usize {
            self.bed.capacity()
        }

        /// How many bytes are taken, padding for alignment included.
        #[inline(always)]
        pub fn used(&self) -> usize {
            self.bed.used()
        }

        /// How many bytes are left.
        #[inline(always)]
        pub fn remaining(&self) -> usize {
            self.bed.remaining()
        }

        /// Whether nothing is allocated.
        #[inline(always)]
        pub fn is_empty(&self) -> bool {
            self.bed.used() == 0
        }

        /// Empties the lake. Fresh waters.
        ///
        /// Takes `&mut self`, so the compiler makes sure that nothing
        /// allocated before is still in use. It is one store.
        #[inline(always)]
        pub fn reset(&mut self) {
            // SAFETY: the start is always a valid position, and `&mut self`
            // means no allocation is alive.
            unsafe { self.bed.set_pos(self.bed.start()) }
        }

        /// The current water level, to [`rewind`](Self::rewind) to later.
        #[inline(always)]
        pub fn snapshot(&self) -> Snapshot {
            Snapshot(self.bed.pos())
        }

        /// Goes back to a [`snapshot`](Self::snapshot): everything
        /// allocated since is gone.
        ///
        /// # Panics
        ///
        /// If the snapshot was taken of another lake.
        #[inline]
        #[track_caller]
        pub fn rewind(&mut self, snapshot: Snapshot) {
            let pos = snapshot.0;
            assert!(
                self.bed.start() <= pos && pos <= self.bed.end(),
                "rewind to a snapshot of another lake"
            );
            // SAFETY: inside the buffer, and `&mut self` means no
            // allocation is alive.
            unsafe { self.bed.set_pos(pos) }
        }

        /// Runs `f` and then takes back everything it allocated.
        ///
        /// Scratch memory for one step of a loop, or a speculative parse
        /// that might be thrown away: nothing allocated inside can leave
        /// the closure, the borrow checker sees to that.
        ///
        /// ```
        /// let mut lake = lake::Lake::new(1024);
        /// let total = lake.scope(|lake| {
        ///     let squares = lake.alloc_slice_fill_with(10, |i| i * i);
        ///     squares.iter().sum::<usize>()
        /// });
        /// assert_eq!(total, 285);
        /// assert!(lake.is_empty());
        /// ```
        #[inline]
        pub fn scope<R>(&mut self, f: impl FnOnce(&Self) -> R) -> R {
            let pos = self.bed.pos();
            let result = f(self);
            // SAFETY: `pos` was a valid position, and whatever `f` got from
            // the lake could not outlive the call.
            unsafe { self.bed.set_pos(pos) }
            result
        }

        /// `size` bytes aligned to `align`, or the panic that says the
        /// lake is full.
        #[inline(always)]
        #[track_caller]
        fn take(&self, size: usize, align: usize) -> NonNull<u8> {
            match self.bed.bump(size, align) {
                Some(p) => p,
                None => full(size, self.remaining()),
            }
        }

        #[inline(always)]
        fn try_take(&self, size: usize, align: usize) -> Option<NonNull<u8>> {
            self.bed.bump(size, align)
        }

        #[inline(always)]
        #[track_caller]
        fn no_room(&self, size: usize) -> ! {
            full(size, self.remaining())
        }
    };
}

/// The allocations, the same for a lake, a view and a sea. Each of them
/// brings `take`, `try_take` and `no_room`, which say what happens when
/// there is no room: a lake panics, a sea grows. A macro rather than a trait so that
/// nobody has to import anything, and so that each method is documented
/// where it is used.
macro_rules! lake_api {
    ($water:literal, $setup:literal, $when_full:literal) => {
        #[doc = concat!("Moves `value` into the ", $water, ".")]
        ///
        /// # Panics
        ///
        #[doc = $when_full]
        #[inline(always)]
        #[track_caller]
        #[allow(clippy::mut_from_ref)]
        pub fn alloc<T>(&self, value: T) -> &mut T {
            let p = self.place::<T>();
            // SAFETY: room for a T, aligned, and ours alone.
            unsafe {
                p.write(value);
                &mut *p
            }
        }

        /// [`alloc`](Self::alloc) that returns [`Full`] instead of
        /// panicking.
        #[inline(always)]
        #[allow(clippy::mut_from_ref)]
        pub fn try_alloc<T>(&self, value: T) -> Result<&mut T, Full> {
            let p = self.try_place::<T>().ok_or(Full)?;
            // SAFETY: as in `alloc`.
            unsafe {
                p.write(value);
                Ok(&mut *p)
            }
        }

        #[doc = concat!("Makes the value with `f` right in the ", $water, ", which saves the")]
        /// copy from the stack for big values.
        #[inline(always)]
        #[track_caller]
        #[allow(clippy::mut_from_ref)]
        pub fn alloc_with<T>(&self, f: impl FnOnce() -> T) -> &mut T {
            let p = self.place::<T>();
            // SAFETY: as in `alloc`.
            unsafe {
                p.write(f());
                &mut *p
            }
        }

        /// Room for a `T`, not initialized.
        #[inline(always)]
        #[track_caller]
        #[allow(clippy::mut_from_ref)]
        pub fn alloc_uninit<T>(&self) -> &mut MaybeUninit<T> {
            // SAFETY: room for a T, aligned, and ours alone; MaybeUninit
            // needs nothing more.
            unsafe { &mut *self.place::<T>().cast() }
        }

        /// [`alloc`](Self::alloc) without checking that there is room.
        /// Not one comparison more than the store itself.
        ///
        /// # Safety
        ///
        /// There must be room for a `T` after aligning: check
        /// [`remaining`](Self::remaining) once for a whole batch, then
        /// pour.
        #[inline(always)]
        #[allow(clippy::mut_from_ref)]
        pub unsafe fn alloc_unchecked<T>(&self, value: T) -> &mut T {
            // SAFETY: the room is the caller's promise.
            unsafe {
                let p = self
                    .bed
                    .bump_unchecked(size_of::<T>(), align_of::<T>())
                    .cast::<T>()
                    .as_ptr();
                p.write(value);
                &mut *p
            }
        }

        #[doc = concat!("A copy of `src` in the ", $water, ". Short slices are copied inline,")]
        /// without a call to `memcpy`.
        #[inline(always)]
        #[track_caller]
        #[allow(clippy::mut_from_ref)]
        pub fn alloc_slice_copy<T: Copy>(&self, src: &[T]) -> &mut [T] {
            let size = size_of_val(src);
            let p = if size_of::<T>() == 0 {
                NonNull::<T>::dangling().cast()
            } else {
                self.take(size, align_of::<T>())
            };
            // SAFETY: room for `size` bytes, aligned for T, ours alone; T is
            // Copy, so the bytes are a valid copy.
            unsafe {
                raw::copy(src.as_ptr().cast(), p.as_ptr(), size);
                core::slice::from_raw_parts_mut(p.as_ptr().cast(), src.len())
            }
        }

        /// [`alloc_slice_copy`](Self::alloc_slice_copy) that returns
        /// [`Full`] instead of panicking.
        #[inline(always)]
        #[allow(clippy::mut_from_ref)]
        pub fn try_alloc_slice_copy<T: Copy>(&self, src: &[T]) -> Result<&mut [T], Full> {
            let size = size_of_val(src);
            let p = if size_of::<T>() == 0 {
                NonNull::<T>::dangling().cast()
            } else {
                self.try_take(size, align_of::<T>()).ok_or(Full)?
            };
            // SAFETY: as in `alloc_slice_copy`.
            unsafe {
                raw::copy(src.as_ptr().cast(), p.as_ptr(), size);
                Ok(core::slice::from_raw_parts_mut(
                    p.as_ptr().cast(),
                    src.len(),
                ))
            }
        }

        #[doc = concat!("A copy of `src` in the ", $water, ", made with `clone`.")]
        #[inline]
        #[track_caller]
        #[allow(clippy::mut_from_ref)]
        pub fn alloc_slice_clone<T: Clone>(&self, src: &[T]) -> &mut [T] {
            self.alloc_slice_fill_with(src.len(), |i| src[i].clone())
        }

        /// A slice of `len` values made by `f(index)`.
        ///
        /// If `f` panics halfway, the values made so far are leaked, as
        #[doc = concat!("everything in a ", $water, " is.")]
        #[inline]
        #[track_caller]
        #[allow(clippy::mut_from_ref)]
        pub fn alloc_slice_fill_with<T>(
            &self,
            len: usize,
            mut f: impl FnMut(usize) -> T,
        ) -> &mut [T] {
            let slice = self.alloc_slice_uninit::<T>(len);
            for (i, slot) in slice.iter_mut().enumerate() {
                slot.write(f(i));
            }
            // SAFETY: every element was written just now.
            unsafe { &mut *(slice as *mut [MaybeUninit<T>] as *mut [T]) }
        }

        /// Room for `len` values of `T`, not initialized.
        #[inline(always)]
        #[track_caller]
        #[allow(clippy::mut_from_ref)]
        pub fn alloc_slice_uninit<T>(&self, len: usize) -> &mut [MaybeUninit<T>] {
            let p = match Layout::array::<T>(len) {
                Ok(layout) if layout.size() == 0 => NonNull::<T>::dangling().cast(),
                Ok(layout) => self.take(layout.size(), layout.align()),
                Err(_) => self.no_room(usize::MAX),
            };
            // SAFETY: room for `len` T's, aligned, ours alone; MaybeUninit
            // needs nothing more.
            unsafe { core::slice::from_raw_parts_mut(p.as_ptr().cast(), len) }
        }

        #[doc = concat!("A copy of `src` in the ", $water, ".")]
        #[inline(always)]
        #[track_caller]
        #[allow(clippy::mut_from_ref)]
        pub fn alloc_str(&self, src: &str) -> &mut str {
            let bytes = self.alloc_slice_copy(src.as_bytes());
            // SAFETY: a copy of a str.
            unsafe { core::str::from_utf8_unchecked_mut(bytes) }
        }

        /// [`alloc_str`](Self::alloc_str) that returns [`Full`] instead of
        /// panicking.
        #[inline(always)]
        #[allow(clippy::mut_from_ref)]
        pub fn try_alloc_str(&self, src: &str) -> Result<&mut str, Full> {
            let bytes = self.try_alloc_slice_copy(src.as_bytes())?;
            // SAFETY: a copy of a str.
            Ok(unsafe { core::str::from_utf8_unchecked_mut(bytes) })
        }

        /// Raw memory for `layout`, not initialized.
        #[inline(always)]
        #[track_caller]
        pub fn alloc_layout(&self, layout: Layout) -> NonNull<u8> {
            self.take(layout.size(), layout.align())
        }

        /// [`alloc_layout`](Self::alloc_layout) that returns [`Full`]
        /// instead of panicking.
        #[inline(always)]
        pub fn try_alloc_layout(&self, layout: Layout) -> Result<NonNull<u8>, Full> {
            self.try_take(layout.size(), layout.align()).ok_or(Full)
        }

        #[doc = concat!("Splits off `len` bytes as a lake of their own. The view can be")]
        #[doc = concat!("emptied and rewound without touching this ", $water, ", and goes away")]
        /// with it.
        ///
        /// ```
        #[doc = $setup]
        /// let mut view = water.split(1024);
        /// for _ in 0..3 {
        ///     view.alloc_str("scratch");
        ///     view.reset();
        /// }
        /// assert_eq!(water.used(), 1024);
        /// ```
        #[inline]
        #[track_caller]
        pub fn split(&self, len: usize) -> LakeView<'_> {
            // Any `len` is fine here: rounding a multiple of 16 up to 16
            // never overflows, and more than fits says no.
            let p = self.take(len, 16);
            // SAFETY: `len` bytes, taken from this lake for as long as it is
            // borrowed.
            LakeView {
                bed: unsafe { Bed::new(p, len) },
                water: PhantomData,
            }
        }

        #[doc = concat!("An empty [`Droplet`] at the top of the ", $water, ": bytes written into")]
        /// it grow in place, with no copying and no capacity to guess.
        ///
        /// ```
        #[doc = $setup]
        /// let mut response = water.droplet();
        /// response.push_str("HTTP/1.1 200 OK\r\nContent-Length: ");
        /// response.write_u64(13);
        /// response.push_str("\r\n\r\nHello, World!");
        /// assert!(response.finish().ends_with(b"13\r\n\r\nHello, World!"));
        /// ```
        #[inline(always)]
        pub fn droplet(&self) -> Droplet<'_> {
            Droplet::new(&self.bed)
        }

        #[doc = concat!("An empty [`Brook`] at the top of the ", $water, ": values pushed into it")]
        /// grow in place, like a `Vec` that never reallocates.
        ///
        /// ```
        #[doc = $setup]
        /// let mut ids = water.brook();
        /// ids.extend([4u32, 8, 15, 16, 23, 42]);
        /// ids.push(108);
        /// assert_eq!(ids.finish().iter().sum::<u32>(), 216);
        /// ```
        #[inline(always)]
        pub fn brook<T>(&self) -> Brook<'_, T> {
            Brook::new(&self.bed)
        }

        #[inline(always)]
        #[track_caller]
        fn place<T>(&self) -> *mut T {
            if size_of::<T>() == 0 {
                return NonNull::<T>::dangling().as_ptr();
            }
            self.take(size_of::<T>(), align_of::<T>()).cast().as_ptr()
        }

        #[inline(always)]
        fn try_place<T>(&self) -> Option<*mut T> {
            if size_of::<T>() == 0 {
                return Some(NonNull::<T>::dangling().as_ptr());
            }
            Some(
                self.try_take(size_of::<T>(), align_of::<T>())?
                    .cast()
                    .as_ptr(),
            )
        }
    };
}

#[cfg(feature = "alloc")]
pub(crate) use lake_api;

#[cfg(feature = "alloc")]
impl Lake {
    level_api!();
    lake_api!(
        "lake",
        "let water = lake::Lake::new(4096);",
        "When the lake is full. See [`try_alloc`](Self::try_alloc)."
    );
}

impl LakeView<'_> {
    level_api!();
    lake_api!(
        "lake",
        "let lake = lake::Lake::new(4096);\nlet water = lake.split(2048);",
        "When the lake is full. See [`try_alloc`](Self::try_alloc)."
    );
}

#[cfg(all(feature = "alloc", feature = "allocator-api2"))]
crate::allocator::allocator!(allocator_api2, [] Lake);
#[cfg(feature = "allocator-api2")]
crate::allocator::allocator!(allocator_api2, ['v] LakeView<'v>);
#[cfg(all(feature = "alloc", feature = "allocator-api2-04"))]
crate::allocator::allocator!(allocator_api2_04, [] Lake);
#[cfg(feature = "allocator-api2-04")]
crate::allocator::allocator!(allocator_api2_04, ['v] LakeView<'v>);

#[cfg(feature = "alloc")]
impl core::fmt::Debug for Lake {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Lake({:?})", self.bed)
    }
}

impl core::fmt::Debug for LakeView<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "LakeView({:?})", self.bed)
    }
}
