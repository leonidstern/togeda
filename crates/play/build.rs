//! Where togeda-play finds libtogeda_engine: where it was built (development), and in the npm Mac package, where
//! the library sits beside it. (The Togeda app doesn't carry togeda-play.)
fn main() {
    if let Ok(dir) = std::env::var("DEP_TOGEDA_ENGINE_LIB_DIR") {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,{dir}");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path");
    }
}
