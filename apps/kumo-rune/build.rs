fn main() {
    // Windows MSVC defaults to a 1 MB main-thread stack (vs 8 MB on Linux/macOS),
    // which unoptimized dev builds of deeply nested Rune view trees can exceed.
    // Match the Unix 8 MB default for the kumo-rune desktop binary only;
    // wasm32 and workspace dependencies are unaffected.
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bin=kumo-rune=/STACK:8388608");
    }
}
