//! 以真实 PVF、快捷键、技能使用和状态通知复核转职增益。
use super::*;
use crate::{
    character::{
        StateRequest, equipment_effects::StatusProjection, movement::MovementDirection,
        state::CharacterState as State,
    },
    collision::CollisionBox,
    combat::character_hit::{DefenseHit, HitCharacter},
    jobs::{player::PlayerCharacter, swordman::state::SwordmanState},
};
use dnf_protocol::peer::ObjectMessage;
use dnf_pvf::{Archive, KeyMaterial};
use std::collections::BTreeSet;

/// 转职被动走装备与技能的整套重算。验证卸下、重新安装、条件加成和未学技能。
#[test]
fn spirit_wave_passives() -> Result<()> {
    use crate::character::equipment::EquipmentBonuses;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], 1, 0, 60, 2)?;
    let base = p.runtime.attributes.clone();
    let mut mastery = EquipmentBonuses::default();
    for (id, levels) in [
        (29, &[[29, 1], [35, 1], [5, 5], [25, 5], [36, 3]][..]),
        (55, &[[55, 1], [92, 2]][..]),
        (0, &[][..]),
    ] {
        p.install_skills(&a, levels)?;
        assert!(mastery.refresh_mastery(&mut p)?);
        assert!(!mastery.refresh_mastery(&mut p)?);
        let r = &mut p.runtime;
        r.attributes = base.clone();
        mastery.apply(&mut r.attributes)?;
        let delta = |tag| -> Result<i32> { Ok(r.attributes.integer(tag)? - base.integer(tag)?) };
        assert_eq!(delta("[dark resistance]")?, if id == 29 { 20 } else { 0 });
        assert_eq!(delta("[light resistance]")?, if id == 29 { -10 } else { 0 });
        assert_eq!(delta("[blind resistance]")?, if id == 55 { 100 } else { 0 });
        assert_eq!(
            r.resources.statuses.wear.armor_reduction,
            if id == 55 { 20 } else { 0 }
        );
        if id == 29 {
            assert_eq!([5, 25, 36].map(|n| r.skills.skills[&n].level), [6, 6, 4]);
            assert!(r.skills.skills.get(&41).is_none_or(|s| s.level == 0));
        }
        r.action.state = State::Standing;
        let standing = r.stuck_defense(false)?;
        for state in [State::Standing, State::Running, State::Damage, State::Jump, State::NormalAttack, State::Casting] {
            r.action.state = state;
            let counter = matches!(state, State::NormalAttack | State::Casting);
            let bonus = if id == 55 && counter { 10. } else { 0. };
            let back = if id == 55 { 3. } else { 0. };
            assert!((r.stuck_defense(false)? - standing - bonus).abs() < 0.0001);
            assert!((r.stuck_defense(true)? - standing - bonus - back).abs() < 0.0001);
        }
    }
    Ok(())
}

/// 7A27C0 的扫描间隔、纵轴距离与类别 41h 比较。离场后不把旧范围带入新房间。
#[test]
fn spirit_wave_dark_aura() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let make = |level| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], 1, 0, 60, 2)?;
        p.install_skills(&a, &[[89, level]])?;
        Ok(p)
    };
    let (mut first, mut second) = (make(1)?, make(2)?);
    let owner = AuraActor {identity:[1,1], position:[0;3], team:2, excluded:false};
    let enemy = AuraActor {identity:[2,1], position:[150,0,100], team:1, ..owner};
    let mut actors = [owner, enemy, AuraActor {identity:[2,2], excluded:true, ..enemy},
        AuraActor {identity:[2,3],position:[0,44,0],..enemy}];
    let mut changes = AuraChanges::default();
    for (now, x, count) in [(0,150,2), (249,151,2), (250,151,0), (251,0,0), (500,0,2)] {
        actors[1].position[0] = x;
        changes.begin(&actors);
        second.advance_skill_auras(
            now,
            AuraActor {
                identity: [1, 2],
                ..owner
            },
            &actors,
            &mut changes,
        );
        first.advance_skill_auras(now, owner, &actors, &mut changes);
        let mut result = vec![];
        changes.append_to(&mut result);
        assert_eq!(result.len(), count);
        if count != 0 {
            assert!(result.iter().all(|(id, _)| *id == enemy.identity));
            assert_eq!((result[0].1.kind, result[0].1.value), (22, -4.));
            assert_eq!(
                (result[1].1.kind, result[1].1.value, result[1].1.percent),
                (10, -2., true)
            );
        }
    }
    first.leave_room_objects(501)?;
    first.install_skills(&a, &[])?;
    assert!(!first.has_auras());
    Ok(())
}

/// 控制端和远端使用同一份已学技能，保留原快捷栏和冷却实例。
fn actor(a: &Archive, rank: u8) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 0, [0.; 3], 5, 0, 60, 1)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.install_skills(a, &[[1, 5], [3, rank], [38, rank], [39, rank]])?;
    Ok(p)
}

/// 将控制端真实发送的技能、状态和资源通知解码后交付另一角色。
fn deliver(p: &mut PlayerCharacter, remote: &mut PlayerCharacter) -> Result<()> {
    let mut messages = Vec::new();
    p.apply_notifications(Some(&mut messages))?;
    let map = crate::world::CNRDMap {
        tiles: vec![],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    for msg in messages {
        let packet = ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |_| None)?.unwrap();
        assert!(remote.receive_object(packet, 0, &map, &mut None)?);
    }
    Ok(())
}

/// 用实际键位施放，动作完成前不能生效，重放不能再扣费。
fn cast(a: &Archive, id: i32, rank: u8) -> Result<(PlayerCharacter, PlayerCharacter)> {
    let mut p = actor(a, rank)?;
    let mut peer = actor(a, rank)?;
    peer.runtime.controlling = false;
    let entries = &mut p.runtime.skill_input.entries;
    let slot = entries.iter().position(|s| *s == Some(id)).unwrap();
    entries.swap(slot, 0);
    let key = p.skill_environment.bindings.shortcuts[0];
    let mut devices = crate::input::BindingInputContext::default();
    let before = p.usage.mp.value;
    for (now, pressed) in [(10, true), (100, false), (1510, false), (1520, false)] {
        devices.primary.set_key(key, pressed);
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut devices, &mut p.runtime, true);
        p.update(now, &keys, None)?;
        peer.update(now, &BTreeSet::new(), None)?;
        deliver(&mut p, &mut peer)?;
        if now <= 100 {
            for x in [&p, &peer] {
                assert_eq!(x.runtime.action.state, State::Buff);
                assert!(!x.runtime.common_skills.active(id));
                assert!(x.runtime.skills.skills[&id].is_in_cool_time(now));
            }
        }
    }
    assert!(p.usage.mp.value < before);
    for x in [&p, &peer] {
        assert_eq!(x.runtime.action.state, State::Standing);
        assert!(x.runtime.common_skills.active(id));
    }
    Ok((p, peer))
}

/// 施放后更换五类武器并重装装备等级。已生成的增益保持原参数，节制随当前等级重算。
#[test]
fn swordman_equipment_buff() -> Result<()> {
    use crate::character::character_entry::SkillLevelAdjustment;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let (_, chr) = dnf_pvf::character::Document::for_job(&a, 0)?;
    let (mut local, mut remote) = cast(&a, OVERDRIVE, 1)?;
    for actor in [&mut local, &mut remote] {
        let initial = actor.runtime.common_skills.weapon_wear_percent();
        let bonus = actor
            .runtime
            .common_skills
            .changes()
            .map(|c| c.value)
            .collect::<Vec<_>>();
        let deadline = actor.runtime.skills.skills[&OVERDRIVE].cool_time_end_ms;
        for (kind, amount) in [(0, 1), (1, 0), (2, 2), (3, 3), (5, 0)] {
            actor.change_weapon(&a, &chr, kind)?;
            let gear = [OVERDRIVE, 39].map(|skill| SkillLevelAdjustment {
                job: 0,
                skill,
                amount,
            });
            actor.install_skills_with_equipment(&a, &[[1, 5], [3, 1], [38, 1], [39, 1]], &gear)?;
            let r = &actor.runtime;
            let passive = &r.skills.skills[&39];
            assert_eq!(passive.level, 1 + amount);
            assert_eq!(
                r.resources.statuses.wear.weapon_reduction,
                passive.level_data(0, passive.level, None)
            );
            assert_eq!(r.skills.skills[&OVERDRIVE].cool_time_end_ms, deadline);
            assert_eq!(r.common_skills.weapon_wear_percent(), initial);
            assert_eq!(
                r.common_skills
                    .changes()
                    .map(|c| c.value)
                    .collect::<Vec<_>>(),
                bonus
            );
        }
        actor.leave_room_objects(2000)?;
        assert!(actor.runtime.common_skills.active(OVERDRIVE));
    }
    Ok(())
}

/// 原等级表逐级验证两项能力、两次整数截断、过图保留、清除和技能重置。
#[test]
fn swordman_overdrive() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for rank in 1..=10 {
        let (mut p, mut peer) = cast(&a, OVERDRIVE, rank)?;
        for x in [&mut p, &mut peer] {
            let r = &mut x.runtime;
            let mut attrs = r.attributes.clone();
            let base = attrs.weapon_attack[0].base;
            let critical = attrs.critical_hit[0];
            let mut projection = StatusProjection::default();
            let changes = r.common_skills.changes().cloned().collect::<Vec<_>>();
            assert_eq!(changes.len(), 2);
            assert!(projection.sync(&mut attrs, changes)?);
            let wear = r.resources.statuses.wear;
            let multiplier = r.common_skills.weapon_wear_percent();
            assert_eq!(
                wear.ordinary_rate(11, multiplier),
                wear.ordinary_rate(11, None)
            );
            let skill = &r.skills.skills[&OVERDRIVE];
            let level = i32::from(rank);
            assert_eq!(
                attrs.weapon_attack[0].base - base,
                skill.level_data(2, level, None)
            );
            assert_eq!(multiplier, Some(skill.level_data(1, level, None)));
            if r.controlling && std::env::var_os("DNF_SWORDMAN_COMPARE").is_some() {
                println!(
                    "swordman {:?}",
                    [
                        i32::from(rank),
                        attrs.weapon_attack[0].base - base,
                        ((attrs.critical_hit[0] - critical) * 10.).round() as i32,
                        wear.ordinary_rate(9, None),
                        wear.ordinary_rate(9, multiplier)
                    ]
                );
            }
            r.leave_room_objects(2000)?;
            assert!(r.common_skills.active(OVERDRIVE));
            r.clear_object_effects()?;
            assert!(r.common_skills.weapon_wear_percent().is_none());
            assert!(projection.sync(&mut attrs, r.common_skills.changes().cloned().collect())?);
            assert_eq!(attrs.weapon_attack[0].base, base);
            assert_eq!(attrs.critical_hit[0], critical);
            x.install_skills(&a, &[[1, 5]])?;
            assert_eq!(x.runtime.resources.statuses.wear.weapon_reduction, 0);
        }
    }
    Ok(())
}

/// 中断不产生效果。死亡时两份附加继续计时，到期或驱散才撤销。
#[test]
fn swordman_buff_lifetime() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = actor(&a, 1)?;
    let state = |state, args| StateRequest {
        state,
        arguments: args,
        priority: 1,
        sent: true,
    };
    p.receive_state(&state(State::Buff, vec![OVERDRIVE]))?;
    p.receive_state(&state(State::Buff, vec![AUTO_GUARD]))?;
    p.receive_state(&state(State::Standing, vec![]))?;
    assert!(!p.runtime.common_skills.active(OVERDRIVE));
    for now in [19999, 20000] {
        p.update(now, &BTreeSet::new(), None)?;
        assert_eq!(p.runtime.common_skills.active(AUTO_GUARD), now < 20000);
    }
    for _ in 0..2 {
        p.receive_state(&state(State::Buff, vec![OVERDRIVE]))?;
        p.receive_state(&state(State::Standing, vec![]))?;
        assert_eq!(p.runtime.common_skills.changes().count(), 2);
    }
    p.receive_state(&state(State::Buff, vec![AUTO_GUARD]))?;
    p.receive_state(&state(State::Standing, vec![]))?;
    p.runtime.hp.dead = true;
    p.update(20001, &BTreeSet::new(), None)?;
    let skills = &p.runtime.common_skills;
    assert!(skills.active(OVERDRIVE) && skills.active(AUTO_GUARD));
    assert_eq!(skills.status_changes(20001).count(), 2);
    p.disenchant()?;
    let skills = &p.runtime.common_skills;
    assert!(!skills.active(OVERDRIVE) && !skills.active(AUTO_GUARD));
    assert_eq!(skills.status_changes(20001).count(), 0);
    assert_eq!(skills.weapon_wear_percent(), None);
    Ok(())
}

/// 自动格挡朝背后转身。失败、冷却、远端与 STUCK 不能消耗第二次格挡。
#[test]
fn swordman_auto_guard() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let (mut p, mut peer) = cast(&a, AUTO_GUARD, 10)?;
    let contact = CollisionBox::from_bounds([0, 0, 25, 20, 10, 30]);
    let atk = crate::attack::AttackInfo {
        damage: 50.,
        attack_type: 0,
        ..Default::default()
    };
    let seed = |success| {
        (0..)
            .find(|&n| (crate::random::room_random(n, 0x14a6c9a, 10000) < 5000) == success)
            .unwrap()
    };
    let direction = MovementDirection::Left;
    let input = |stuck, seed| DefenseHit {
        attack: &atk,
        direction,
        contact,
        stuck,
        seed,
        attacker_flags: 0x211,
    };
    let before = p.usage.mp.value;
    p.before_defense(input(false, None))?;
    assert_ne!(p.defense_response(1)?.kind, 2);
    assert_eq!(p.usage.mp.value, before);
    for (stuck, success, mp) in [
        (true, true, before),
        (false, false, before),
        (false, true, 0),
    ] {
        p.usage.mp.value = mp;
        p.before_defense(input(stuck, Some(seed(success))))?;
        assert_ne!(p.defense_response(1)?.kind, 2);
        assert_eq!(p.usage.mp.value, mp);
    }
    peer.before_defense(input(false, Some(seed(true))))?;
    assert_ne!(peer.defense_response(1)?.kind, 2);
    p.usage.mp.value = before;
    p.before_defense(input(false, Some(seed(true))))?;
    assert_eq!(p.defense_response(1)?.damage_percent, 20);
    let after = p.usage.mp.value;
    assert!(after < before);
    p.finish_guard();
    deliver(&mut p, &mut peer)?;
    for x in [&p, &peer] {
        assert_eq!(x.runtime.action.state, State::for_job(SwordmanState::Guard));
        assert_eq!(x.runtime.resources.facing, direction);
    }
    p.before_defense(DefenseHit {
        direction: MovementDirection::Right,
        ..input(false, Some(seed(true)))
    })?;
    assert_eq!(p.usage.mp.value, after);
    assert_ne!(p.defense_response(1)?.kind, 2);
    Ok(())
}
