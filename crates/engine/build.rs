//! Builds native/ (CMake, -DDAW_BRIDGE_EMBED=ON) into libtogeda_engine (a .dylib on a Mac, a .so on Linux) with
//! everything it needs inside, and links the GPUI app to it. The first build compiles the C++ engine, its media
//! code and the VST3 SDK (about a minute on 4 cores); later builds are cached in target/.
//!
//! TOGEDA_ENGINE_LIB=<folder with libtogeda_engine> skips the build (a prebuilt one, CI's cache).
use std::{env, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=TOGEDA_ENGINE_LIB");
    println!("cargo:rerun-if-env-changed=TOGEDA_BUILD");
    let lib_dir = match env::var("TOGEDA_ENGINE_LIB") {
        Ok(dir) => PathBuf::from(dir),
        Err(_) => build(),
    };
    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-lib=dylib=togeda_engine");
    // Development runs find the library where it was built; the app bundle puts it in Contents/Frameworks and
    // its executable carries @executable_path/../Frameworks (step 1 of the shell plan).
    println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib_dir.display());
    println!("cargo:lib_dir={}", lib_dir.display());
}

fn build() -> PathBuf {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let bridge = manifest.join("../../native").canonicalize().expect("native/ next to crates/");
    for dir in ["base", "wire", "rt", "media", "io", "plugin_host", "services", "capi", "include", "third_party", "CMakeLists.txt"] {
        println!("cargo:rerun-if-changed={}", bridge.join(dir).display());
    }
    let mut cfg = cmake::Config::new(&bridge);
    cfg.define("DAW_BRIDGE_EMBED", "ON")
        .define("TOGEDA_TESTS", "OFF")
        .define("CMAKE_BUILD_TYPE", "Release")
        .profile("Release")
        .build_target("togeda_engine")
        // FetchContent unpacks archives with UTF-8 names (FLAC's): a C locale can't.
        .env("LC_ALL", "C.UTF-8")
        .env("LANG", "C.UTF-8");
    // A release's build number (crates/app/macos/bundle.sh): the engine and the helper apps carry it.
    if let Ok(build) = env::var("TOGEDA_BUILD") {
        cfg.define("DAW_BRIDGE_BUILD", build);
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        cfg.define("CMAKE_OSX_DEPLOYMENT_TARGET", env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "12.0".into()));
        let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
            "aarch64" => "arm64".to_string(),
            a => a.to_string(),
        };
        cfg.define("CMAKE_OSX_ARCHITECTURES", arch);
    }
    if which("ninja") {
        cfg.generator("Ninja");
    }
    let out = cfg.build();
    // build_target skips install: the library is in the build folder.
    out.join("build")
}

fn which(tool: &str) -> bool {
    env::var_os("PATH").is_some_and(|paths| env::split_paths(&paths).any(|p| p.join(tool).is_file()))
}
