use std::env;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "linux" {
        // Relative runtime rpaths only (never bake build-machine absolute paths into release binaries).
        println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/lib");
        println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/vendor/prism/lib");
        println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/../vendor/prism/lib");
        println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/../../vendor/prism/lib");
        println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/../../../vendor/prism/lib");
    } else if target_os == "macos" {
        println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/lib");
        println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../lib");
    }
}
