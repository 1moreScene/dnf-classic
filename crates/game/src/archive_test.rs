/// Android 的独立测试进程在设备工作目录读取同一版本的运行档，其他目标沿用工程路径。
pub(crate) fn test_archive() -> anyhow::Result<dnf_pvf::Archive> {
    let path = if cfg!(target_os = "android") {
        "dnf-client/Script.pvf"
    } else {
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf")
    };
    dnf_pvf::Archive::open(path, &Default::default())
}
