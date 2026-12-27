use std::env;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let prism_lib_dir = env::var_os("PRISM_LIB_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest_dir.join("vendor/prism/lib"));

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=PRISM_LIB_DIR");
    println!("cargo:rustc-link-search=native={}", prism_lib_dir.display());
    println!("cargo:rustc-link-lib=dylib=prism");

    // Set runtime rpaths so the binary finds libprism.so whether run from target/, installed, or bundled.
    println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/lib");
    println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/vendor/prism/lib");
    println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/../vendor/prism/lib");
    println!("cargo:rustc-link-arg=-Wl,-rpath,{}", prism_lib_dir.display());
}
