//! 同一角色的快捷键、选择、受体交付、武器表及施法中断。
mod fountain;
use super::*;
use crate::{
    character::{StateRequest, skill_use::SkillShortcut, weapon::WeaponSubType},
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
};
use dnf_pvf::character::Document;

const OWNER: [u16; 2] = [0x111, 9];
const OTHER: [u16; 2] = [0x111, 10];

/// 从现行游戏包读 CHR 和各分支 SKL，缺包时直接失败。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 同战斗场景一样先安装控制席和技能，再定位实际登记的快捷栏。
fn actor(a: &Archive, id: i32, growth: u8, weapon: usize) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 4, [300., 300., 0.], weapon, 0, 60, growth)?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = true;
    p.runtime.physics.locally_controlled = true;
    p.objects.install_scene(OWNER, false, [].into());
    p.install_skills(a, &[[id as u8, 1]])?;
    let slots = &mut p.runtime.skill_input.entries;
    let slot = slots
        .iter()
        .position(|e| *e == Some(id))
        .context("技能未登记")?;
    slots.swap(0, slot);
    frame(&mut p, 0, false)?;
    Ok(p)
}

/// 完整采样快捷键；保留公共消耗、动作与通知回写。
fn frame(p: &mut PlayerCharacter, now: i32, down: bool) -> Result<()> {
    let mut keys = BindingInputContext::default();
    let b = &mut p.skill_environment.bindings;
    keys.primary.set_key(b.shortcuts[0], down);
    let held = b.sample(&mut keys, &mut p.runtime, true);
    p.update(now, &held, None)?;
    p.apply_local_notifications()
}

/// 逐帧等待指定阶段，超时必须能定位技能和状态。
fn advance(p: &mut PlayerCharacter, phase: CastingPhase) -> Result<i32> {
    let start = p.runtime.resources.now_ms;
    for now in (start + 10..=start + 3000).step_by(10) {
        frame(p, now, false)?;
        if p.runtime.casting.is_some_and(|v| v.phase == phase) {
            return Ok(now);
        }
    }
    anyhow::bail!(
        "施法未到达 {phase:?}，当前 {:?} {:?}",
        p.runtime.action.state,
        p.runtime.casting
    )
}

/// 保留网络阶段的原参数，不在接收端重复扣费。
fn request(arguments: Vec<i32>) -> StateRequest {
    StateRequest {
        state: CharacterState::Casting,
        arguments,
        priority: 1,
        sent: true,
    }
}

/// 读条期间自然回蓝与本次技能独立。根据开始时的余额及实际经过的恢复时钟校验净消耗。
fn natural_mp(
    p: &PlayerCharacter,
    mut recovery: crate::character::regeneration::RegenerationState,
) -> Result<i32> {
    let elapsed = p
        .runtime
        .regeneration
        .previous_ms
        .wrapping_sub(recovery.previous_ms);
    let rate = p.runtime.attributes.integer("[mp regen speed]")?;
    Ok(recovery
        .accumulate_mp(rate, elapsed as f32)
        .unwrap_or_default())
}

/// 对照五类手持武器的 CHR 声音、消耗和冷却。换装不能改变本次动作或重启已提交的冷却。
#[test]
fn priest_common_weapons_and_personal_cast() -> Result<()> {
    let a = archive()?;
    let (_, doc) = Document::for_job(&a, 4)?;
    for (weapon, growth) in [0, 1, 2, 3, 1].into_iter().enumerate() {
        let id = if weapon % 2 == 0 { 7 } else { 53 };
        let mut p = actor(&a, id, growth, weapon)?;
        let pos = p.runtime.position();
        p.runtime.set_party_targets([(OWNER, pos), (OTHER, pos)]);
        let s = p.runtime.skills.skills.get_mut(&id).unwrap();
        s.data.static_data[0] = 746;
        s.data.static_data[1] = 317;
        let mp = s.mp_cost(-1, Some(&mut p.skill_environment.owner()))?;
        let cd = s.cool_time(-1, Some(&mut p.skill_environment.owner()))?;
        let initial = p.usage.mp.value;
        let recovery = p.runtime.regeneration;
        frame(&mut p, 10, true)?;
        assert_eq!(
            p.runtime.action.state,
            CharacterState::Casting,
            "武器 {weapon}，技能 {id}"
        );
        assert_eq!(p.usage.mp.value, initial - mp);
        assert_eq!(p.runtime.skills.skills[&id].remaining_cool_time(10), cd);
        let next = (weapon + 1) % 5;
        p.change_weapon(&a, &doc, next)?;
        assert_eq!(Some(p.weapon()), WeaponSubType::from_native(4, next as i32));
        assert_eq!(
            p.skill_environment.weapon_multipliers,
            doc.weapon_skill_info.as_ref().unwrap()[next]
                .parameters
                .map(|v| v as f32)
        );
        assert_eq!(p.runtime.skills.skills[&id].remaining_cool_time(10), cd);
        let now = advance(&mut p, CastingPhase::Recovery)?;
        let cast = p.runtime.personal_cast().context("没有选人")?;
        assert_eq!(cast.range, 373);
        assert_eq!(
            cast.targets,
            [None, Some((OTHER, 0)), Some((OWNER, 0)), None]
        );
        assert_eq!(p.skill_shortcut(id).0, SkillShortcut::InputOnly);
        frame(&mut p, now + 10, true)?;
        let cast = p.runtime.casting.context("没有出手")?;
        assert_eq!(cast.phase, CastingPhase::Casting);
        assert_eq!(cast.motion, 2);
        assert_eq!(
            cast.getThrowShootTime(),
            317000 / p.runtime.movement.animation_rate
        );
        assert!(p.runtime.take_party_effect().is_none());
        assert_eq!(
            p.runtime
                .status_changes(now + 10)
                .filter(|(_, _, s)| *s == Some(id))
                .count(),
            if id == 7 { 1 } else { 4 }
        );
        assert_eq!(p.usage.mp.value, initial - mp + natural_mp(&p, recovery)?);
        assert!(p.receive_state(&request(vec![1])).is_err());
    }
    Ok(())
}

/// 选人时范围严格小于半径，离队后新成员不能顶替旧方向；超时自用。
#[test]
fn priest_common_personal_distance_and_timeout() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 7, 0, 0)?;
    let [x, y, z] = p.runtime.position();
    let me = (OWNER, [x, y, z]);
    p.runtime.set_party_targets([me, (OTHER, [x, y, z])]);
    frame(&mut p, 10, true)?;
    let now = advance(&mut p, CastingPhase::Recovery)?;
    let range = p.runtime.personal_cast().unwrap().range;
    p.runtime
        .set_party_targets([me, (OTHER, [x + range, y, z])]);
    assert!(personal_target(&p.runtime, &[1, 10], range).is_err());
    p.runtime.controlling = false;
    assert_eq!(
        personal_target(&p.runtime, &[1, 10], range)?,
        PersonalTarget::Member(OTHER)
    );
    p.runtime.controlling = true;
    p.runtime
        .set_party_targets([me, (OTHER, [x + range - 1, y, z])]);
    assert_eq!(
        personal_target(&p.runtime, &[1, 10], range)?,
        PersonalTarget::Member(OTHER)
    );
    p.runtime.set_party_targets([me, ([0x111, 11], [x, y, z])]);
    assert!(personal_target(&p.runtime, &[1, 10], range).is_err());
    assert!(personal_target(&p.runtime, &[1, 11], range).is_err());
    frame(&mut p, now + 9999, false)?;
    assert!(p.runtime.personal_cast().is_some());
    frame(&mut p, now + 10000, false)?;
    assert!(p.runtime.personal_cast().is_none());
    assert!(p.runtime.common_skills.active(7));
    Ok(())
}

/// 51、55 的首段已经扣蓝，中断不增加次数，只有成功出手开始冷却。
#[test]
fn priest_common_heal_commit() -> Result<()> {
    let a = archive()?;
    for id in [51, 55] {
        for interrupted in [true, false] {
            let mut p = actor(&a, id, 1, 2)?;
            let before = p.usage.mp.value;
            frame(&mut p, 10, true)?;
            assert!(before > p.usage.mp.value);
            assert!(!p.runtime.skills.skills[&id].isInCoolTime(10));
            assert!(!p.usage.use_counts.contains_key(&id));
            if interrupted {
                p.leave_room_objects(30)?;
                assert_eq!(p.runtime.action.state, CharacterState::Standing);
                assert!(!p.runtime.skills.skills[&id].isInCoolTime(30));
                assert!(!p.usage.use_counts.contains_key(&id));
                assert!(p.runtime.damage.delayed.is_empty());
            } else {
                let now = advance(&mut p, CastingPhase::Casting)?;
                assert!(p.runtime.skills.skills[&id].isInCoolTime(now));
                assert_eq!(p.usage.use_counts.get(&id), Some(&1));
                assert_eq!(p.runtime.damage.delayed.len(), 1);
                assert!(p.runtime.damage.delayed[0].hp);
                assert!(p.receive_state(&request(vec![1])).is_err());
                assert_eq!(p.usage.use_counts[&id], 1);
            }
        }
    }
    Ok(())
}

/// 净化包含恰在半径处的角色；一名无效目标不能截断后一名的交付。
#[test]
fn priest_common_cure_multi_target() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 52, 1, 4)?;
    let [x, y, z] = p.runtime.position();
    p.runtime
        .skills
        .skills
        .get_mut(&52)
        .unwrap()
        .data
        .static_data[0] = 278;
    use crate::action::{Candidate, Key, Kind};
    let target = |id, kind, dx, alive, team| Candidate {
        key: Key::Character(id),
        network: Some(id),
        kind,
        position: [x + dx, y, z],
        team: Some(team),
        level: 60,
        hp: None,
        max: None,
        mp: None,
        right: true,
        alive,
        confused: false,
        master: None,
        ai_target: None,
        velocity: None,
        attack: None,
    };
    p.objects.install_scene(
        OWNER,
        false,
        [
            target(OWNER, Kind::Character(0), 0, true, 1),
            target(OTHER, Kind::Character(1), 139, true, 1),
            target([0x111, 11], Kind::Character(2), 140, true, 1),
            target([0x111, 13], Kind::Character(3), 5, false, 1),
            target([0x111, 14], Kind::Apc, 2, true, 2),
            target([0x211, 15], Kind::Monster(1), 2, true, 1),
            target([0x111, 12], Kind::Apc, -5, true, 1),
        ]
        .into(),
    );
    frame(&mut p, 10, true)?;
    let now = advance(&mut p, CastingPhase::Casting)?;
    let effect = p.runtime.take_party_effect().context("缺少范围边界队友")?;
    assert_eq!(effect.target, OTHER);
    assert!(!p.runtime.apply_party_effect(effect, now));
    let effect = p
        .runtime
        .take_party_effect()
        .context("缺少范围内第二名队友")?;
    assert_eq!(effect.target, [0x111, 12]);
    let mut t = actor(&a, 7, 0, 0)?;
    t.runtime.network_identity = Some(effect.target);
    t.runtime.hp.dead = true;
    assert!(!t.runtime.apply_party_effect(effect, now));
    assert!(p.runtime.take_party_effect().is_none());
    Ok(())
}

/// 改写本地副本的 S1、L0、L1 以排除误用基础值，先后检查生命，按累计取整恢复 MP。
#[test]
fn priest_common_conversion() -> Result<()> {
    let a = archive()?;
    for failure in [0, 1, 2] {
        let mut p = actor(&a, 10, 0, 3)?;
        let s = p.runtime.skills.skills.get_mut(&10).unwrap();
        s.data.static_data[1] = 976;
        s.data.level_info[0][0] = 147;
        s.data.level_info[1][0] = 82;
        p.runtime.regeneration_scene.hp_scale = 1.5;
        p.runtime.hp.value = if failure == 1 { 220 } else { 350 };
        p.usage.mp.value = 120;
        let recovery = p.runtime.regeneration;
        frame(&mut p, 10, true)?;
        if failure == 1 {
            assert_eq!(p.skill_shortcut(10).0, SkillShortcut::Disabled);
            assert_ne!(p.runtime.action.state, CharacterState::Casting);
            assert!(!p.runtime.skills.skills[&10].isInCoolTime(10));
            continue;
        }
        assert_eq!(p.runtime.casting.unwrap().motion, 3);
        if failure == 2 {
            p.runtime.hp.value = 220;
            for now in (20..=1000).step_by(10) {
                frame(&mut p, now, false)?;
            }
            assert!(p.runtime.damage.delayed.is_empty());
            assert_eq!(p.runtime.hp.value, 220);
            assert_eq!(p.usage.mp.value, 120 + natural_mp(&p, recovery)?);
            continue;
        }
        let now = advance(&mut p, CastingPhase::Casting)?;
        assert_eq!(p.runtime.hp.value, 130);
        assert_eq!(p.runtime.damage.delayed.len(), 1);
        let initial = 120 + natural_mp(&p, recovery)?;
        for (dt, value) in [(0, 0), (488, 41), (976, 82), (977, 82)] {
            p.runtime.resources.now_ms = now + dt;
            p.runtime
                .advance_hit_damage(&mut p.usage.mp, &mut p.skill_environment)?;
            assert_eq!(p.usage.mp.value, initial + value);
        }
    }
    Ok(())
}

/// 75C3BE 看离手状态，不能把默认十字架或零号子类型当作空手。
#[test]
fn priest_common_weapon_gate() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 7, 2, 0)?;
    p.install_skills(
        &a,
        &[
            [1, 1],
            [6, 1],
            [7, 1],
            [8, 1],
            [9, 1],
            [10, 1],
            [11, 1],
            [12, 1],
            [61, 1],
            [62, 1],
            [99, 1],
            [102, 1],
        ],
    )?;
    for state in [
        CharacterState::Standing,
        CharacterState::Running,
        CharacterState::NormalAttack,
    ] {
        for placed in [false, true, false] {
            let r = &mut p.runtime;
            r.action.state = state;
            r.resources.motions.setCarryWeapon(!placed);
            r.refresh_availability(&super::super::CNPriest)?;
            for id in [1, 11, 7, 8, 10, 61, 99] {
                let enabled = match id {
                    1 | 11 => !placed,
                    7 | 10 => state != CharacterState::NormalAttack,
                    _ => true,
                };
                assert_eq!(
                    r.skills.skills[&id].enabled_for_state, enabled,
                    "{state:?} 离手={placed} 技能 {id}"
                );
            }
        }
    }
    Ok(())
}

/// 76756B 与通用快捷栏使用相同的施放入口。按原 SKL 的方向和跳跃指令起手。
#[test]
fn priest_common_conversion_command() -> Result<()> {
    use crate::character::input::LogicalKey;
    let a = archive()?;
    let mut p = actor(&a, 10, 0, 4)?;
    p.runtime.hp.value = 500;
    p.runtime.resources.facing = crate::character::movement::MovementDirection::Right;
    let mut keys = BindingInputContext::default();
    for (i, k) in [LogicalKey::Down, LogicalKey::Right, LogicalKey::Jump]
        .into_iter()
        .enumerate()
    {
        let b = &mut p.skill_environment.bindings;
        let key = b.keys[&(k as i32)].key;
        keys.primary.set_key(key, true);
        let held = b.sample(&mut keys, &mut p.runtime, true);
        p.update((2 * i as i32 + 1) * 20, &held, None)?;
        p.apply_local_notifications()?;
        keys.primary.set_key(key, false);
        frame(&mut p, (2 * i as i32 + 2) * 20, false)?;
    }
    assert_eq!(p.runtime.casting.context("化魔指令未命中")?.skill, 10);
    Ok(())
}

/// 76B7E0 的退出在死亡、切房和另一套投掷动作直接替换时都要撤掉原层。
#[test]
fn priest_common_cast_lifecycle() -> Result<()> {
    let a = archive()?;
    for exit in 0..3 {
        let mut p = actor(&a, 7, 0, 0)?;
        p.install_skills(&a, &[[7, 1], [10, 1]])?;
        let pos = p.runtime.position();
        p.runtime.set_party_targets([(OWNER, pos), (OTHER, pos)]);
        frame(&mut p, 10, true)?;
        let striker = |p: &PlayerCharacter| {
            p.effects
                .animations
                .iter()
                .any(|l| l.attached && l.path.ends_with("/striking/cast1.ani"))
        };
        assert!(striker(&p));
        let now = advance(&mut p, CastingPhase::Recovery)?;
        match exit {
            0 => p.leave_room_objects(now + 1)?,
            1 => p.receive_state(&StateRequest {
                state: CharacterState::Dead,
                arguments: vec![0],
                priority: 3,
                sent: true,
            })?,
            _ => {
                let s = &p.runtime.skills.skills[&10];
                let m = &mut p.skill_environment.modifier;
                let args = Casting::arguments(10, s.casting_time(m), s.static_data(0, Some(m)), 3);
                p.receive_state(&request(args.to_vec()))?;
                assert!(
                    p.effects
                        .animations
                        .iter()
                        .any(|l| l.attached && l.path.ends_with("/changehptomp/cast1.ani"))
                );
            }
        }
        assert!(!striker(&p));
        assert!(p.runtime.personal_cast().is_none());
        assert!(p.runtime.take_party_effect().is_none());
        assert!(!p.runtime.common_skills.active(7));
        if exit != 2 {
            assert!(p.runtime.casting.is_none());
            assert!(p.receive_state(&request(vec![1, 10])).is_err());
        }
    }
    Ok(())
}

/// 确认后队友离场，接收方仍须进入出手，51/55 跳过治疗而继续计次及冷却。
#[test]
fn priest_common_recipient_departure() -> Result<()> {
    let a = archive()?;
    for id in [7, 51, 53, 55] {
        let mut p = actor(&a, id, 1, 2)?;
        let pos = p.runtime.position();
        p.runtime.set_party_targets([(OWNER, pos), (OTHER, pos)]);
        frame(&mut p, 10, true)?;
        let now = advance(&mut p, CastingPhase::Recovery)?;
        p.runtime.controlling = false;
        p.runtime.physics.locally_controlled = false;
        p.runtime.set_party_targets([(OWNER, pos)]);
        let restores = p.runtime.damage.delayed.len();
        p.receive_state(&request(vec![1, i32::from(OTHER[1])]))?;
        assert_eq!(p.runtime.casting.unwrap().phase, CastingPhase::Casting);
        assert!(!p.runtime.common_skills.active(id));
        assert_eq!(p.runtime.damage.delayed.len(), restores);
        assert!(!p.runtime.has_party_effect());
        if matches!(id, 51 | 55) {
            assert_eq!(p.usage.use_counts[&id], 1);
            assert!(p.runtime.skills.skills[&id].isInCoolTime(now));
        }
    }
    Ok(())
}
