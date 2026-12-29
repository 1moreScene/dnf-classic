//! 直接从召唤的真实攻击槽和 ANI 切换，避免只验证配置。
use super::summoner_monsters::install;
use super::*;
use crate::character::equipment_effects::AuraActor;

/// 放到原动画触发帧，重复推进同一动作不得重入。
fn trigger(p: &PlayerCharacter, m: &mut Monster, slot: usize, now: i32, frame: i32) -> Result<()> {
    m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), now)?;
    if frame > 0 {
        m.animation.seek_to_frame(frame, now)?;
        m.animation.advance(now)?;
        assert_eq!(m.animation.frame, Some(frame as usize));
    }
    m.advance_contract_support(now, p, &[]);
    m.advance_contract_support(now, p, &[]);
    Ok(())
}

/// 811330 恢复、异常抗性、分担当次伤害、过期与解除。超出范围时旧受体不能继续减伤。
#[test]
fn summoner_contract_deal_and_restore() -> Result<()> {
    let (pvf, room, mut b, party) = placement_fixture(7106, 0, 60)?;
    b.install_control(11, Some(party), 0);
    let mut p = super::summoner::actor(&pvf, &[[44, 15]], false)?;
    install(&pvf, &room, &mut b, &p, 44)?;
    let m = &mut b.monsters[1];
    trigger(&p, m, 2, 1, 3)?;
    assert!(m.sync.delayed.is_empty());
    m.switch(State::Waiting, 2)?;
    m.advance_contract_support(2, &p, &[]);
    assert!(m.sync.delayed.is_empty());
    trigger(&p, m, 2, 3, 4)?;
    assert_eq!(m.sync.delayed.len(), 1);
    let hp = m.max_hp() / 2;
    m.hp = hp;
    m.advance_resources(503, true)?;
    assert_eq!(m.hp, hp + (m.max_hp() as f32 * (5f32 * 0.01)) as i32);
    trigger(&p, m, 4, 504, 4)?;
    // 5B0A9E 先存单精度倍率，getter 最后以扩展精度相乘并向零截断。
    assert_eq!(
        m.equipment_value(26, 100),
        (100. * f64::from(1.3_f32)) as i32
    );
    // 出生后换装，33655 改变 44 的当前技能等级，原冷却初始化值不得替代保护发动时的 L11。
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let rules = crate::character::equipment::EquipmentRules::load(&pvf)?;
    let weapon = dnf_protocol::player::EquippedItem {
        slot: 9,
        id: 33655,
        additional: 0,
        attribute: 0,
        durability: 1,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    };
    let bns = rules.collect(&pvf, &catalog, 3, &[weapon])?;
    bns.install_modifiers(&mut p.skill_environment.modifier);
    p.install_skills_with_equipment(&pvf, &[[44, 15]], &bns.common.skills)?;
    assert_eq!(p.runtime.skills.skills[&44].level, 16);
    trigger(&p, m, 3, 505, 4)?;
    let hp = m.hp;
    let percent = p.runtime.skills.skills[&44].level_data(11, 16, None);
    let share = 101 * percent / 100;
    let attack = AttackInfo::from_script(b"[damage reaction] `[none]`")?;
    b.install_native_targets(&mut p, &[])?;
    b.advance_damage_deals(&mut p, 505)?;
    assert_eq!(p.runtime.apply_hit_damage_value(&attack, 101)?, 101 - share);
    b.advance_damage_deals(&mut p, 506)?;
    assert_eq!(b.monsters[1].hp, hp - share);
    assert_eq!(
        b.monsters[1]
            .reaction
            .runtime
            .adjust_damage(101, std::iter::empty()),
        101
    );
    b.monsters[1].set_attack_position([900, 230, 0]);
    b.install_native_targets(&mut p, &[])?;
    b.advance_damage_deals(&mut p, 1004)?;
    assert_eq!(p.runtime.apply_hit_damage_value(&attack, 101)?, 101 - share);
    b.advance_damage_deals(&mut p, 1005)?;
    assert_eq!(p.runtime.apply_hit_damage_value(&attack, 101)?, 101);
    assert_eq!(b.monsters[1].hp, hp - 2 * share);
    b.monsters[1].set_attack_position([321, 230, 0]);
    b.install_native_targets(&mut p, &[])?;
    b.advance_damage_deals(&mut p, 1505)?;
    assert_eq!(p.runtime.apply_hit_damage_value(&attack, 101)?, 101 - share);
    b.advance_damage_deals(&mut p, 10505)?;
    assert_eq!(p.runtime.apply_hit_damage_value(&attack, 101)?, 101);
    Ok(())
}

/// 813350、83BD40、7F4620 挑衅目标、原属性组、路易丝替换以及 CNSpirit 限制。
#[test]
fn summoner_contract_aura_and_provocation() -> Result<()> {
    let (pvf, room, mut b, party) = placement_fixture(7106, 0, 60)?;
    b.install_control(11, Some(party), 0);
    let mut p = super::summoner::actor(&pvf, &[[44, 15], [46, 15], [47, 10], [21, 1]], false)?;
    for id in [44, 46, 47, 21] {
        install(&pvf, &room, &mut b, &p, id)?;
    }
    b.monsters[0].set_attack_position([351, 230, 0]);
    trigger(&p, &mut b.monsters[1], 5, 0, 0)?;
    b.install_native_targets(&mut p, &[])?;
    b.advance_doll_auras(&mut p, &[], &room.collision, 0)?;
    assert_eq!(
        b.monsters[0].control.target,
        Some(crate::action::Key::Monster(b.monsters[1].identity()))
    );
    assert_eq!(b.monsters[0].native_ai_mode.mode, 9);
    b.advance_doll_auras(&mut p, &[], &room.collision, 10000)?;
    assert_eq!(b.monsters[0].sight, Some(1));
    let mut actors = b
        .monsters
        .iter()
        .map(|m| AuraActor {
            identity: m.identity(),
            team: m.team(),
            position: m.position(),
            excluded: false,
        })
        .collect::<Vec<_>>();
    actors.push(AuraActor {
        identity: [0x111, 11],
        team: 0,
        position: [321, 230, 0],
        excluded: false,
    });
    trigger(&p, &mut b.monsters[1], 6, 10001, 4)?;
    trigger(&p, &mut b.monsters[2], 4, 10001, 3)?;
    trigger(&p, &mut b.monsters[3], 3, 10001, 0)?;
    let out = b.object_aura_changes(10001, &actors, std::iter::once(&mut p));
    let actor = p.runtime.network_identity;
    let icons = b.aura_status_changes(actor, 10001).map(|(c, ms)| (c.kind, ms)).collect::<Vec<_>>();
    assert_eq!(icons.iter().map(|row| row.0).collect::<Vec<_>>(), [5, 1]);
    assert!(icons.iter().all(|row| row.1 > 0));
    assert!(b.aura_status_changes(Some(actors[4].identity), 10001).next().is_none());
    assert_eq!(b.aura_status_changes(actor, 10002).next().unwrap().1, icons[0].1 - 1);
    assert!(out.iter().all(|(id, _)| *id != actors[0].identity));
    for i in [1, 2, 3, 4, 5] {
        let values = out
            .iter()
            .filter_map(|(id, c)| {
                (*id == actors[i].identity).then_some((c.kind, c.percent, c.value))
            })
            .collect::<Vec<_>>();
        assert_eq!(values[..2], [(5, true, 50.), (1, false, 100.)]);
        if i == 4 {
            assert_eq!(
                values[2..],
                [
                    (0, true, 15.),
                    (3, true, 15.),
                    (10, true, 10.),
                    (11, true, 10.)
                ]
            );
        } else {
            assert_eq!(values.len(), 2);
        }
    }
    assert_eq!(b.monsters[3].contract_layers().count(), 1);
    trigger(&p, &mut b.monsters[2], 5, 11001, 3)?;
    let out = b.object_aura_changes(11001, &actors, std::iter::once(&mut p));
    assert_eq!(b.aura_status_changes(actor, 11001).map(|(c, _)| c.kind).collect::<Vec<_>>(), [5, 29]);
    assert!(out.iter().all(|(_, c)| c.kind != 1));
    assert_eq!(
        out.iter()
            .filter(|(_, c)| c.kind == 29 && !c.percent && c.value == 10.)
            .count(),
        5
    );
    let out = b.object_aura_changes(40001, &actors, std::iter::once(&mut p));
    assert!(b.aura_status_changes(actor, 40001).next().is_none());
    assert!(out.is_empty());
    assert_eq!(b.monsters[3].contract_layers().count(), 0);
    Ok(())
}

/// 4C5DB0 附加的先后决定来源分担值。重复扫描不重排，过门不能继续向旧编号提交 HP。
#[test]
fn summoner_contract_damage_order_and_room() -> Result<()> {
    let (pvf, room, mut b, party) = placement_fixture(7106, 0, 60)?;
    b.install_control(11, Some(party), 0);
    let mut p = super::summoner::actor(&pvf, &[[44, 15], [21, 1]], false)?;
    install(&pvf, &room, &mut b, &p, 44)?;
    install(&pvf, &room, &mut b, &p, 21)?;
    trigger(&p, &mut b.monsters[1], 3, 100, 4)?;
    b.install_native_targets(&mut p, &[])?;
    let early = crate::character::appendage_order();
    b.advance_damage_deals(&mut p, 100)?;
    let late = crate::character::appendage_order();
    b.advance_damage_deals(&mut p, 600)?;
    let percent = p.runtime.skills.skills[&44].level_data(11, 15, None);
    let reduce = crate::jobs::common::reduce_damage;
    let hp = b.monsters[1].hp;
    assert_eq!(
        b.monsters[2]
            .reaction
            .runtime
            .adjust_damage(101, [(early, 10)].into_iter()),
        reduce(91, percent)
    );
    b.advance_damage_deals(&mut p, 601)?;
    assert_eq!(b.monsters[1].hp, hp - 91 * percent / 100);
    assert_eq!(
        b.monsters[2]
            .reaction
            .runtime
            .adjust_damage(101, [(late, 10)].into_iter()),
        reduce(reduce(101, percent), 10)
    );
    b.advance_damage_deals(&mut p, 602)?;
    assert_eq!(
        b.monsters[1].hp,
        hp - 91 * percent / 100 - 101 * percent / 100
    );
    b.monsters[1].transfer_contract_support();
    assert_eq!(p.runtime.damage.adjust_damage(101, std::iter::empty()), 101);
    assert_eq!(
        b.monsters[2]
            .reaction
            .runtime
            .adjust_damage(101, std::iter::empty()),
        101
    );
    b.advance_damage_deals(&mut p, 603)?;
    assert_eq!(
        p.runtime.damage.adjust_damage(101, std::iter::empty()),
        reduce(101, percent)
    );
    b.monsters[1].set_master(Some(22), 604);
    b.advance_damage_deals(&mut p, 604)?;
    assert_eq!(
        b.monsters[1].hp,
        hp - 91 * percent / 100 - 101 * percent / 100
    );
    Ok(())
}

/// 33955 同时增加 46、47 的等级。装入真实技能表，不直接改写等级字段。
pub(super) fn swap_staff(pvf: &Archive, p: &mut PlayerCharacter, levels: &[[u8; 2]]) -> Result<()> {
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(pvf)?;
    let rules = crate::character::equipment::EquipmentRules::load(pvf)?;
    let item = dnf_protocol::player::EquippedItem {
        slot: 9,
        id: 33955,
        additional: 0,
        attribute: 0,
        durability: 1,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    };
    let bonuses = rules.collect(pvf, &catalog, 3, &[item])?;
    bonuses.install_modifiers(&mut p.skill_environment.modifier);
    p.install_skills_with_equipment(pvf, levels, &bonuses.common.skills)
}

/// 83BEBA 的普通列和 7F4039 的伤害列在发射时更新，MOB 已初始化的计时器不得变化。
#[test]
fn summoner_contract_warning_re_read() -> Result<()> {
    let (pvf, room, mut b, party) = placement_fixture(7106, 0, 60)?;
    b.install_control(11, Some(party), 0);
    let levels = [[46, 10], [47, 10]];
    let mut p = super::summoner::actor(&pvf, &levels, false)?;
    for id in [46, 47] {
        install(&pvf, &room, &mut b, &p, id)?;
    }
    let before = [
        b.monsters[1].contract_warning_data(30554),
        b.monsters[2].contract_warning_data(30498),
    ];
    swap_staff(&pvf, &mut p, &levels)?;
    for (i, skill, obj, col) in [(1, 46, 30554, 10), (2, 47, 30498, 11)] {
        let m = &mut b.monsters[i];
        let clock = m.data.skills[0].cooltime;
        m.refresh_contract_attack(std::iter::once(&p));
        let row = &p.runtime.skills.skills[&skill];
        assert_eq!(row.level, 11);
        let data = m.contract_warning_data(obj).unwrap();
        assert_ne!(Some(&data), before[i - 1].as_ref());
        if skill == 46 {
            assert_eq!(data, (row.level_data(col, 11, None) as u16).to_le_bytes());
        } else {
            assert_eq!(
                &data[..4],
                &((row.attack_percent(col, None) - 100) as f32).to_le_bytes()
            );
            assert_eq!(data[4], 0);
        }
        assert_eq!(clock, m.data.skills[0].cooltime);
    }
    Ok(())
}
