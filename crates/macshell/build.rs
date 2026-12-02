//! On macOS: compiles swift/*.swift into a static library (libTogedaShell.a) with the Xcode toolchain and links it
//! with the Swift runtime and AppKit. Anywhere else: nothing, and src/mac.rs is replaced by no-ops, so Linux builds
//! and tests (cloud sessions) never need Swift.
use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=swift");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        a => a,
    }
    .to_string();
    // The app's floor (LSMinimumSystemVersion in the bundle's Info.plist, crates/app/macos/bundle.sh).
    let min = env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "12.0".into());
    let target = format!("{arch}-apple-macos{min}");
    let release = env::var("PROFILE").as_deref() == Ok("release");

    let mut sources: Vec<PathBuf> = std::fs::read_dir("swift")
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "swift"))
        .collect();
    sources.sort();
    let lib = out.join("libTogedaShell.a");
    let mut swiftc = Command::new("xcrun");
    swiftc
        .args(["swiftc", "-emit-library", "-static", "-parse-as-library", "-module-name", "TogedaShell"])
        .args(["-target", &target, "-swift-version", "5"])
        // Release: the files optimized as one module, so calls between them inline and what nothing reaches falls
        // away at link (rustc passes -dead_strip). Without it swiftc optimizes file by file.
        .args(if release { &["-O", "-whole-module-optimization"][..] } else { &["-Onone"][..] })
        .arg("-o")
        .arg(&lib)
        .args(&sources);
    let status = swiftc.status().expect("xcrun swiftc (Xcode or its command line tools) is needed to build the Mac shell");
    assert!(status.success(), "swiftc failed");

    // The Swift runtime: the OS's copy in /usr/lib/swift (macOS 12 has it), plus the toolchain's back-deploy
    // compatibility libraries that the static library may ask for.
    let sdk = run(&["xcrun", "--sdk", "macosx", "--show-sdk-path"]);
    let swiftc_path = run(&["xcrun", "--find", "swiftc"]);
    let toolchain_lib = PathBuf::from(swiftc_path).parent().unwrap().parent().unwrap().join("lib/swift/macosx");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
    println!("cargo:rustc-link-search=native={}", toolchain_lib.display());
    println!("cargo:rustc-link-search=native=/usr/lib/swift");
    println!("cargo:rustc-link-lib=static=TogedaShell");
    for f in ["AppKit", "Foundation", "UniformTypeIdentifiers", "ServiceManagement", "WebKit"] {
        println!("cargo:rustc-link-lib=framework={f}");
    }
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
}

fn run(args: &[&str]) -> String {
    let o = Command::new(args[0]).args(&args[1..]).output().expect(args[0]);
    assert!(o.status.success(), "{args:?} failed");
    String::from_utf8(o.stdout).unwrap().trim().to_string()
}
