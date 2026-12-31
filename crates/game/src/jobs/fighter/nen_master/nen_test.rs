//! 用当前 PVF、状态入口、装备投影、公共附加和实际 ATK 验证气功师。
use super::*;
use crate::{
    character::{StateRequest, equipment::EquipmentRules, equipment_effects::StatusProjection},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::player::EquippedItem;
use dnf_pvf::{Archive, character::Document, equipment::Catalog};

/// 直接读项目所用的 Citris 脚本，装备与施法不使用替代数值表。
fn pvf() -> Result<Archive> {
    crate::test_archive()
}

/// 创建已登记到房间的气功师，供目标选择、状态切换和物件更新使用。
fn fighter(a: &Archive) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 1, [350., 240., 0.], 0, 0, 60, 1)?;
    p.runtime.network_identity = Some([0x111, 7]);
    p.runtime.controlling = true;
    p.runtime.physics.locally_controlled = true;
    p.install_skills(
        a,
        &[
            [8, 4],
            [29, 1],
            [35, 1],
            [30, 10],
            [31, 1],
            [36, 1],
            [69, 1],
            [79, 1],
            [97, 1],
        ],
    )?;
    Ok(p)
}

/// 一次性安装职业表与转职前技能，然后在同一件布甲上重算精通，确认洗点后没有残留。
#[test]
fn fighter_nen_all_skills_and_cloth_mastery() -> Result<()> {
    let a = pvf()?;
    let mut p = fighter(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let catalog = Catalog::load_runtime(&a)?;
    let coat = EquippedItem {
        slot: 11,
        id: 10003,
        additional: 0,
        attribute: 0,
        durability: 28,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    };
    let mut worn = rules.collect(&a, &catalog, 1, &[coat])?;
    let learned = [
        2u8, 5, 6, 7, 8, 9, 12, 13, 17, 23, 27, 46, 47, 84, 86, 11, 15, 16, 21, 29, 30, 31, 35, 36,
        40, 42, 58, 67, 69, 72, 78, 79, 90, 97,
    ]
    .map(|id| [id, 1]);
    let mut snapshot = |skills: &[[u8; 2]]| -> Result<_> {
        p.install_skills(&a, skills)?;
        for &[id, level] in skills {
            assert_eq!(
                p.runtime.skills.skills[&i32::from(id)].level,
                i32::from(level),
                "skill {id}"
            );
        }
        worn.refresh_mastery(&mut p)?;
        let mut stats = p.runtime.attributes.clone();
        worn.apply(&mut stats)?;
        Ok([
            stats.integer("[magical attack]")?,
            stats.integer("[magical defense]")?,
            stats.integer("[cast speed]")?,
        ])
    };
    let baseline = snapshot(&learned[..33])?;
    let full = snapshot(&learned)?;
    // 5BE160 对上衣取 0.3，等级 5，分别截断 (24+1.2×5)×0.3 与 (10+0.5×5)×0.3。
    assert_eq!(full[0] - baseline[0], 9);
    assert_eq!(full[1] - baseline[1], 3);
    assert!(full[2] > baseline[2]);
    assert_eq!(snapshot(&learned[..33])?, baseline);
    Ok(())
}

/// 用公共接收入口保留准备、选人和出手各阶段。
fn enter(p: &mut PlayerCharacter, state: CharacterState, arguments: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: arguments.into(),
        priority: 1,
        sent: true,
    })?;
    Ok(())
}

/// 组装原版准备段和可选的方向选择，释放时目标已离场则拒绝。
fn personal(p: &mut PlayerCharacter, id: i32, target: Option<i32>) -> Result<()> {
    let s = &p.runtime.skills.skills[&id];
    let args = [
        0,
        0,
        id,
        500,
        s.static_data(0, None),
        2,
        4,
        4,
        1000,
        1000,
        s.static_data(1, None) / 2,
    ];
    enter(p, CharacterState::Casting, &args)?;
    if let Some(seat) = target {
        enter(p, CharacterState::Casting, &[2])?;
        assert!(p.runtime.personal_cast().is_some());
        enter(p, CharacterState::Casting, &[1, seat])?;
    } else {
        enter(p, CharacterState::Casting, &[1])?;
    }
    enter(p, CharacterState::Standing, &[])
}

/// 不同武器面板分别计算光之兵刃，检查 5B7D80 的武器适用标志、延迟和驱散。
#[test]
fn fighter_nen_weapon_enchantment_and_passives() -> Result<()> {
    let a = pvf()?;
    let rules = EquipmentRules::load(&a)?;
    let catalog = Catalog::load_runtime(&a)?;
    let (_, chr) = Document::for_job(&a, 1)?;
    let mut p = fighter(&a)?;
    let base = p.runtime.attributes.clone();
    personal(&mut p, 30, None)?;
    for (id, kind) in [
        (0, 0),
        (29001, 0),
        (29300, 1),
        (29600, 2),
        (29900, 5),
        (0, 0),
    ] {
        let weapon = EquippedItem {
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
        let mut b = rules.collect(
            &a,
            &catalog,
            1,
            if id == 0 {
                &[]
            } else {
                std::slice::from_ref(&weapon)
            },
        )?;
        b.install_modifiers(&mut p.skill_environment.modifier);
        b.refresh_mastery(&mut p)?;
        let mut stats = base.clone();
        b.apply(&mut stats)?;
        p.change_weapon(&a, &chr, b.weapon_index()?)?;
        b.install_attacks(&mut p.runtime.resources);
        b.install_wear(&mut p.runtime, &chr)?;
        p.apply_growth_attributes(stats.clone())?;
        assert_eq!(p.getWeaponSubType(), kind);
        let old = stats.weapon_attack;
        StatusProjection::default().sync(
            &mut stats,
            p.runtime.common_skills.changes().cloned().collect(),
        )?;
        assert!((stats.weapon_attack[0].multiplier - old[0].multiplier - 0.4).abs() < 0.00001);
        assert_eq!(stats.weapon_attack[1].integer(), old[1].integer());
        let r = &mut p.runtime;
        assert_eq!(r.resources.enchantments.len(), 1);
        let effect = r.resources.enchantments[0];
        assert!(!effect.active(0));
        assert!(effect.active(100));
        assert!(!effect.active(120000));
        let mut atk = crate::attack::AttackInfo::default();
        atk.weapon_damage_apply = false;
        effect.install(&mut atk, 100);
        assert!(!atk.elemental_properties.contains(&3));
        atk.weapon_damage_apply = true;
        effect.install(&mut atk, 100);
        assert!(atk.elemental_properties.contains(&3));
        if id == 0 {
            for (tag, diff) in [
                ("[light resistance]", 20),
                ("[dark resistance]", -10),
                ("[blind resistance]", 50),
            ] {
                assert_eq!(stats.integer(tag)? - base.integer(tag)?, diff, "{tag}");
            }
        }
    }
    personal(&mut p, 30, None)?;
    let r = &mut p.runtime;
    assert_eq!(r.resources.enchantments.len(), 1);
    assert!(
        r.common_skills
            .remove_one_dispellable(&mut r.resources.enchantments)
    );
    assert!(r.resources.enchantments.is_empty());
    assert!(!r.common_skills.changes().any(|c| c.kind == 4));
    // 30 的武器附魔和 36 附在光抗上的魔防均随全量驱散在同一帧退出。
    personal(&mut p, 30, None)?;
    personal(&mut p, 36, None)?;
    let rows = p.runtime.status_changes(0)
        .map(|(c, left, source)| (c.kind, left, source))
        .collect::<Vec<_>>();
    assert_eq!(rows, [(32, Some(60000), Some(36))]);
    p.disenchant()?;
    assert!(p.runtime.resources.enchantments.is_empty());
    assert_eq!(p.runtime.status_changes(0).count(), 0);
    assert!(p.runtime.common_skills.changes().all(|c| !matches!(c.kind, 4 | 23 | 32)));
    Ok(())
}

/// 队员身上的方向施放、类别覆盖、公共加速与到期；同编号的其他职业技能不被取消。
#[test]
fn fighter_nen_party_personal_selection_and_expiry() -> Result<()> {
    let a = pvf()?;
    let mut caster = fighter(&a)?;
    let mut target = PlayerCharacter::load_job(&a, 0, [400., 240., 0.], 0, 0, 60, 0)?;
    let id = [0x111, 8];
    target.runtime.network_identity = Some(id);
    caster.runtime.set_party_targets([
        ([0x111, 7], caster.runtime.position()),
        (id, target.runtime.position()),
    ]);
    target
        .runtime
        .common_skills
        .timed_changes(30, 0, 60000, vec![]);
    for skill in [36, 31, 30, 31] {
        personal(&mut caster, skill, Some(8))?;
        let effect = caster.runtime.take_party_effect().unwrap();
        assert_eq!(effect.target, id);
        assert!(target.runtime.apply_party_effect(effect, 0));
    }
    assert!(caster.runtime.resources.enchantments.is_empty());
    assert_eq!(target.runtime.resources.enchantments.len(), 1);
    let mut stats = target.runtime.attributes.clone();
    let base = stats.clone();
    let changes = target
        .runtime
        .common_skills
        .changes()
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(changes.len(), 6);
    // 6F759C 的魔防和 6F7763 的三行可以登记。光抗与武器附魔有自己的虚表。
    assert_eq!(
        target.runtime.common_skills.status_changes(0)
            .map(|(row, _, source)| (row.kind, source))
            .collect::<Vec<_>>(),
        [(32, None), (10, None), (30, None), (12, None)]
    );
    StatusProjection::default().sync(&mut stats, changes)?;
    assert_eq!(
        stats.integer("[light resistance]")? - base.integer("[light resistance]")?,
        3
    );
    assert_eq!(
        stats.equipment_defense[1].integer() - base.equipment_defense[1].integer(),
        900
    );
    assert!(
        (stats.attack_hit_pause_attribute - base.attack_hit_pause_attribute - 0.02).abs() < 0.0001
    );
    for name in ["[cast speed]", "[attack speed]"] {
        assert!(stats.action_speed(name)? > base.action_speed(name)?);
    }
    target.update(100, &Default::default(), None)?;
    assert!(
        target
            .runtime
            .common_skills
            .visuals()
            .any(|v| v.path.ends_with("lightweapon.ani"))
    );
    target.leave_room_objects(110)?;
    assert!(target.runtime.common_skills.active(30));
    target.update(60001, &Default::default(), None)?;
    assert_eq!(target.runtime.resources.enchantments.len(), 1);
    assert_eq!(target.runtime.common_skills.changes().count(), 4);
    assert_eq!(target.runtime.common_skills.status_changes(60001).count(), 3);
    target.update(120001, &Default::default(), None)?;
    assert_eq!(target.runtime.common_skills.changes().count(), 0);
    assert!(target.runtime.resources.enchantments.is_empty());
    caster.runtime.set_party_targets([(id, [600, 240, 0])]);
    assert!(personal(&mut caster, 36, Some(8)).is_err());
    assert!(caster.runtime.take_party_effect().is_none());
    Ok(())
}

/// 1A 同队名单一次生效，减伤在直接扣血之前按有符号整数乘除；到期与重复包不再减伤。
#[test]
fn fighter_nen_tiger_notification_damage_and_expiry() -> Result<()> {
    let a = pvf()?;
    let mut caster = fighter(&a)?;
    let mut receiver = fighter(&a)?;
    receiver.runtime.controlling = false;
    receiver.runtime.physics.locally_controlled = false;
    caster.profession.fighter_mut().unwrap().begin_tiger(&mut caster.runtime, &mut caster.skill_environment.modifier, &caster.objects)?;
    receiver.profession.fighter_mut().unwrap().begin_tiger(&mut receiver.runtime, &mut receiver.skill_environment.modifier, &receiver.objects)?;
    let packet = caster.runtime.common_skills.area_packet.take().unwrap();
    let mut duplicate = packet.clone();
    duplicate.targets.push(packet.identity);
    assert!(!receiver.receive_skill_targets(duplicate)?);
    assert!(receiver.receive_skill_targets(packet.clone())?);
    assert!(!receiver.receive_skill_targets(packet)?);
    for p in [&mut caster, &mut receiver] {
        assert_eq!(p.runtime.common_skills.adjust_damage(101), 91);
        assert_eq!(p.runtime.common_skills.adjust_damage(9), 9);
        assert!(
            p.runtime
                .common_skills
                .changes()
                .any(|c| c.kind == 11 && c.percent && c.value == 2.)
        );
        p.update(30000, &Default::default(), None)?;
        assert_eq!(p.runtime.common_skills.adjust_damage(101), 101);
    }
    Ok(())
}

/// 对照 56450C 读取的场景四覆盖列，避免用地下城倍率、持续时间或物件伤害覆盖决斗场。
#[test]
fn fighter_nen_dungeon_and_arena_tables() -> Result<()> {
    let a = pvf()?;
    let table = std::sync::Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for (arena, bonus, duration, tiger, explosion) in [
        (false, 40., 120000, 30000, 438),
        (true, 30., 20000, 20000, 151),
    ] {
        let mut p = fighter(&a)?;
        if arena {
            p.install_pvp_skills(&a, &table, &[])?;
        }
        personal(&mut p, 30, None)?;
        personal(&mut p, 31, None)?;
        p.profession.fighter_mut().unwrap().begin_tiger(&mut p.runtime, &mut p.skill_environment.modifier, &p.objects)?;
        let c = &p.runtime.common_skills;
        assert!(
            c.timed_statuses(0)
                .any(|(id, d, changes)| id == 30 && d == duration && changes[0].value == bonus)
        );
        assert!(
            c.timed_statuses(0)
                .any(|(id, d, _)| id == 31 && d == duration)
        );
        assert!(c.timed_statuses(0).any(|(id, d, _)| id == 79 && d == tiger));
        let registered = c.status_changes(0).map(|(_, _, skill)| skill).collect::<Vec<_>>();
        assert_eq!(registered, [Some(31); 3]);
        assert_eq!(
            p.runtime.skills.skills[&69].level_data(0, 1, None),
            explosion
        );
    }
    Ok(())
}
