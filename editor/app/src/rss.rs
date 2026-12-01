/// Peak resident set size in MiB (getrusage; ru_maxrss is KiB on Linux, bytes on macOS).
#[cfg(unix)]
pub fn peak_mib() -> f64 {
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) } != 0 {
        return 0.0;
    }
    let v = ru.ru_maxrss as f64;
    if cfg!(target_os = "macos") { v / 1048576.0 } else { v / 1024.0 }
}

#[cfg(not(unix))]
pub fn peak_mib() -> f64 {
    0.0
}
