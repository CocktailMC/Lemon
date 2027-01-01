fn main() {
    println!("cargo:rerun-if-env-changed=TESSEL_LIB_DIR");
    let dir = std::env::var("TESSEL_LIB_DIR").expect("TESSEL_LIB_DIR");
    println!("cargo:rustc-link-search=native={dir}");
    println!("cargo:rustc-link-lib=lemon_ui");
    println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
}
