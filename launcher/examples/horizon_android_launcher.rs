//! Installed as libhorizon_launcher.so so Android permits execution from nativeLibraryDir.
#[cfg(target_os = "android")]
fn main() {
    let code = horizon_launcher::android::play().unwrap_or_else(|| {
        eprintln!("This helper only monitors a game started by the Android launcher.");
        2
    });
    std::process::exit(code);
}

#[cfg(not(target_os = "android"))]
fn main() {
    eprintln!("This helper requires Android.");
    std::process::exit(2);
}
