//! 从状态 19 同时触发两个后续技能，检查技能优先级、同号重入与残影停止时刻。
use super::*;
use crate::{
    character::StateRequest,
    combat::{character_hit::HitCharacter, hit_receive::HitCallback},
    input::BindingInputContext,
    jobs::{gunner::at_ranger_sonic, player::PlayerCharacter},
    skill::{SkillDataSource, SkillModification},
};
use anyhow::Context;

/// 男女角色均从各自 SKL 注册回旋、踢技、劫击和浮空弹。
fn actor(archive: &Archive, job: u8, learned: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(archive, job, [300., 300., 0.], 0, 0, 60, 1)?;
    p.particles.quality = 2;
    p.runtime.network_identity = Some([0x111, 10000]);
    p.install_skills(
        archive,
        &[[3, 5], [7, 5], [32, u8::from(learned)], [35, 1], [47, 5]],
    )?;
    for (slot, id) in [3, FAST_KNEE, at_ranger_sonic::ID, LIFT_SHOT]
        .into_iter()
        .enumerate()
    {
        let entries = &mut p.runtime.skill_input.entries;
        let index = entries
            .iter()
            .position(|&value| value == Some(id))
            .context("未登记枪手输入")?;
        entries.swap(slot, index);
    }
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 通过真实按键采样，劫击的 Z 指令可与踢击快捷键在同一帧匹配。
fn sample(p: &mut PlayerCharacter, now: i32, slots: &[usize], command: bool) -> Result<()> {
    let mut keys = BindingInputContext::default();
    let b = &mut p.skill_environment.bindings;
    for &slot in slots {
        keys.primary.set_key(b.shortcuts[slot], true);
    }
    keys.primary.set_key(b.keys[&4].key, command);
    let held = b.sample(&mut keys, &mut p.runtime, true);
    p.update(now, &held, None)
}

/// 在接收前保存原请求，核对 05h 确认。
fn press(p: &mut PlayerCharacter, now: i32, slot: usize, command: bool) -> Result<StateRequest> {
    sample(p, now, &[slot], command)?;
    let request = p
        .runtime
        .pending_request()
        .cloned()
        .with_context(|| format!("未发起枪手状态请求，时刻 {now}，槽 {slot}"))?;
    p.apply_local_notifications()?;
    assert!(p.runtime.queue.pending.is_none());
    Ok(request)
}

/// 多个快捷键同时按下只选择最前面的槽。该槽未开放时不能改用后面的劫击。
#[test]
fn fast_knee_shortcut_priority() -> Result<()> {
    let archive = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for job in [2, 5] {
        let mut p = actor(&archive, job, false)?;
        press(&mut p, 1, 0, false)?;
        p.hit_notification(HitCallback::Attacker, false)?;
        let mp = p.usage.mp.value;
        sample(&mut p, 2, &[1, 2], false)?;
        assert!(p.runtime.pending_request().is_none());
        assert_eq!(p.usage.mp.value, mp);
        assert!(p.runtime.skills.skills[&at_ranger_sonic::ID].enabled_for_state);
        assert!(!p.runtime.skills.skills[&at_ranger_sonic::ID].isInCoolTime(2));
    }
    Ok(())
}

/// 回旋命中后同时按踢击快捷键和劫击指令，只能消耗先通过的技能。三重控制开启时继续接浮空弹。
#[test]
fn fast_knee_followup_priority() -> Result<()> {
    let archive = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for job in [2, 5] {
        for learned in [false, true] {
            let mut p = actor(&archive, job, learned)?;
            let start = press(&mut p, 1, 0, false)?;
            assert_eq!(
                start.state.job::<GunnerState>(),
                Some(GunnerState::Windmill)
            );
            p.hit_notification(HitCallback::Attacker, false)?;
            assert!(p.runtime.skills.skills[&at_ranger_sonic::ID].enabled_for_state);
            assert_eq!(
                p.runtime.skills.skills[&FAST_KNEE].enabled_for_state,
                learned
            );
            let next = press(&mut p, 2, 1, true)?;
            let expected = if learned {
                GunnerState::FastKnee
            } else {
                GunnerState::AirRaid
            };
            assert_eq!(next.state.job::<GunnerState>(), Some(expected));
            assert!(next.arguments.is_empty());
            assert_eq!(
                p.runtime.skills.skills[&FAST_KNEE].isInCoolTime(2),
                learned
            );
            assert_eq!(
                p.runtime.skills.skills[&at_ranger_sonic::ID].isInCoolTime(2),
                !learned
            );
            if learned {
                assert!(p.effects.frame_afterimages.is_some());
                let shot = press(&mut p, 3, 3, false)?;
                assert_eq!(
                    shot.state.job::<GunnerState>(),
                    Some(GunnerState::NormalAttackSkill)
                );
                assert_eq!(shot.arguments, [1, LIFT_SHOT]);
                assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
                assert!(p.effects.frame_afterimages.is_some());
            }
        }
    }
    Ok(())
}

/// 重新进入同号动作时清除上次三重控制的续招许可，旧残影按原 240 毫秒淡出。
#[test]
fn fast_knee_reentry_and_modifiers() -> Result<()> {
    let archive = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for job in [2, 5] {
        let mut p = actor(&archive, job, true)?;
        press(&mut p, 1, 0, false)?;
        let request = press(&mut p, 2, 1, false)?;
        let attack = &p.runtime.resources.motions.attack;
        let (bonus, fixed, duration) = (
            attack.damage_bonus,
            attack.damage,
            attack.active_status[0].duration,
        );
        let frames = p
            .effects
            .frame_afterimages
            .as_ref()
            .context("未保留回旋帧")?;
        assert_eq!(frames.visible(&p.runtime).count(), 1);
        let skill = &p.runtime.skills.skills[&FAST_KNEE];
        let deltas = [(2, 17), (3, 2), (4, 123), (5, 31), (1, 6)];
        let [probability, level, time, scale, speed] =
            deltas.map(|(column, amount)| skill.level_data(column, skill.level, None) + amount);
        assert_eq!(time, duration + 123);
        p.skill_environment.modifier.slots[9]
            .equipment
            .extend(deltas.map(|(index, amount)| SkillModification {
                job: i32::from(job),
                skill: FAST_KNEE,
                mode: 14,
                source: SkillDataSource::LevelInfo,
                index,
                operation: 0,
                amount,
            }));
        let owner = p.skill_environment.modifier.clone();
        p.receive_state(&request)?;
        assert_eq!(p.skill_environment.modifier, owner);
        let attack = &p.runtime.resources.motions.attack;
        assert!(attack.damage_bonus < bonus);
        assert_eq!(attack.damage, fixed);
        assert_eq!(
            attack.active_status[0].probability,
            probability as f32 * 0.1
        );
        assert_eq!(attack.active_status[0].level, level);
        assert_eq!(attack.active_status[0].duration, time);
        assert_eq!(attack.hit_scale, scale as f32 * 0.01);
        assert_eq!(
            p.runtime.movement.rate_multipliers,
            [speed as f32 * 0.01 + 1.; 2]
        );
        assert_eq!(attack.stuck, 0.);
        p.update(3, &Default::default(), None)?;
        assert!(!p.runtime.skills.skills[&LIFT_SHOT].enabled_for_state);
        p.update(241, &Default::default(), None)?;
        assert!(p.effects.frame_afterimages.is_some());
        p.update(242, &Default::default(), None)?;
        assert!(p.effects.frame_afterimages.is_none());
    }
    Ok(())
}

/// 先保留踢击和待确认的浮空弹，再投递损坏的 28。拒绝不能影响旧动作或吞掉下一次确认。
#[test]
fn invalid_shot_keeps_knee_and_pending_request() -> Result<()> {
    let archive = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for job in [2, 5] {
        let mut p = actor(&archive, job, true)?;
        press(&mut p, 1, 0, false)?;
        p.hit_notification(HitCallback::Attacker, false)?;
        let knee = press(&mut p, 2, 1, true)?;
        sample(&mut p, 3, &[3], false)?;
        let queue = p.runtime.queue.clone();
        let shot = p.runtime.pending_request().cloned().context("缺少浮空弹请求")?;
        assert_eq!(shot.state.job::<GunnerState>(), Some(GunnerState::NormalAttackSkill));
        let mp = p.usage.mp.value;
        let motion = p.runtime.resources.current_motion().unwrap().0;
        for arguments in [vec![], vec![1], vec![1, FAST_KNEE], vec![1, LIFT_SHOT, 0]] {
            assert!(p.receive_state(&StateRequest {arguments, ..shot.clone()}).is_err());
            assert_eq!(p.runtime.queue, queue);
            assert_eq!(p.runtime.action.state, knee.state);
            assert_eq!(p.runtime.resources.current_motion().unwrap().0, motion);
            assert!(p.effects.frame_afterimages.is_some());
            assert_eq!(p.usage.mp.value, mp);
        }
        p.apply_local_notifications()?;
        assert!(p.runtime.pending_request().is_none());
        assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
        assert_eq!(p.usage.mp.value, mp);
    }
    Ok(())
}
