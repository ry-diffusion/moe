fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    // On Linux libcef is beside the program.
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "linux") {
        println!("cargo::rustc-link-arg-bins=-Wl,-rpath,$ORIGIN");
    }
}
