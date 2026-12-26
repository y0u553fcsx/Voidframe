fn main() {
    println!("cargo:rerun-if-changed=assets/voidframe.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/voidframe.ico")
        .set("ProductName", "voidframe")
        .set("FileDescription", "voidframe photo viewer")
        .compile()
        .expect("the Windows SDK is required to embed the voidframe icon");
}
