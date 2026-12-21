fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=windows/Diffy.ico");
        winresource::WindowsResource::new()
            .set_icon("windows/Diffy.ico")
            .compile()
            .expect("compile the Diffy window icon");
    }
}
