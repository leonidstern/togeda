//! Compiles the AVFoundation shim (src/shim/av_shim.m) on macOS only. Every other target builds pure Rust.
fn main() {
    println!("cargo:rerun-if-changed=src/shim/av_shim.m");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    cc::Build::new().file("src/shim/av_shim.m").flag("-fobjc-arc").flag("-fmodules").flag("-Wno-deprecated-declarations").warnings(true).compile("tv_av_shim");
    for f in ["Foundation", "AVFoundation", "CoreMedia", "CoreVideo", "CoreGraphics", "ImageIO"] {
        println!("cargo:rustc-link-lib=framework={f}");
    }
}
