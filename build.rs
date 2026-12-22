// Puts the rabbit icon and version info into swish.exe. A failure here must not break the build.
fn main() {
    println!("cargo:rerun-if-changed=assets/swish.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/swish.ico")
        .set("ProductName", "Swish")
        .set(
            "FileDescription",
            "Swish - free Windows cleaner, registry cleaner and uninstaller",
        );
    if let Err(e) = res.compile() {
        println!("cargo:warning=could not embed the icon: {e}");
    }
}
