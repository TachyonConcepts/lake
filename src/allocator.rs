// `Allocator` from allocator-api2 for `&Lake`, `&LakeView` and `&Sea`, so
// that `Vec`, `Box` and hashbrown's `HashMap` can live in a lake and go
// away with it in one `reset`. For version 0.2, which hashbrown and bumpalo
// use, and 0.4, which blink-alloc does: the trait is the same, the crates
// are not.
//
// A macro, expanded in the module of each type, so that it reaches the
// private `take` of each: a lake says no when it is full, a sea grows.
//
// A block on top of the lake grows in place, without a copy, and gives its
// memory back when it is freed or shrunk. A block that is not on top stays
// where it is until the lake is emptied, as everything in a lake does.

macro_rules! allocator {
    ($api:ident, [$($g:tt)*] $ty:ty) => {
        // SAFETY: a block stays valid for as long as the lake is borrowed,
        // and the reference is that borrow: emptying the lake takes `&mut`.
        // Copies of the reference are the same lake. A block is handed out
        // once, and taken back only when it is on top, which means nothing
        // was allocated after it.
        unsafe impl<$($g)*> $api::alloc::Allocator for &$ty {
            #[inline(always)]
            fn allocate(
                &self,
                layout: core::alloc::Layout,
            ) -> Result<core::ptr::NonNull<[u8]>, $api::alloc::AllocError> {
                match self.try_take(layout.size(), layout.align()) {
                    Some(p) => Ok(core::ptr::NonNull::slice_from_raw_parts(p, layout.size())),
                    None => Err($api::alloc::AllocError),
                }
            }

            #[inline(always)]
            unsafe fn deallocate(&self, ptr: core::ptr::NonNull<u8>, layout: core::alloc::Layout) {
                let start = ptr.as_ptr() as usize;
                if start + layout.size() == self.bed.pos() {
                    // SAFETY: on top, so nothing after it, and the caller
                    // is done with it.
                    unsafe { self.bed.set_pos(start) }
                }
            }

            #[inline]
            unsafe fn grow(
                &self,
                ptr: core::ptr::NonNull<u8>,
                old: core::alloc::Layout,
                new: core::alloc::Layout,
            ) -> Result<core::ptr::NonNull<[u8]>, $api::alloc::AllocError> {
                let start = ptr.as_ptr() as usize;
                let pos = self.bed.pos();
                // On top, aligned well enough, and room above it: the block
                // just gets longer. A `Vec` pushed in a loop stays here.
                if start + old.size() == pos
                    && start & (new.align() - 1) == 0
                    && new.size() - old.size() <= self.bed.end() - pos
                {
                    // SAFETY: the new end is inside the lake, and above it
                    // is free.
                    unsafe { self.bed.set_pos(start + new.size()) }
                    return Ok(core::ptr::NonNull::slice_from_raw_parts(ptr, new.size()));
                }
                let to = $api::alloc::Allocator::allocate(self, new)?;
                // SAFETY: the old block is the caller's, the new one is
                // fresh, and both hold `old.size()` bytes.
                unsafe {
                    core::ptr::copy_nonoverlapping(ptr.as_ptr(), to.as_ptr().cast(), old.size())
                };
                Ok(to)
            }

            #[inline]
            unsafe fn shrink(
                &self,
                ptr: core::ptr::NonNull<u8>,
                old: core::alloc::Layout,
                new: core::alloc::Layout,
            ) -> Result<core::ptr::NonNull<[u8]>, $api::alloc::AllocError> {
                let start = ptr.as_ptr() as usize;
                if start & (new.align() - 1) == 0 {
                    if start + old.size() == self.bed.pos() {
                        // SAFETY: on top: the tail goes back to the lake.
                        unsafe { self.bed.set_pos(start + new.size()) }
                    }
                    return Ok(core::ptr::NonNull::slice_from_raw_parts(ptr, new.size()));
                }
                let to = $api::alloc::Allocator::allocate(self, new)?;
                // SAFETY: as in `grow`, `new.size()` bytes this time.
                unsafe {
                    core::ptr::copy_nonoverlapping(ptr.as_ptr(), to.as_ptr().cast(), new.size())
                };
                Ok(to)
            }
        }
    };
}

pub(crate) use allocator;
