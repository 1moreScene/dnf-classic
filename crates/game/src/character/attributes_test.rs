//! 每帧属性查询保持 CHR 脚本标签语义，不缓存已经套用状态的属性值。
use super::*;

/// 原样小写标签不分配；外部混合大小写与原有 ASCII 规则一致，读写和未知标签都经过相同路径。
#[test]
fn phase11_attribute_keys() -> Result<()> {
    for key in ["[hp max]", "[mp max]", "[hp regen speed]", "[mp regen speed]", "[fire resistance]"] {
        assert!(matches!(attribute_key(key), Cow::Borrowed(s) if std::ptr::eq(s, key)));
    }
    assert_eq!(attribute_key("[Mp MAX]"), "[mp max]");
    assert_eq!(attribute_key("ÉA"), "Éa");
    let archive = crate::test_archive()?;
    let (_, doc) = Document::for_job(&archive, crate::jobs::constants::job::SWORDMAN as u8)?;
    let mut attributes = CharacterAttributes::from_level(&doc, 60, 0)?;
    attributes.set_base("[MP max]", 100)?;
    attributes.add_base("[mp MAX]", 20)?;
    attributes.set_multiplier("[Mp MaX]", 1.5)?;
    attributes.add_multiplier("[MP MAX]", 1., 0.5)?;
    assert_eq!(attributes.integer("[mp max]")?, 240);
    assert_eq!(attributes.integer("[MP MAX]")?, 240);
    assert_eq!(attributes.get("[Unknown]").unwrap_err().to_string(), "unknown character attribute: [Unknown]");
    Ok(())
}
