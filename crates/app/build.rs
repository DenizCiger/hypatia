//! The icon and the name of the program for Windows.

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/windows/hypatia.ico");
    // Only the tools of Windows can do it.
    if !cfg!(windows) || std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut r = winresource::WindowsResource::new();
    r.set_icon("../../packaging/windows/hypatia.ico");
    r.set("ProductName", "Hypatia").set("FileDescription", "Hypatia");
    r.compile().expect("the icon goes into the program");
}
