fn main() {
    println!("cargo:rerun-if-changed=assets/taskbarinfo.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon_with_id("assets/taskbarinfo.ico", "1")
            .compile()
            .expect("embed the Taskbarinfo application icon");
    }
}
