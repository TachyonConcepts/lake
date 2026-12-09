// Copies and digits, through raw pointers into room that was checked
// before. Everything here is unchecked on purpose: the checks happen once,
// in the callers, and not again for every byte.

/// `memcpy` without the call for the short lengths an arena mostly sees,
/// up to 64 bytes: two overlapping loads and stores cover any length
/// between a size and twice that size.
///
/// Each piece is a `copy_nonoverlapping` of a constant size, which the
/// compiler turns into one load and one store, and which keeps every byte
/// as it was: padding stays uninitialized and pointers keep their
/// provenance, so a copied `&str` or a struct with holes in it is still a
/// proper copy. (Moving the pieces as `MaybeUninit<[u64; 2]>` values does
/// the same, but in a loop the compiler parks them on the stack first.)
///
/// # Safety
///
/// `n` bytes must be readable at `src` and writable at `dst`, and the two
/// must not overlap.
#[inline(always)]
pub(crate) unsafe fn copy(src: *const u8, dst: *mut u8, n: usize) {
    /// The first `K` and the last `K` bytes, for `K <= n <= 2 * K`.
    #[inline(always)]
    unsafe fn ends<const K: usize>(src: *const u8, dst: *mut u8, n: usize) {
        // SAFETY: both pieces are inside the `n` bytes.
        unsafe {
            core::ptr::copy_nonoverlapping(src, dst, K);
            core::ptr::copy_nonoverlapping(src.add(n - K), dst.add(n - K), K);
        }
    }
    // SAFETY: every access stays within the `n` bytes the caller vouches
    // for on both sides.
    unsafe {
        if n <= 16 {
            if n >= 8 {
                ends::<8>(src, dst, n);
            } else if n >= 4 {
                ends::<4>(src, dst, n);
            } else if n > 0 {
                // 1 to 3 bytes: first, middle and last cover all of them.
                core::ptr::copy_nonoverlapping(src, dst, 1);
                core::ptr::copy_nonoverlapping(src.add(n / 2), dst.add(n / 2), 1);
                core::ptr::copy_nonoverlapping(src.add(n - 1), dst.add(n - 1), 1);
            }
        } else if n <= 32 {
            ends::<16>(src, dst, n);
        } else if n <= 64 {
            ends::<32>(src, dst, n);
        } else {
            core::ptr::copy_nonoverlapping(src, dst, n);
        }
    }
}

// Unaligned and little-endian on every target, so that byte 0 of the text
// is always the lowest byte of the word.

#[inline(always)]
unsafe fn store_u16(p: *mut u8, x: u16) {
    // SAFETY: the caller has room for two bytes at `p`.
    unsafe { p.cast::<u16>().write_unaligned(x.to_le()) }
}

#[inline(always)]
unsafe fn store_u32(p: *mut u8, x: u32) {
    // SAFETY: the caller has room for four bytes at `p`.
    unsafe { p.cast::<u32>().write_unaligned(x.to_le()) }
}

#[inline(always)]
unsafe fn store_u64(p: *mut u8, x: u64) {
    // SAFETY: the caller has room for eight bytes at `p`.
    unsafe { p.cast::<u64>().write_unaligned(x.to_le()) }
}

// Numbers. The same as in NanoClock and tachyon_json: a table of two-digit
// pairs, because a table load is cheaper than the division it replaces,
// and the digits go straight to their place with no temporary buffer.

const DIGITS: [u16; 128] = {
    let mut table = [0u16; 128];
    let mut i = 0;
    while i < 100 {
        table[i] = (b'0' + (i / 10) as u8) as u16 | ((b'0' + (i % 10) as u8) as u16) << 8;
        i += 1;
    }
    table
};

#[inline(always)]
fn pair(x: u32) -> u32 {
    DIGITS[(x & 127) as usize] as u32
}

/// 1 to 4 digits of `v < 10_000`. Returns the end.
#[inline(always)]
unsafe fn up_to_4(p: *mut u8, v: u32) -> *mut u8 {
    // SAFETY: at most four bytes, which the caller has room for.
    unsafe {
        if v < 100 {
            if v < 10 {
                *p = b'0' + v as u8;
                p.add(1)
            } else {
                store_u16(p, pair(v) as u16);
                p.add(2)
            }
        } else {
            let (hi, lo) = (v / 100, v % 100);
            if hi < 10 {
                *p = b'0' + hi as u8;
                store_u16(p.add(1), pair(lo) as u16);
                p.add(3)
            } else {
                store_u32(p, pair(hi) | pair(lo) << 16);
                p.add(4)
            }
        }
    }
}

/// 1 to 8 digits of `v < 100_000_000`. Returns the end.
#[inline(always)]
unsafe fn up_to_8(p: *mut u8, v: u32) -> *mut u8 {
    // SAFETY: at most eight bytes.
    unsafe {
        if v < 10_000 {
            up_to_4(p, v)
        } else {
            let p = up_to_4(p, v / 10_000);
            let lo = v % 10_000;
            store_u32(p, pair(lo / 100) | pair(lo % 100) << 16);
            p.add(4)
        }
    }
}

/// Exactly 8 digits of `v < 100_000_000`, leading zeros included.
#[inline(always)]
unsafe fn exactly_8(p: *mut u8, v: u32) {
    let (hi, lo) = (v / 10_000, v % 10_000);
    let word = pair(hi / 100) as u64
        | (pair(hi % 100) as u64) << 16
        | (pair(lo / 100) as u64) << 32
        | (pair(lo % 100) as u64) << 48;
    // SAFETY: eight bytes.
    unsafe { store_u64(p, word) }
}

/// The longest `u64` and `i64` in decimal.
pub(crate) const MAX_DIGITS: usize = 20;

const E8: u64 = 100_000_000;

/// `v` in decimal, up to 20 bytes. Returns the end.
///
/// All of it inline. Moving the long numbers out to a call of their own
/// made every number slower, the short ones too: the call takes the
/// pointer into the buffer, and the compiler stops keeping the writer in
/// registers around it.
#[inline(always)]
pub(crate) unsafe fn u64_at(p: *mut u8, v: u64) -> *mut u8 {
    // SAFETY: at most 20 bytes.
    unsafe {
        if v < E8 {
            up_to_8(p, v as u32)
        } else {
            nine_to_20(p, v)
        }
    }
}

/// 9 to 20 digits of `v >= 100_000_000`. Returns the end.
#[inline(always)]
unsafe fn nine_to_20(p: *mut u8, v: u64) -> *mut u8 {
    const E16: u64 = E8 * E8;
    // SAFETY: at most 20 bytes.
    unsafe {
        if v < E16 {
            let p = up_to_8(p, (v / E8) as u32);
            exactly_8(p, (v % E8) as u32);
            p.add(8)
        } else {
            let rest = v % E16;
            let p = up_to_4(p, (v / E16) as u32);
            exactly_8(p, (rest / E8) as u32);
            exactly_8(p.add(8), (rest % E8) as u32);
            p.add(16)
        }
    }
}

/// `v` in decimal with a sign, up to 20 bytes. Returns the end.
#[inline(always)]
pub(crate) unsafe fn i64_at(p: *mut u8, v: i64) -> *mut u8 {
    // SAFETY: at most 20 bytes.
    unsafe {
        if v < 0 {
            *p = b'-';
            u64_at(p.add(1), v.unsigned_abs())
        } else {
            u64_at(p, v as u64)
        }
    }
}

/// The last `width` digits of `v`, with leading zeros: `width` bytes.
/// Made for fixed fields such as `Content-Length: 0042` or a time of day.
#[inline(always)]
pub(crate) unsafe fn padded_at(p: *mut u8, mut v: u64, width: usize) {
    // SAFETY: exactly `width` bytes, two at a time from the end.
    unsafe {
        let mut at = width;
        while at >= 2 {
            at -= 2;
            store_u16(p.add(at), pair((v % 100) as u32) as u16);
            v /= 100;
        }
        if at == 1 {
            *p = b'0' + (v % 10) as u8;
        }
    }
}

/// A number in decimal, in a buffer of its own: for the rare write that
/// finds no room for the longest number in place. Out of line, so the
/// writers carry one copy of the digit code and not two.
pub(crate) struct Digits {
    buf: [u8; MAX_DIGITS],
    len: usize,
}

impl Digits {
    #[cold]
    #[inline(never)]
    pub(crate) fn u64(v: u64) -> Self {
        let mut buf = [0u8; MAX_DIGITS];
        // SAFETY: room for the longest number.
        let len = unsafe { u64_at(buf.as_mut_ptr(), v).offset_from(buf.as_ptr()) as usize };
        Self { buf, len }
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn i64(v: i64) -> Self {
        let mut buf = [0u8; MAX_DIGITS];
        // SAFETY: room for the longest number.
        let len = unsafe { i64_at(buf.as_mut_ptr(), v).offset_from(buf.as_ptr()) as usize };
        Self { buf, len }
    }

    #[inline(always)]
    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}
