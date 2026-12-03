//! Where togeda-play finds libtogeda_engine: where it was built (development), and in the app bundle, where
//! togeda-play sits in Contents/Helpers/cli and the library in Contents/Frameworks, and in the npm Mac package, where
//! the library sits beside it.
fn main() {
    if let Ok(dir) = std::env::var("DEP_TOGEDA_ENGINE_LIB_DIR") {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,{dir}");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path/../../Frameworks");
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path");
    }
}
