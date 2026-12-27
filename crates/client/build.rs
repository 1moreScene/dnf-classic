/// 鸿蒙的 Rust 目标使用 Linux 内核标识，按 target_env 区分移动端和桌面 Linux。
fn main() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    let ohos = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("ohos");
    for (name, enabled) in [
        ("mobile_platform", ohos || matches!(os.as_str(), "android" | "ios")),
        ("mobile_install", ohos || os == "android"),
    ] {
        println!("cargo:rustc-check-cfg=cfg({name})");
        if enabled {
            println!("cargo:rustc-cfg={name}");
        }
    }
}
