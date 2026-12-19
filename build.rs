fn main() {
    println!("cargo:rerun-if-changed=packaging/icon.ico");
    println!("cargo:rerun-if-changed=packaging/app.rc");
    #[cfg(windows)]
    {
        // the exe's icon in Explorer, the Start menu and the taskbar
        let _ = embed_resource::compile("packaging/app.rc", embed_resource::NONE);
    }
}
