//! 9B2D60 的等级费用表及 9B2B50 的索西雅对话。两者均为 ETC 中的成对声明。
use crate::{Archive, character::TextValue, passive_object::declarations};
use anyhow::{Context, Result, ensure};

/// 保留原始参数顺序，不能跨过结束标签继续读取下一节。
fn section(pvf: &Archive, path: &str, name: &str) -> Result<Vec<String>> {
    let mut rows = declarations(&pvf.read(path)?)?.into_iter();
    let row = rows
        .find(|r| r.tag == format!("[{name}]"))
        .with_context(|| format!("{path}: missing {name}"))?;
    ensure!(
        rows.next().is_some_and(|r| r.tag == format!("[/{name}]")),
        "unterminated {name}"
    );
    Ok(row.values)
}

/// 保留 tutorialinfo.etc 的原始对话顺序，由客户端按 string.lst 解析词条。
pub fn recover_dialog(pvf: &Archive) -> Result<Vec<TextValue>> {
    section(pvf, "etc/tutorialinfo.etc", "stamina recover dialog")?
        .iter()
        .map(|v| TextValue::reference(v))
        .collect()
}

#[derive(Debug, Clone)]
pub struct StaminaRecoveryCost(Vec<u32>);
impl StaminaRecoveryCost {
    /// 等级从 1 开始。拒绝负数和小数，不能把无效表当成免费服务。
    pub fn load(pvf: &Archive) -> Result<Self> {
        let rows = section(pvf, "etc/serverparameter.etc", "stamina recovery cost")?;
        ensure!(!rows.is_empty(), "empty stamina recovery cost");
        Ok(Self(
            rows.iter()
                .map(|raw| Ok(u32::try_from(raw.parse::<i32>()?)?))
                .collect::<Result<_>>()?,
        ))
    }

    /// 9B2D60 与 Handle_RECOVER_STAMINA 均按未恢复部分计费，超过表尾取最后一级。
    pub fn cost(&self, level: u8, stamina: u8) -> Result<u32> {
        ensure!(
            level > 0 && stamina <= 100,
            "invalid stamina recovery input"
        );
        let base = self.0[usize::from(level).min(self.0.len()) - 1];
        Ok(u32::try_from(
            u64::from(base) * u64::from(100 - stamina) / 90,
        )?)
    }
}
