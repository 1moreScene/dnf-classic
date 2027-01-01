//! 站立保护和练习决斗的五项开关。两份角色分别走本机碰撞和远端回报。
use super::*;
use crate::{
    character::{StateRequest, action_entry::ActionMotion},
    combat::{
        character_hit::receive_attack_hit, damage::DamageRules, defense_response::DefenseAppendage,
    },
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::{SET_STATE, SetStatePacket};
use dnf_pvf::Archive;

/// 保持原伤害计算，只固定测试使用的角色随机时钟。
fn clock() -> u32 {
    0
}

/// 从与原版比较探针相同的职业、武器和首段普攻构造一对真实角色。
fn players(pvf: &Archive, controlled: bool) -> Result<(PlayerCharacter, PlayerCharacter)> {
    let mut source = PlayerCharacter::load_initial(pvf, [430., 234., 0.], 0, 0)?;
    let mut target = PlayerCharacter::load_initial(pvf, [474., 234., 0.], 0, 0)?;
    source.enter_pvp(pvf)?;
    target.enter_pvp(pvf)?;
    source.runtime.network_identity = Some([1, 1]);
    source.receive_state(&StateRequest {
        state: CharacterState::NormalAttack,
        arguments: vec![0],
        priority: 0,
        sent: true,
    })?;
    let r = &mut target.runtime;
    r.damage.clock = clock;
    r.network_identity = Some([1, 2]);
    r.controlling = controlled;
    r.physics.locally_controlled = controlled;
    r.attributes.set_base("[hp max]", 100)?;
    r.assign_hp(100, true);
    r.set_pvp_standing_protection(true);
    Ok((source, target))
}

/// 按 13h 协议编解码后进入主回调，实际的扣血、反应和命中暂停沿用游戏路径。
fn strike(
    source: &mut PlayerCharacter,
    target: &mut PlayerCharacter,
    rules: &DamageRules,
    stuck: bool,
) -> Result<Option<HpDamagePacket>> {
    let hit = HitPacket {
        attacker: [1, 1],
        target: [1, 2],
        contact_x_bits: 474_f32.to_bits(),
        contact_remaining: [234, 0, 10, 10, 10],
        stuck,
        random_seed: 1,
    };
    let hit = HitPacket::decode_body(&hit.encode_body())?;
    let result = receive_attack_hit(&hit, source, target, rules, None)?;
    assert!(result.received);
    Ok(result.report)
}

/// 逐击重放 13h、14h、05h。远端即使看见满额，也必须等受击者提交倒地。
#[test]
fn standing_chain_peer() -> Result<()> {
    let pvf = crate::test_archive()?;
    let rules = DamageRules::load(&pvf)?;
    let (mut attacker, mut local) = players(&pvf, true)?;
    let (mut origin, mut remote) = players(&pvf, false)?;
    let mut total = 0;
    while total < 25 {
        let report = strike(&mut attacker, &mut local, &rules, false)?.unwrap();
        assert!(report.applied > 0);
        assert!(strike(&mut origin, &mut remote, &rules, false)?.is_none());
        let mut packet = HpDamagePacket::decode_body(&report.message().body)?;
        packet.damage += 100;
        packet.additional += 100;
        remote.runtime.assign_hp(packet.hp, true);
        remote.runtime.record_damage_report(packet)?;
        total += report.applied;
        let progress = (f64::from(total) / 25.).min(1.);
        for actor in [&local, &remote] {
            assert_eq!(actor.runtime.pvp_standing_protection_progress()?, progress);
            assert_eq!(actor.runtime.pvp_protection_progress()?, [0., 0.]);
        }
        assert!(remote.runtime.pending_request().is_none());
        let mut out = Vec::new();
        local.apply_state_notification(Some(&mut out))?;
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].opcode, SET_STATE);
        let packet = SetStatePacket::decode_body(&out[0].body)?;
        let state = CharacterState::from_native(packet.state.into());
        if total < 25 {
            assert_eq!(state, CharacterState::Knockback);
        } else {
            assert_eq!(state, CharacterState::Damage);
            assert_eq!(packet.arguments, [4, 2, 0, 0, 0]);
            assert_eq!(remote.runtime.action.state, CharacterState::Knockback);
        }
        remote.receive_state(&StateRequest {
            state,
            arguments: packet.arguments,
            priority: 0,
            sent: true,
        })?;
        for actor in [&local, &remote] {
            assert_eq!(actor.runtime.action.state, state);
            let r = &actor.runtime;
            if total < 25 {
                assert_eq!(r.pvp_standing_protection_progress()?, progress);
            } else {
                assert_eq!(r.pvp_standing_protection_progress()?, 0.);
                assert_eq!(r.action.damage_phase, DamagePhase::Recovery);
                assert!(r.action.damage_state_marked);
                assert_eq!(r.action.down_damage_total, 0);
                assert_eq!(r.action.gravity_damage_total, report.applied);
            }
        }
    }
    Ok(())
}

/// 让 13h 和 14h 对应同一组角色和接触框。
fn fixed_contact() -> HitPacket {
    HitPacket {
        attacker: [1, 1],
        target: [1, 2],
        contact_x_bits: 0,
        contact_remaining: [0; 5],
        stuck: false,
        random_seed: 1,
    }
}

/// 为精确边界只替换本次实扣，使用和命中回调相同的一次性身份及队列。
fn fixed_hit(target: &mut PlayerCharacter, applied: i32) -> Result<()> {
    let r = &mut target.runtime;
    r.queue
        .addSetStatePacket(CharacterState::Knockback, vec![1, 100, 0], 3, true, false);
    r.track_standing_contact(&fixed_contact(), true);
    fixed_report(r, applied)
}

/// 受击中只提交当前实扣，不再强制请求站立硬直。
fn fixed_report(r: &mut CharacterRuntime, applied: i32) -> Result<()> {
    let hit = fixed_contact();
    let hp = r.hp.value - applied;
    r.assign_hp(hp, true);
    r.record_damage_report(HpDamagePacket {
        attacker: hit.attacker,
        target: hit.target,
        contact_x_bits: hit.contact_x_bits,
        contact_remaining: hit.contact_remaining,
        damage: 1000,
        applied,
        hp,
        critical: false,
        additional: 1000,
        response: 0,
    })
}

/// 穷举五项开关，核对复活、站立转倒地、重力、提前起身和两类量表。
#[test]
fn practice_protection_combinations() -> Result<()> {
    let pvf = crate::test_archive()?;
    let (_, mut target) = players(&pvf, true)?;
    assert_eq!(target.runtime.pvp_protection(), [true; 5]);
    for mask in 0..32 {
        let enabled: [bool; 5] = std::array::from_fn(|i| mask & (1 << i) != 0);
        let [air, down, standing, ..] = enabled;
        target.runtime.set_pvp_protection(enabled)?;
        target.revive(1)?;
        assert_eq!(target.runtime.pvp_protection(), enabled);
        assert_eq!(target.runtime.pvp_protection_progress()?, [0.; 2]);
        assert!(target.runtime.action.damage_recovery_effect_enabled);
        fixed_hit(&mut target, 25)?;
        let progress = target.runtime.pvp_standing_protection_progress()?;
        assert_eq!(progress, if standing { 1. } else { 0. });
        target.apply_state_notification(None)?;
        if !standing {
            assert_eq!(target.runtime.action.state, CharacterState::Knockback);
            // 未触发平推倒地时，再单独进入正常落地动作。
            target.receive_state(&StateRequest {
                state: CharacterState::Damage,
                arguments: target.runtime.damage.landing_arguments(DamagePhase::Motion),
                priority: 3,
                sent: true,
            })?;
        }
        let r = &mut target.runtime;
        assert_eq!(r.action.state, CharacterState::Damage);
        assert_eq!(r.action.damage_phase, DamagePhase::Recovery);
        assert_eq!(r.action.damage_state_marked, down);
        fixed_report(r, 16)?;
        r.advance_damage_gravity()?;
        assert_eq!(r.action.gravity_damage_total, if air { 41 } else { 0 });
        assert_eq!(r.action.down_damage_total, if down { 16 } else { 0 });
        assert_eq!(r.resources.attributes.gravity.actor_adjustment < 0, air);
        let [a, d] = r.pvp_protection_progress()?;
        assert_eq!([a, d], [air, down].map(|on| if on { 1. } else { 0. }));
        assert_eq!(
            r.pvp_protection_remaining([a, d, 0.])?,
            [air.then_some(0), down.then_some(0), None]
        );
        r.update_damage()?;
        assert_eq!(r.pending_request().is_some(), down);
    }
    Ok(())
}

/// 连击中改变一项只撤销这一项，重新开启也不带回关闭前的伤害或首次时间。
#[test]
fn practice_protection_switch_during_combo() -> Result<()> {
    let pvf = crate::test_archive()?;
    let (_, mut target) = players(&pvf, true)?;
    fixed_hit(&mut target, 24)?;
    target
        .runtime
        .set_pvp_protection([false, true, true, true, true])?;
    target.runtime.set_pvp_protection([true; 5])?;
    assert_eq!(
        target.runtime.pvp_standing_protection_progress()?,
        24. / 25.
    );
    fixed_hit(&mut target, 1)?;
    target.apply_state_notification(None)?;
    let r = &mut target.runtime;
    assert_eq!(r.action.state, CharacterState::Damage);
    let normal = r.physics.axes[2].acceleration;
    fixed_report(r, 21)?;
    r.advance_damage_gravity()?;
    let adjusted = r.physics.axes[2].acceleration;
    assert!(adjusted < normal);
    assert!(r.down_recovery_due());
    r.set_pvp_protection([true, false, true, true, true])?;
    assert_eq!(r.action.damage_state_started_ms, -1);
    assert!(!r.down_recovery_due());
    assert_eq!(r.pvp_protection_progress()?, [1., 0.]);
    assert_eq!(r.physics.axes[2].acceleration, adjusted);
    r.set_pvp_protection([true; 5])?;
    assert!(r.action.damage_state_marked);
    assert!(!r.down_recovery_due());
    fixed_report(r, 15)?;
    assert!(!r.down_recovery_due());
    r.set_pvp_protection([false, true, true, true, true])?;
    assert_eq!(r.physics.axes[2].acceleration, normal);
    assert_eq!(r.action.gravity_damage_total, 0);
    assert_eq!(r.action.down_damage_total, 15);
    fixed_report(r, 1)?;
    assert!(r.down_recovery_due());
    r.set_pvp_protection([true; 5])?;
    assert_eq!(r.pvp_protection_progress()?, [0., 1.]);
    Ok(())
}

/// 关停站立保护时同时丢弃已登记的 13h，迟到的 14h 不能落到新一轮站立连击。
#[test]
fn practice_standing_delayed_report() -> Result<()> {
    let pvf = crate::test_archive()?;
    let (_, mut target) = players(&pvf, true)?;
    fixed_hit(&mut target, 24)?;
    let r = &mut target.runtime;
    r.track_standing_contact(&fixed_contact(), true);
    r.set_pvp_protection([true, true, false, true, true])?;
    assert_eq!(r.pvp_standing_protection_progress()?, 0.);
    assert_eq!(r.action.gravity_damage_total, 24);
    r.set_pvp_protection([true; 5])?;
    fixed_report(r, 25)?;
    assert_eq!(r.pvp_standing_protection_progress()?, 0.);
    assert_eq!(
        r.pending_request().unwrap().state,
        CharacterState::Knockback
    );
    assert_eq!(r.action.gravity_damage_total, 25);
    Ok(())
}

/// 用角色对象时钟单独推进原受击动作累计，空主体时原逻辑跳过整个更新。
fn motion(r: &mut CharacterRuntime, body: Option<ActionMotion>, delta: i32) -> Result<()> {
    r.resources.now_ms += delta;
    r.damage.advance_protection(body, GetObjectTime(r))
}

/// 与状态 3、背击目标的实际消费者相同，保留基础恢复、抓取闪避和背击加成。
fn reaction(r: &CharacterRuntime) -> Result<(i32, f64)> {
    let motion = r
        .damage
        .knockback_motion_for(0, false, 1., r.knockback_recovery()?, 0)?;
    Ok((motion.duration_ms, r.stuck_defense(true)?))
}

/// 硬直和回避率分别切换，关停期间跨空主体的时间不能在再次开启时补算。
#[test]
fn practice_motion_protection() -> Result<()> {
    let pvf = crate::test_archive()?;
    let (_, mut target) = players(&pvf, true)?;
    let r = &mut target.runtime;
    r.skill_effects.grab_evasion = 10;
    r.attributes.back_stuck = 2.;
    let (base_duration, base_stuck) = reaction(r)?;
    assert!(base_duration > 0 && base_stuck > 0.);
    motion(r, Some(ActionMotion::Damage1), 0)?;
    motion(r, Some(ActionMotion::Damage2), 2000)?;
    let (duration, stuck) = reaction(r)?;
    // reference_damage_motion_exe.py 执行本机 4E1A00、4E1ED0、4E1FF0，原 ETC 权重累计 2000 毫秒。
    assert_eq!(r.damage.stuck_bonus(), 0.800000011920929);
    let (rules, state) = r.damage.protection.as_ref().unwrap();
    assert_eq!(
        state.hit_recovery_bonus(
            crate::combat::damage_motion::DamageMotionContext::PVP,
            &rules.hit_recovery
        ),
        40
    );
    assert!(duration < base_duration && stuck > base_stuck);
    r.set_pvp_protection([true, true, true, false, true])?;
    assert_eq!(reaction(r)?, (base_duration, stuck));
    motion(r, Some(ActionMotion::Damage2), 1000)?;
    motion(r, None, 1000)?;
    let (same, increased) = reaction(r)?;
    assert_eq!(same, base_duration);
    assert!(increased > stuck);
    r.set_pvp_protection([true; 5])?;
    motion(r, Some(ActionMotion::Damage1), 2000)?;
    let (resumed, continued) = reaction(r)?;
    assert_eq!(resumed, duration);
    assert!(continued > increased);
    r.set_pvp_protection([true, true, true, true, false])?;
    assert_eq!(reaction(r)?, (duration, base_stuck));
    motion(r, Some(ActionMotion::Damage1), 1000)?;
    motion(r, None, 1000)?;
    r.set_pvp_protection([true; 5])?;
    motion(r, Some(ActionMotion::Waiting), 2000)?;
    let (continued, resumed) = reaction(r)?;
    assert!(continued < duration);
    assert_eq!(resumed, stuck);
    motion(r, Some(ActionMotion::Waiting), 2000)?;
    assert_eq!(reaction(r)?, (base_duration, base_stuck));
    Ok(())
}

/// 首击恰好 25%、同帧多击、脱离硬直、死亡和复活都按真实状态入口重置。
#[test]
fn standing_boundary_and_reset() -> Result<()> {
    let pvf = crate::test_archive()?;
    let (_, mut target) = players(&pvf, true)?;
    fixed_hit(&mut target, 24)?;
    assert_eq!(
        target.runtime.pending_request().unwrap().state,
        CharacterState::Knockback
    );
    let standing = target.runtime.pvp_standing_protection_progress()?;
    assert_eq!(
        target
            .runtime
            .pvp_protection_remaining([0., 0., standing])?,
        [None, None, Some(1)]
    );
    let packet = target.runtime.damage.reports[0];
    target.runtime.record_damage_report(packet)?;
    assert_eq!(
        target.runtime.pvp_standing_protection_progress()?,
        24. / 25.
    );
    fixed_hit(&mut target, 1)?;
    assert_eq!(
        target.runtime.pending_request().unwrap().state,
        CharacterState::Damage
    );
    let standing = target.runtime.pvp_standing_protection_progress()?;
    assert_eq!(
        target
            .runtime
            .pvp_protection_remaining([0., 0., standing])?,
        [None, None, Some(0)]
    );
    target.apply_state_notification(None)?;
    target.revive(1)?;
    fixed_hit(&mut target, 24)?;
    target.apply_state_notification(None)?;
    target.update(3000, &Default::default(), None)?;
    target.apply_before_collisions(None)?;
    assert_eq!(
        target.runtime.pvp_standing_protection_progress()?,
        24. / 25.
    );
    target.apply_state_notification(None)?;
    assert_eq!(target.runtime.action.state, CharacterState::Standing);
    assert_eq!(target.runtime.pvp_standing_protection_progress()?, 0.);
    fixed_hit(&mut target, 1)?;
    target.apply_state_notification(None)?;
    assert_eq!(target.runtime.pvp_standing_protection_progress()?, 1. / 25.);
    target.runtime.assign_hp(0, true);
    assert_eq!(target.runtime.pvp_standing_protection_progress()?, 0.);
    target.revive(1)?;
    fixed_hit(&mut target, 25)?;
    assert_eq!(
        target.runtime.pending_request().unwrap().state,
        CharacterState::Damage
    );
    target.apply_state_notification(None)?;
    target.revive(1)?;
    target.runtime.set_pvp_standing_protection(false);
    fixed_hit(&mut target, 26)?;
    assert_eq!(
        target.runtime.pending_request().unwrap().state,
        CharacterState::Knockback
    );
    assert_eq!(target.runtime.pvp_standing_protection_progress()?, 0.);
    Ok(())
}

/// 同一根血槽上按实际 HP 核对相同和不同的触发点，恰好达到 20% 或 15% 仍须再扣一点。
#[test]
fn protection_marker_thresholds() -> Result<()> {
    let pvf = crate::test_archive()?;
    let (_, mut target) = players(&pvf, true)?;
    let r = &mut target.runtime;
    r.action.state = CharacterState::Damage;
    r.action.damage_state_marked = true;
    for (air, down, expected) in [
        (10, 5, [11, 11]),
        (14, 4, [7, 12]),
        (20, 15, [1, 1]),
        (21, 16, [0, 0]),
    ] {
        r.action.gravity_damage_total = air;
        r.action.down_damage_total = down;
        if down > 15 {
            r.action.damage_state_started_ms = r.elapsed_ms();
        }
        let [a, d] = r.pvp_protection_progress()?;
        let result = r.pvp_protection_remaining([a, d, 0.])?;
        assert_eq!(result, [Some(expected[0]), Some(expected[1]), None]);
    }
    Ok(())
}

/// 本机和远端都按最后一击地面实扣带入蓝点，追击、独立 HP 同步与最大 HP 变化只更新结算。
#[test]
fn air_marker_lifetime() -> Result<()> {
    /// 和决斗场同样只显示当前阶段，避免将地面预存的一击提前显示。
    fn marker(r: &CharacterRuntime) -> Result<Option<(i32, i32)>> {
        let [air, down] = r.pvp_protection_progress()?;
        Ok(r.pvp_protection_markers([air, down, 0.])[0])
    }

    let pvf = crate::test_archive()?;
    for controlled in [true, false] {
        let (_, mut target) = players(&pvf, controlled)?;
        let r = &mut target.runtime;
        fixed_report(r, 7)?;
        fixed_report(r, 5)?;
        assert_eq!(marker(r)?, None);
        r.action.state = CharacterState::Damage;
        r.advance_damage_gravity()?;
        // 第二击前有 93 HP，严格超过 20% 需要 21 点实扣。
        assert_eq!(marker(r)?, Some((72, 100)));
        fixed_report(r, 15)?;
        r.advance_damage_gravity()?;
        assert_eq!(r.resources.attributes.gravity.actor_adjustment, 0);
        assert_eq!(marker(r)?, Some((72, 100)));
        fixed_report(r, 4)?;
        r.advance_damage_gravity()?;
        assert!(r.resources.attributes.gravity.actor_adjustment < 0);
        assert_eq!(marker(r)?, Some((72, 100)));

        r.action.state = CharacterState::Down;
        r.assign_hp(81, true);
        r.attributes.set_base("[hp max]", 200)?;
        r.advance_damage_gravity()?;
        assert_eq!(r.resources.attributes.gravity.actor_adjustment, 0);
        assert_eq!(r.pvp_protection_progress()?[0], 0.6);
        assert_eq!(marker(r)?, Some((72, 100)));

        // 脱离跟踪后下一次浮空用新上限。即使首击就越线，也从本次扣血前的 HP 定位。
        r.action.state = CharacterState::Standing;
        r.advance_damage_gravity()?;
        assert_eq!(r.action.gravity_damage_total, 0);
        assert_eq!(r.action.gravity_marker, None);
        r.action.state = CharacterState::Damage;
        fixed_report(r, 43)?;
        assert_eq!(marker(r)?, Some((40, 200)));
        r.set_pvp_protection([false, true, true, true, true])?;
        r.set_pvp_protection([true; 5])?;
        assert_eq!(marker(r)?, None);
        fixed_report(r, 1)?;
        assert_eq!(marker(r)?, Some((0, 200)));
        target.revive(1)?;
        assert_eq!(target.runtime.action.gravity_marker, None);
    }
    Ok(())
}

/// 浮空和倒地分段开始，越线、切换练习选项和脱离倒地时各自保留或重建触发点。
#[test]
fn down_marker_independent_reset() -> Result<()> {
    let pvf = crate::test_archive()?;
    let (_, mut target) = players(&pvf, true)?;
    let r = &mut target.runtime;
    r.action.state = CharacterState::Damage;
    fixed_report(r, 10)?;
    r.action.damage_phase = DamagePhase::Recovery;
    r.action.update_down_protection();
    fixed_report(r, 0)?;
    assert_eq!(r.action.down_marker, None);
    let expected = [Some((79, 100)), Some((74, 100)), None];
    for amount in [4, 11, 5] {
        fixed_report(r, amount)?;
        let [a, d] = r.pvp_protection_progress()?;
        assert_eq!(r.pvp_protection_markers([a, d, 0.]), expected);
    }
    assert!(r.down_recovery_due());
    r.assign_hp(80, true);
    r.attributes.set_base("[hp max]", 200)?;
    r.action.state = CharacterState::Down;
    r.action.update_down_protection();
    let [a, d] = r.pvp_protection_progress()?;
    assert_eq!(r.pvp_protection_markers([a, d, 0.]), expected);

    r.set_pvp_protection([false, true, true, true, true])?;
    assert_eq!(r.action.down_marker, expected[1]);
    r.set_pvp_protection([true; 5])?;
    fixed_report(r, 2)?;
    assert_eq!(r.action.gravity_marker, Some((39, 200)));
    assert_eq!(r.action.down_marker, expected[1]);
    r.action.state = CharacterState::Damage;
    r.set_pvp_protection([true, false, true, true, true])?;
    r.set_pvp_protection([true; 5])?;
    assert_eq!(r.action.down_marker, None);
    fixed_report(r, 35)?;
    assert_eq!(r.action.down_marker, Some((47, 200)));
    assert_eq!(r.action.gravity_marker, Some((39, 200)));
    r.action.state = CharacterState::Standing;
    r.action.update_down_protection();
    assert_eq!(r.action.down_marker, None);
    Ok(())
}

/// 站立只从有效接触首次实扣起算。硬直中回血和追加命中不移点，倒地后下一轮重新定位。
#[test]
fn standing_marker_lifetime() -> Result<()> {
    let pvf = crate::test_archive()?;
    let (_, mut target) = players(&pvf, true)?;
    fixed_report(&mut target.runtime, 10)?;
    fixed_hit(&mut target, 5)?;
    target.apply_state_notification(None)?;
    target.runtime.assign_hp(95, true);
    fixed_hit(&mut target, 21)?;
    let r = &target.runtime;
    let standing = r.pvp_standing_protection_progress()?;
    assert_eq!(standing, 1.);
    assert_eq!(r.pvp_protection_markers([0., 0., standing])[2], Some((65, 100)));
    target.apply_state_notification(None)?;
    assert_eq!(target.runtime.action.state, CharacterState::Damage);
    assert_eq!(target.runtime.action.standing_protection.as_ref().unwrap().marker, None);
    target.revive(1)?;
    fixed_hit(&mut target, 30)?;
    let r = &target.runtime;
    let standing = r.pvp_standing_protection_progress()?;
    assert_eq!(r.pvp_protection_markers([0., 0., standing])[2], Some((75, 100)));
    Ok(())
}

struct Guard;
impl DefenseAppendage for Guard {
    /// 测试格挡仍然有实扣的情况。
    fn active(&self) -> bool {
        true
    }
    /// 保持本次伤害倍率，单独验证格挡响应。
    fn receive_defense(&mut self, _: u32, _: &mut i32) -> Result<i32> {
        Ok(2)
    }
}

/// 即使正常扣血，霸体、格挡和无受击反应都不能把后续一击提前推入倒地。
#[test]
fn standing_reaction_gates() -> Result<()> {
    let pvf = crate::test_archive()?;
    let rules = DamageRules::load(&pvf)?;
    let (mut source, mut target) = players(&pvf, true)?;
    assert!(strike(&mut source, &mut target, &rules, true)?.is_none());
    target.runtime.defense.super_armor = true;
    assert!(
        strike(&mut source, &mut target, &rules, false)?
            .unwrap()
            .applied
            > 0
    );
    target
        .runtime
        .defense
        .appendages
        .push(Some(Box::new(Guard)));
    assert!(
        strike(&mut source, &mut target, &rules, false)?
            .unwrap()
            .applied
            > 0
    );
    target.runtime.defense.appendages.clear();
    source.runtime.resources.motions.attack.damage_reaction = 0;
    assert!(
        strike(&mut source, &mut target, &rules, false)?
            .unwrap()
            .applied
            > 0
    );
    assert!(target.runtime.pending_request().is_none());
    assert_eq!(target.runtime.pvp_standing_protection_progress()?, 0.);
    source.runtime.resources.motions.attack.damage_reaction = 1;
    fixed_hit(&mut target, 24)?;
    target.apply_state_notification(None)?;
    target.runtime.physics.axes[2].position = 30.;
    strike(&mut source, &mut target, &rules, false)?;
    assert_eq!(target.runtime.pending_request().unwrap().arguments[1], 0);
    target.apply_state_notification(None)?;
    assert_eq!(target.runtime.action.damage_phase, DamagePhase::Impact);
    assert_eq!(target.runtime.pvp_standing_protection_progress()?, 0.);
    target.runtime.physics.axes[2].position = 0.;
    strike(&mut source, &mut target, &rules, false)?;
    target.apply_state_notification(None)?;
    assert_eq!(target.runtime.action.state, CharacterState::Damage);
    assert_eq!(target.runtime.pvp_standing_protection_progress()?, 0.);
    Ok(())
}
