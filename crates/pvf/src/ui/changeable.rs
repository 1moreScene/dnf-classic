//! A4030A 按顺序装载可切换按钮。图片管理器编号和 IMG 路径是两种独立的来源。
use crate::reader::Reader;
use anyhow::{Context, Result, ensure};

#[derive(Clone, Debug, PartialEq)]
pub enum ImageSource {
    Path(String),
    Index(i32),
}
#[derive(Clone, Debug, PartialEq)]
pub struct ChangeableButton {
    pub source: ImageSource,
    pub frames: [i32; 4],
}
impl ChangeableButton {
    /// A403A0、A40412、A40484 读取来源和四态帧，段名使用标签，字段名使用引号串。
    pub fn parse(raw: &[u8]) -> Result<Vec<Self>> {
        let mut r = Reader::new(raw)?;
        let mut result = vec![];
        while r.more() {
            ensure!(r.tag()? == "[changeable button]", "expected button");
            let source = match r.string()?.as_str() {
                "[img path]" => ImageSource::Path(r.string()?),
                "[img index]" => ImageSource::Index(r.integer()?),
                _ => anyhow::bail!("invalid button image"),
            };
            ensure!(r.string()? == "[button index]", "expected button frames");
            let frames = r.integers()?;
            ensure!(r.tag()? == "[/changeable button]", "unclosed button");
            result.push(Self { source, frames });
        }
        ensure!(!result.is_empty(), "empty button script");
        Ok(result)
    }
    /// A40150 不接受零，原表首项预留，脚本的首段对应选项一。
    pub fn select(raw: &[u8], index: usize) -> Result<Self> {
        let rows = Self::parse(raw)?;
        rows.into_iter()
            .nth(index.checked_sub(1).context("zero button index")?)
            .context("unknown button index")
    }
}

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
