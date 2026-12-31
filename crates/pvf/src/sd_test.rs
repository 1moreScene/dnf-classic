use super::*;

/// 在完整的 Citris 数据目录上验证全部 SD，不只验证窗口用到的 int。
#[test]
fn citris_sd_documents() -> Result<()> {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf");
    if !path.is_file() {
        return Ok(());
    }
    let archive = crate::Archive::open(path, &Default::default())?;
    let mut count = 0;
    for entry in archive
        .entries()
        .iter()
        .filter(|e| e.path.to_ascii_lowercase().ends_with(".sd"))
    {
        let body = archive.read_entry(entry)?;
        Document::parse(&body).with_context(|| entry.path.clone())?;
        count += 1;
    }
    assert_eq!(count, 13);
    Ok(())
}

/// 段必须闭合，数值和字符串不能混读。
#[test]
fn invalid_sd() {
    for text in [
        "[int]",
        "[int] `k` 1 [/float]",
        "[string] `k` 2 [/string]",
        "[float] `k` NaN [/float]",
    ] {
        assert!(Document::parse(text.as_bytes()).is_err());
    }
}
