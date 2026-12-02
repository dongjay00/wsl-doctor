//! `O_NOFOLLOW`: open the path itself, never what a symbolic link there
//! points to. Used for temporary files (the journal is opened with `rustix`
//! `openat`, which takes the flag directly).

/// `O_NOFOLLOW` for `custom_flags`. The flag is a small positive bit, so the
/// conversion is exact; the assertion makes the compiler check that.
pub(crate) const NO_FOLLOW: i32 = {
    let bits = rustix::fs::OFlags::NOFOLLOW.bits();
    assert!(bits > 0 && bits <= i32::MAX as u32);
    bits as i32
};
