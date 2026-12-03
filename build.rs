fn main() {
    winresource::WindowsResource::new()
        .set_icon("assets/luma.ico")
        .compile()
        .unwrap();
}
