fn main() {
    println!("cargo:rerun-if-env-changed=TESSEL_LIB_DIR");
    let dir = std::env::var("TESSEL_LIB_DIR").expect("TESSEL_LIB_DIR");
    println!("cargo:rustc-link-search=native={dir}");
    if std::env::var_os("CARGO_FEATURE_STATIC_UI").is_some() {
        println!("cargo:rerun-if-changed={dir}/liblemon_native.a");
        println!("cargo:rustc-link-lib=static=lemon_native");
        println!("cargo:rustc-link-lib=stdc++");
        println!("cargo:rustc-link-lib=vulkan");
        if std::env::var_os("CARGO_FEATURE_STATIC_SDL").is_some() {
            println!("cargo:rerun-if-env-changed=SDL_STATIC_LIB_DIR");
            if let Ok(sdl) = std::env::var("SDL_STATIC_LIB_DIR") {
                println!("cargo:rustc-link-search=native={sdl}");
                for archive in ["libSDL3.a", "libSDL3_ttf.a"] {
                    println!("cargo:rerun-if-changed={sdl}/{archive}");
                }
            }
            println!("cargo:rustc-link-lib=static=SDL3_ttf");
            println!("cargo:rustc-link-lib=static=SDL3");
            for name in ["libharfbuzz.so.0", "libfreetype.so.6"] {
                println!("cargo:rustc-link-lib=dylib:+verbatim={name}");
            }
        } else {
            for name in ["libSDL3_ttf.so.0", "libSDL3.so.0"] {
                println!("cargo:rustc-link-lib=dylib:+verbatim={name}");
            }
        }
        return;
    }
    println!("cargo:rustc-link-lib=lemon_ui");
    println!("cargo:rerun-if-env-changed=LEMON_BUNDLE");
    if std::env::var_os("LEMON_BUNDLE").is_some() {
        println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
    } else {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
        println!("cargo:rustc-env=LEMON_DEV_LIB_DIR={dir}");
    }
}
