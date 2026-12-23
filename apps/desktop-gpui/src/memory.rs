//! Memory that the C library holds on to.

/// Gives freed memory back to the system. glibc keeps what each thread freed:
/// about a gigabyte after a few videos, and a hundred megabytes after a page of
/// posters. Other systems do this on their own.
pub fn give_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        std::thread::spawn(|| unsafe { malloc_trim(0) });
    }
}
