fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=windows/Gitboard.ico");
        winresource::WindowsResource::new()
            .set_icon("windows/Gitboard.ico")
            .compile()
            .expect("compile the Gitboard window icon");
    }
}
