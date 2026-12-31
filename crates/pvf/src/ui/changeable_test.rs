#[test]
/// 六个脚本同时覆盖路径、原图片编号和普通帧不等于禁用帧的情况。
fn changeable_buttons() -> Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf");
    if !path.is_file() {
        return Ok(());
    }
    let a = crate::Archive::open(path, &Default::default())?;
    let mut count = 0;
    for name in [
        "expertjob",
        "compounditem",
        "expertjob/skillusing",
        "expertjob/skillrequest",
        "powerwar/joinorsecedepower",
        "powerwar/joinorsecedepowerwar",
    ] {
        let raw = a.read(&format!("ui/{name}.cbt"))?;
        count += ChangeableButton::parse(&raw)?.len();
        assert!(ChangeableButton::select(&raw, 0).is_err());
    }
    assert_eq!(count, 10);
    Ok(())
}
