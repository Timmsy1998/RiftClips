fn main() {
    println!("cargo:rerun-if-changed=assets/mark.ico");
    tauri_winres::WindowsResource::new()
        .set_icon("assets/mark.ico")
        .set("ProductName", "RiftClips")
        .set("FileDescription", "RiftClips")
        .compile()
        .expect("Windows SDK resource compiler required");
}
