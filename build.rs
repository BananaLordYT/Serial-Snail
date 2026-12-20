fn main() {
    println!("cargo:rerun-if-changed=packaging/icon.ico");
    println!("cargo:rerun-if-changed=packaging/app.rc");
    // only when building the Windows exe (not the web build, even on a Windows machine)
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // the exe's icon in Explorer, the Start menu and the taskbar
        let _ = embed_resource::compile("packaging/app.rc", embed_resource::NONE);
    }
}
