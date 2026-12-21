fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=windows/Diffy.ico");
        winresource::WindowsResource::new()
            .set("FileDescription", "Diffy")
            .set("ProductName", "Diffy")
            .set("OriginalFilename", "diffy.exe")
            .set_icon("windows/Diffy.ico")
            .compile()
            .expect("compile the Diffy window icon");
    }
}
