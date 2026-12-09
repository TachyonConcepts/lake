// The byte writing API shared by `Droplet` and `SmallLake`. Each of them
// provides two things:
//
//   unsafe fn spare(&mut self, max: usize) -> Option<*mut u8>
//       room for `max` more bytes at the end, or None;
//   unsafe fn advance(&mut self, n: usize)
//       the first `n` of those bytes are written now.
//
// and this macro builds the rest on top. Numbers are written straight into
// the buffer when there is room for the longest one, which is nearly always.

macro_rules! writer_api {
    () => {
        /// Makes sure `additional` more bytes fit at the end, for
        /// [`spare_capacity_mut`](Self::spare_capacity_mut). A droplet
        /// that is not on top moves up first.
        ///
        /// # Panics
        ///
        /// When there is no room for them.
        #[inline(always)]
        #[track_caller]
        pub fn reserve(&mut self, additional: usize) {
            if self.try_reserve(additional).is_err() {
                $crate::bed::full(additional, self.remaining());
            }
        }

        /// [`reserve`](Self::reserve) that returns
        /// [`Full`](crate::Full) instead of panicking.
        #[inline(always)]
        pub fn try_reserve(&mut self, additional: usize) -> Result<(), $crate::Full> {
            // SAFETY: nothing is written, so there is nothing to advance
            // over; the room is only looked at.
            match unsafe { self.spare(additional) } {
                Some(_) => Ok(()),
                None => Err($crate::Full),
            }
        }

        /// Appends one byte.
        ///
        /// # Panics
        ///
        /// When there is no room left.
        #[inline(always)]
        #[track_caller]
        pub fn push(&mut self, byte: u8) {
            // SAFETY: room for one byte, written right away.
            unsafe {
                match self.spare(1) {
                    Some(p) => {
                        *p = byte;
                        self.advance(1);
                    }
                    None => $crate::bed::full(1, self.remaining()),
                }
            }
        }

        /// Appends `bytes`.
        ///
        /// # Panics
        ///
        /// When there is not enough room left. See
        /// [`try_write`](Self::try_write).
        #[inline(always)]
        #[track_caller]
        pub fn write(&mut self, bytes: &[u8]) {
            if self.try_write(bytes).is_err() {
                $crate::bed::full(bytes.len(), self.remaining());
            }
        }

        /// [`write`](Self::write) that returns [`Full`](crate::Full)
        /// instead of panicking, and writes nothing then.
        #[inline(always)]
        pub fn try_write(&mut self, bytes: &[u8]) -> Result<(), $crate::Full> {
            let n = bytes.len();
            // SAFETY: room for `n` bytes, all of them written right away.
            unsafe {
                let Some(p) = self.spare(n) else {
                    return Err($crate::Full);
                };
                $crate::raw::copy(bytes.as_ptr(), p, n);
                self.advance(n);
            }
            Ok(())
        }

        /// Appends a string.
        ///
        /// # Panics
        ///
        /// When there is not enough room left.
        #[inline(always)]
        #[track_caller]
        pub fn push_str(&mut self, s: &str) {
            let n = s.len();
            // SAFETY: room for `n` bytes, all of them written right away.
            unsafe {
                match self.spare(n) {
                    Some(p) => {
                        $crate::raw::copy(s.as_ptr(), p, n);
                        self.advance(n);
                    }
                    None => $crate::bed::full(n, self.remaining()),
                }
            }
        }

        /// Appends `v` in decimal.
        ///
        /// # Panics
        ///
        /// When there is not enough room left.
        #[inline(always)]
        #[track_caller]
        pub fn write_u64(&mut self, v: u64) {
            // SAFETY: room for the longest number, and exactly the digits
            // written are kept.
            unsafe {
                match self.spare($crate::raw::MAX_DIGITS) {
                    Some(p) => {
                        let end = $crate::raw::u64_at(p, v);
                        self.advance(end.offset_from(p) as usize);
                    }
                    None => self.write($crate::raw::Digits::u64(v).as_bytes()),
                }
            }
        }

        /// Appends `v` in decimal, with a `-` if it is negative.
        ///
        /// # Panics
        ///
        /// When there is not enough room left.
        #[inline(always)]
        #[track_caller]
        pub fn write_i64(&mut self, v: i64) {
            // SAFETY: as in `write_u64`.
            unsafe {
                match self.spare($crate::raw::MAX_DIGITS) {
                    Some(p) => {
                        let end = $crate::raw::i64_at(p, v);
                        self.advance(end.offset_from(p) as usize);
                    }
                    None => self.write($crate::raw::Digits::i64(v).as_bytes()),
                }
            }
        }

        /// Appends the last `width` digits of `v`, with leading zeros:
        /// `write_u64_padded(42, 4)` writes `0042`. For fixed-width fields.
        ///
        /// # Panics
        ///
        /// When there is not enough room left.
        #[inline(always)]
        #[track_caller]
        pub fn write_u64_padded(&mut self, v: u64, width: usize) {
            // SAFETY: room for `width` bytes, all of them written.
            unsafe {
                match self.spare(width) {
                    Some(p) => {
                        $crate::raw::padded_at(p, v, width);
                        self.advance(width);
                    }
                    None => $crate::bed::full(width, self.remaining()),
                }
            }
        }
    };
}

macro_rules! writer_traits {
    ([$($g:tt)*] $($ty:tt)*) => {
        impl<$($g)*> core::fmt::Write for $($ty)* {
            #[inline]
            fn write_str(&mut self, s: &str) -> core::fmt::Result {
                let n = s.len();
                // SAFETY: room for `n` bytes, all of them written.
                unsafe {
                    let p = self.spare(n).ok_or(core::fmt::Error)?;
                    $crate::raw::copy(s.as_ptr(), p, n);
                    self.advance(n);
                }
                Ok(())
            }
        }

        #[cfg(feature = "std")]
        impl<$($g)*> std::io::Write for $($ty)* {
            #[inline]
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.write_all(buf).map(|()| buf.len())
            }

            #[inline]
            fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
                self.try_write(buf).map_err(|_| std::io::ErrorKind::WriteZero.into())
            }

            #[inline]
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
    };
}

pub(crate) use {writer_api, writer_traits};

/// `Name("text")` when the bytes are UTF-8, `Name([1, 2, 3])` when not.
pub(crate) fn debug_bytes(
    f: &mut core::fmt::Formatter<'_>,
    name: &str,
    bytes: &[u8],
) -> core::fmt::Result {
    match core::str::from_utf8(bytes) {
        Ok(s) => write!(f, "{name}({s:?})"),
        Err(_) => write!(f, "{name}({bytes:?})"),
    }
}
