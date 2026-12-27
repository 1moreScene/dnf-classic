//! 圆舞棍试探阶段使用同版 x86 的装备图像右边距，单独检查无绘制器时的换装。
use crate::{
    character::{StateRequest, equipment::EquipmentRules, state::CharacterState},
    jobs::{mage::MageState, player::PlayerCharacter},
};
use anyhow::{Context, Result};
use dnf_protocol::player::EquippedItem;
use dnf_pvf::{Archive, KeyMaterial, character::Document, equipment::Catalog};

/// 同一个玩家切换普通、特殊、多层和空层武器，直接验证原 Try.ani 的挂接参数。
#[test]
fn battle_mage_poke_weapon_bounds() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let archive = Archive::open(root.join("dnf-client/Script.pvf"), &KeyMaterial::default())?;
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/battle-mage-weapon.json"),
    )?)?;
    let catalog = Catalog::load_runtime(&archive)?;
    let rules = EquipmentRules::load(&archive)?;
    let (_, document) = Document::for_job(&archive, 3)?;
    let mut player = PlayerCharacter::load_job(&archive, 3, [300., 230., 0.], 0, 0, 60, 3)?;
    player.install_skills(&archive, &[[65, 1]])?;
    for row in data["samples"].as_array().context("缺少圆舞棍武器样本")? {
        let id = u32::try_from(row["id"].as_u64().context("缺少武器编号")?)?;
        let expected = i32::try_from(row["right"].as_i64().context("缺少右边距")?)?;
        let worn = EquippedItem {
            slot: 9,
            id,
            additional: 0,
            attribute: 0,
            durability: 1,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        };
        let equipment = rules.collect(&archive, &catalog, 3, &[worn])?;
        assert_eq!(equipment.weapon_id, id);
        player.change_weapon(&archive, &document, equipment.weapon_index()?)?;
        equipment.install_motion_layers(&archive, &catalog, &mut player.runtime.resources)?;
        player.receive_state(&StateRequest {
            state: CharacterState::for_job(MageState::PokeThrow),
            arguments: vec![0],
            priority: 1,
            sent: true,
        })?;
        let layer = player
            .effects
            .animations
            .iter()
            .find(|e| e.attached && e.path.ends_with("/pokethrow/try.ani"))
            .context("缺少圆舞棍试探图形")?;
        assert_eq!(layer.offset, [expected, -41], "武器编号 {id}");
        player.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
    }
    Ok(())
}
