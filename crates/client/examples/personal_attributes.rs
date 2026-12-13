//! 使用真实 CHR 和公共属性所有者导出个人信息三十项，显式覆盖仅作为自动化输入。
use anyhow::{Context, Result};
use dnf_client::{assets::Assets, game_ui::PlayerStatus};
use dnf_game::{
    character::{
        attributes::{AttributeValue, CharacterAttributes},
        hp::initial_hp,
    },
    combat::{damage::DamageRules, mp::MpState},
};
use std::{
    io::{self, BufRead},
    path::Path,
};

/// 每行输入独立创建角色属性，避免测试补丁进入真实账号或场景。
fn main() -> Result<()> {
    let mut assets = Assets::open(Path::new("dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    for line in io::stdin().lock().lines() {
        let input: serde_json::Value = serde_json::from_str(&line?)?;
        let (_, document) = dnf_pvf::character::Document::for_job(
            &assets.pvf,
            input["job"].as_u64().unwrap_or(0).try_into()?,
        )?;
        let mut attributes = CharacterAttributes::from_level(
            &document,
            input["level"].as_i64().unwrap_or(1).try_into()?,
            input["growth"].as_u64().unwrap_or(0).try_into()?,
        )?;
        for (kind, entries) in [(false, &input["bases"]), (true, &input["multipliers"])] {
            if let Some(entries) = entries.as_object() {
                for (tag, value) in entries {
                    if kind {
                        attributes.set_multiplier(
                            tag,
                            value.as_f64().context("multiplier required")? as f32,
                        )?;
                    } else {
                        attributes
                            .set_base(tag, value.as_i64().context("base required")?.try_into()?)?;
                    }
                }
            }
        }
        for (name, target) in [
            ("weapon_attack", &mut attributes.weapon_attack),
            ("equipment_defense", &mut attributes.equipment_defense),
        ] {
            if let Some(values) = input[name].as_array() {
                anyhow::ensure!(values.len() == 2, "native pair required");
                for (index, value) in values.iter().enumerate() {
                    target[index] = AttributeValue {
                        base: value.as_i64().context("base required")?.try_into()?,
                        multiplier: 1.0,
                    };
                }
            }
        }
        if let Some(values) = input["critical_hit"].as_array() {
            for (index, value) in values.iter().enumerate() {
                attributes.critical_hit[index] =
                    value.as_f64().context("critical required")? as f32;
            }
        }
        if let Some(value) = input["hit_rate"].as_f64() {
            attributes.hit_rate = value as f32;
        }
        let hp = initial_hp(&attributes)?;
        let mp = MpState::initialized(attributes.integer("[mp max]")?);
        let rules = DamageRules::load(&assets.pvf)?;
        let status = PlayerStatus {
            actor_id: 0,
            hp: &hp,
            mp: &mp,
            attributes: &attributes,
            rules: &rules,
        };
        let values = (0..30)
            .map(|index| status.personal_value(index))
            .collect::<Result<Vec<_>>>()?;
        let descriptions = (0..30)
            .map(|index| status.personal_description(index, &assets))
            .collect::<Result<Vec<_>>>()?;
        println!(
            "{}",
            serde_json::json!({"attributes":status.attributes,"values":values,"descriptions":descriptions})
        );
    }
    Ok(())
}
