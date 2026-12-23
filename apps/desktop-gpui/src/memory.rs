//! Memory that glibc holds on to. Other systems give it back on their own.

/// Gives each large block back as soon as it is freed. By default glibc soon
/// keeps blocks of several megabytes, and each thread that decoded a picture
/// kept a few. Runs before any other thread starts.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn set_up() {
    const M_MMAP_THRESHOLD: i32 = -3;
    unsafe extern "C" {
        fn mallopt(param: i32, value: i32) -> i32;
    }
    unsafe { mallopt(M_MMAP_THRESHOLD, 128 * 1024) };
}

/// Gives back what is free now: about a gigabyte after a few videos.
pub fn give_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        std::thread::spawn(|| unsafe { malloc_trim(0) });
    }
}
