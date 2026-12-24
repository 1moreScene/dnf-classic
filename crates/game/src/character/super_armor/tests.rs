//! 原 CNSuperArmor 完整列表输出与实际角色消费者，不以本模块实现构造期待。
use super::*;
use crate::character::{
    StateRequest,
    equipment_effects::{EquipmentEffects, StatusProjection},
    state::CharacterState,
};

/// 从本地原版脚本读取技能和装备定义。
fn archive() -> Result<Archive> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Archive::open(
        root.join("dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )
}

/// 使用正式 PVF 装入真实角色与公共 GraphicSource，保留有效网络身份和独立粒子容器。
fn actor() -> Result<(Archive, PlayerCharacter)> {
    let pvf = archive()?;
    let mut p = PlayerCharacter::load_job(&pvf, 1, [300., 200., 0.], 0, 0, 60, 2)?;
    p.runtime.network_identity = Some([0x111, 10000]);
    p.particles.quality = 2;
    Ok((pvf, p))
}

/// 七组原类别、期限与替换情形逐帧对照完整原管理器，死亡回调另有一组原裸 ret 证据。
#[test]
fn noirpera_fighter_super_armor_public_lifecycle() -> Result<()> {
    let (_, mut p) = actor()?;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/super-armor-lifecycle.json"),
    )?)?;
    let rows = evidence["scenarios"]
        .as_array()
        .context("missing native CNSuperArmor scenarios")?;
    assert_eq!(rows.len(), 8);
    for row in rows.iter().take(4) {
        let (_, mut p) = actor()?;
        for (index, category) in [0, 3].into_iter().enumerate() {
            p.runtime.common_skills.super_armor.attach(
                Some(index as i32),
                category,
                usize::from(category == 3),
                true,
                0,
                row["durations"][index].as_i64().unwrap() as i32,
                vec![],
            );
        }
        p.flush_super_armor()?;
        for sample in row["states"].as_array().unwrap() {
            let now = sample["now"].as_i64().unwrap() as i32;
            p.runtime.resources.now_ms = now;
            p.advance_super_armor_at(now)?;
            assert_eq!(
                p.runtime.common_skills.super_armor.enabled,
                sample["armored"].as_bool().unwrap(),
                "{row} {sample}"
            );
            let expected = sample["instances"]
                .as_array()
                .unwrap()
                .iter()
                .map(|id| {
                    row["objects"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .position(|v| v == id)
                        .unwrap() as i32
                })
                .collect::<Vec<_>>();
            assert_eq!(
                p.runtime
                    .common_skills
                    .super_armor
                    .active
                    .iter()
                    .map(|a| a.cached.unwrap())
                    .collect::<Vec<_>>(),
                expected
            );
        }
    }
    // 同类替换必须执行解除，装备类别零继续有效，下一帧重新声明覆盖。
    let a = &mut p.runtime.common_skills.super_armor;
    a.clear();
    a.attach(Some(0), 0, 0, false, 10, 1000, vec![]);
    a.attach(Some(1), 3, 1, true, 10, 2000, vec![]);
    p.advance_super_armor_at(11)?;
    p.runtime
        .common_skills
        .super_armor
        .attach(Some(2), 3, 1, true, 100, 3000, vec![]);
    p.flush_super_armor()?;
    assert!(!p.runtime.common_skills.super_armor.enabled);
    assert!(!p.runtime.common_skills.super_armor.active(1));
    assert!(p.runtime.common_skills.super_armor.active(0));
    p.advance_super_armor_at(101)?;
    assert!(p.runtime.common_skills.super_armor.enabled);
    let allocation = (&*p.runtime.common_skills.super_armor.active[1]) as *const CNSuperArmor;
    p.runtime
        .common_skills
        .super_armor
        .attach(Some(2), 3, 1, true, 102, 3000, vec![]);
    assert_eq!(
        (&*p.runtime.common_skills.super_armor.active[1]) as *const CNSuperArmor,
        allocation
    );
    p.disenchant()?;
    assert!(p.runtime.common_skills.super_armor.active(0));
    assert!(!p.runtime.common_skills.super_armor.active(2));
    // 原死亡 +40 不移除 CNSuperArmor；普通死亡状态实际进入后仍用原截止时间。
    p.runtime.resources.now_ms = 102;
    p.runtime.hp.dead = true;
    p.runtime.hp.value = 0;
    p.receive_state(&StateRequest {
        state: CharacterState::Dead,
        arguments: vec![0],
        priority: 3,
        sent: false,
    })?;
    p.update(103, &Default::default(), None)?;
    assert!(p.runtime.common_skills.super_armor.active(0));
    p.update(1010, &Default::default(), None)?;
    assert!(!p.runtime.common_skills.super_armor.active(0));
    Ok(())
}

/// 两个真实装备激活按独立实例到期，较短来源结束执行原解除，下一次更新重申剩余来源。
#[test]
fn noirpera_fighter_super_armor_equipment_sources() -> Result<()> {
    let (pvf, mut p) = actor()?;
    let mut effects = EquipmentEffects::default();
    effects.buffs.apply("superarmor", 0, 100);
    effects.buffs.apply("superarmor", 0, 200);
    effects.buffs.sync(&mut p, &pvf, 0)?;
    assert_eq!(p.runtime.common_skills.super_armor.active.len(), 2);
    assert!(p.runtime.resources.motions.object_damage_type() == Some(1));
    effects.buffs.sync(&mut p, &pvf, 100)?;
    assert_eq!(p.runtime.common_skills.super_armor.active.len(), 1);
    assert_eq!(p.runtime.resources.motions.object_damage_type(), None);
    effects.buffs.sync(&mut p, &pvf, 100)?;
    assert_eq!(p.runtime.resources.motions.object_damage_type(), None);
    effects.buffs.sync(&mut p, &pvf, 101)?;
    assert_eq!(p.runtime.resources.motions.object_damage_type(), Some(1));
    effects.buffs.sync(&mut p, &pvf, 200)?;
    assert_eq!(p.runtime.resources.motions.object_damage_type(), None);
    Ok(())
}

/// 原二十级技能参数经真实公共施法回调安装，属性投影与到期撤销独立验证。
#[test]
fn noirpera_fighter_super_armor_native_skill() -> Result<()> {
    let (pvf, mut p) = actor()?;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/fighter-armor.json"),
    )?)?;
    let base = p.runtime.attributes.clone();
    let mut now = 0;
    for row in evidence["skills"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["mode"] == "dungeon")
    {
        let level = row["level"].as_u64().unwrap() as u8;
        p.install_skills(&pvf, &[[20, level]])?;
        p.runtime.resources.outputs.clear();
        p.runtime.resources.now_ms = now;
        p.receive_state(&StateRequest {
            state: CharacterState::Buff,
            arguments: vec![20],
            priority: 1,
            sent: false,
        })?;
        assert!(!p.runtime.common_skills.active(20));
        while p.runtime.action.state == CharacterState::Buff {
            now += 10;
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
        }
        assert!(p.runtime.common_skills.active(20));
        let sounds = p
            .runtime
            .resources
            .outputs
            .iter()
            .filter_map(|o| match o {
                crate::character::runtime_resources::ActionOutput::SoundResource(tag) => {
                    Some(tag.as_str())
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(
            sounds
                .windows(3)
                .any(|s| s == ["SUPERARMOR", "FT_SUPERARMOR", "BUFF_SUPERARMOR"])
        );
        // 图标参数为零，不能投递公共 BuffStartIcon 的三层动画。
        assert_eq!(p.runtime.common_skills.visuals().count(), 0);
        let changes = p
            .runtime
            .common_skills
            .changes()
            .cloned()
            .collect::<Vec<_>>();
        let mut attributes = base.clone();
        let mut projection = StatusProjection::default();
        projection.sync(&mut attributes, changes)?;
        assert_eq!(
            attributes.get("[physical defense]")?.base - base.get("[physical defense]")?.base,
            row["vitality"].as_i64().unwrap() as i32
        );
        assert_eq!(
            attributes.equipment_defense[0].base - base.equipment_defense[0].base,
            row["defense"].as_i64().unwrap() as i32
        );
        assert_eq!(
            attributes.get("[move speed]")?.multiplier,
            row["movement"].as_f64().unwrap() as f32
        );
        p.update(now + 1, &Default::default(), None)?;
        assert_eq!(p.runtime.resources.motions.object_damage_type(), Some(1));
        let end = now + row["duration"].as_i64().unwrap() as i32;
        p.update(end - 1, &Default::default(), None)?;
        assert!(p.runtime.common_skills.active(20));
        p.update(end, &Default::default(), None)?;
        assert!(!p.runtime.common_skills.active(20));
        assert_eq!(p.runtime.resources.motions.object_damage_type(), None);
        projection.sync(
            &mut attributes,
            p.runtime.common_skills.changes().cloned().collect(),
        )?;
        assert_eq!(
            attributes.equipment_defense[0].base,
            base.equipment_defense[0].base
        );
        now = end + 1;
    }
    Ok(())
}

/// 原逐点脉冲与十二种解除门进入实际 MotionPlayer/ParticleScene，不仅对比管理器内部布尔值。
#[test]
fn noirpera_fighter_super_armor_native_feedback() -> Result<()> {
    let (_, mut p) = actor()?;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/fighter-armor.json"),
    )?)?;
    p.runtime.common_skills.super_armor.equipment(0, 1000);
    p.flush_super_armor()?;
    for sample in evidence["pulses"][0]["samples"].as_array().unwrap() {
        let now = sample["now"].as_i64().unwrap() as i32;
        p.runtime.resources.now_ms = now;
        p.advance_super_armor_at(now)?;
        assert_eq!(
            p.runtime.resources.motions.appendage_armor_scale(),
            (sample["scale"].as_f64().unwrap() as f32 - 1.).max(0.),
            "{sample}"
        );
    }
    let mut now = 1000;
    for quality in [0, 1, 2] {
        for dead in [false, true] {
            for flag in [false, true] {
                p.runtime.common_skills.super_armor.clear();
                p.particles = Default::default();
                p.particles.quality = quality;
                p.runtime.hp.dead = dead;
                p.runtime.native_2c7e = flag;
                p.runtime.common_skills.super_armor.equipment(now, 1);
                p.runtime.resources.now_ms = now;
                p.advance_super_armor_at(now)?;
                p.runtime.resources.now_ms = now + 1;
                p.advance_super_armor_at(now + 1)?;
                assert_eq!(
                    !p.particles.particles.is_empty(),
                    quality != 2 && !dead && !flag,
                    "{quality} {dead} {flag}"
                );
                now += 100;
            }
        }
    }
    // 世界已注销的新副本清理不能在下一房间补发旧实例的解除粒子。
    p.runtime.hp.dead = false;
    p.runtime.native_2c7e = false;
    p.particles = Default::default();
    p.runtime.common_skills.super_armor.equipment(now, 1000);
    p.runtime.resources.now_ms = now;
    p.advance_super_armor_at(now)?;
    p.runtime.clear_object_effects()?;
    p.flush_super_armor()?;
    assert!(p.particles.particles.is_empty());
    assert_eq!(p.runtime.resources.motions.object_damage_type(), None);
    Ok(())
}

/// 4E7290 三种原基类均有空死亡回调；实际施法后进入死亡状态，仍在原期限才解除。
#[test]
fn noirpera_fighter_common_appendage_death() -> Result<()> {
    for id in [175, 176, 180] {
        let (pvf, mut p) = actor()?;
        p.install_skills(&pvf, &[[id, 1]])?;
        p.receive_state(&StateRequest {
            state: CharacterState::Buff,
            arguments: vec![id.into()],
            priority: 1,
            sent: false,
        })?;
        let mut now = 0;
        while p.runtime.action.state == CharacterState::Buff {
            now += 10;
            assert!(now < 5000, "common Buff did not finish");
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
        }
        assert!(p.runtime.common_skills.active(id.into()));
        let skill = &p.runtime.skills.skills[&i32::from(id)];
        let column = if id == 180 { 1 } else { 0 };
        let duration = skill.level_data(column, skill.level, Some(&mut p.skill_environment));
        let end = now + duration;
        p.runtime.hp.dead = true;
        p.runtime.hp.value = 0;
        p.receive_state(&StateRequest {
            state: CharacterState::Dead,
            arguments: vec![0],
            priority: 3,
            sent: false,
        })?;
        p.update(now + 1, &Default::default(), None)?;
        assert!(
            p.runtime.common_skills.active(id.into()),
            "empty +40 removed {id}"
        );
        p.update(end - 1, &Default::default(), None)?;
        assert!(p.runtime.common_skills.active(id.into()));
        p.update(end, &Default::default(), None)?;
        assert!(!p.runtime.common_skills.active(id.into()));
    }
    Ok(())
}

/// 578EA0 以挂接年龄检查原期限。晚同步不能使到期霸体永久存在，也不能把原零期限改成负值。
#[test]
fn equipment_armor_delayed_sync() -> Result<()> {
    let pvf = archive()?;
    let mut player = PlayerCharacter::load_job(&pvf, 0, [300., 200., 0.], 0, 0, 60, 1)?;
    player.particles.quality = 2;
    let mut effects = EquipmentEffects::default();
    let buff = dnf_pvf::equipment::EquipmentEffect::Buff("superarmor".into());
    effects.apply_change(&buff, 100, 5);
    effects.buffs.sync(&mut player, &pvf, 105)?;
    assert!(player.runtime.common_skills.super_armor.active.is_empty());
    assert!(!player.runtime.shows_super_armor());

    effects.apply_change(&buff, 100, 110);
    effects.buffs.sync(&mut player, &pvf, 150)?;
    assert!(player.runtime.shows_super_armor());
    player.runtime.leave_room_objects(160)?;
    effects.buffs.sync(&mut player, &pvf, 209)?;
    assert!(player.runtime.shows_super_armor());
    effects.buffs.sync(&mut player, &pvf, 210)?;
    assert!(!player.runtime.shows_super_armor());

    effects.apply_change(&buff, 0, 220);
    effects.buffs.sync(&mut player, &pvf, 230)?;
    effects.buffs.sync(&mut player, &pvf, 5000)?;
    assert!(player.runtime.shows_super_armor());
    Ok(())
}
