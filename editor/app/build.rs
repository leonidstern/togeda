//! With the `native` feature: the app finds libtogeda_engine where editor/engine built it (development runs) and,
//! inside Togeda.app, in Contents/Frameworks. A dependency's rpath doesn't reach this binary, so it's set here.
fn main() {
    if let Ok(dir) = std::env::var("DEP_TOGEDA_ENGINE_LIB_DIR") {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,{dir}");
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
            println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path/../Frameworks");
        } else {
            println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN");
        }
    }
}
