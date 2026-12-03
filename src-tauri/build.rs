fn main() {
    tauri_build::build();
    println!("cargo:rerun-if-changed=src/midi_macos.c");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        cc::Build::new()
            .file("src/midi_macos.c")
            .compile("molti_midi");
        println!("cargo:rustc-link-lib=framework=CoreMIDI");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
    }
}
