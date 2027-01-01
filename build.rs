fn main() {
    println!("cargo:rerun-if-env-changed=TESSEL_LIB_DIR");
    let dir = std::env::var("TESSEL_LIB_DIR").expect("TESSEL_LIB_DIR");
    println!("cargo:rustc-link-search=native={dir}");
    println!("cargo:rustc-link-lib=lemon_ui");
    println!("cargo:rerun-if-env-changed=LEMON_BUNDLE");
    if std::env::var_os("LEMON_BUNDLE").is_some() {
        println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
    } else {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
        println!("cargo:rustc-env=LEMON_DEV_LIB_DIR={dir}");
    }
}
