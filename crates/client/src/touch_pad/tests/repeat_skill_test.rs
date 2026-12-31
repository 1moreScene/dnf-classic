//! 已施放技能的追加输入沿用真实技能环、独立键和绑定表。触点不会直接改写角色的技能状态。
use super::{Result, spitfire::Fingers};
use dnf_game::{
    character::{
        StateRequest,
        state::{CharacterState, JumpMode, JumpPhase},
    },
    jobs::{fighter::FighterState, mage::MageState, player::PlayerCharacter},
};
use dnf_pvf::Archive;

/// 直接使用当前战斗席的技能和背包，跳跃技能从真实腾空动作开始。
fn actor(pvf: &Archive, id: i32) -> Result<PlayerCharacter> {
    let (job, weapon, grow) = match id {
        67 => (1, 0, 1),
        98 => (3, 4, 4),
        _ => (1, 0, 3),
    };
    let mut p = PlayerCharacter::load_job(pvf, job, [400., 230., 0.], weapon, 0, 60, grow)?;
    let levels: &[[u8; 2]] = match id {
        98 => &[[91, 1], [98, 1], [86, 1]],
        67 => &[[67, 1], [42, 5], [12, 5], [15, 1], [16, 1]],
        _ => &[[64, 1], [77, 1]],
    };
    p.install_skills(pvf, levels)?;
    let owner = [0x111, 7];
    p.runtime.network_identity = Some(owner);
    p.objects.install_scene(owner, false, [].into());
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 50,
            ..Default::default()
        });
    p.update(0, &Default::default(), None)?;
    if matches!(id, 64 | 98) {
        p.runtime.physics.axes[2].position = 140.;
        p.receive_state(&StateRequest {
            state: CharacterState::Jump,
            arguments: JumpPhase::Airborne.arguments(JumpMode::Normal, 0),
            priority: 1,
            sent: false,
        })?;
        p.update(5, &Default::default(), None)?;
    }
    Ok(p)
}

/// 快捷栏先查询实际许可，再将按下和松开的触点经正式设备送入动作。
fn tick(p: &mut PlayerCharacter, f: &mut Fingers, id: i32, now: i32, tap: bool) -> Result<()> {
    f.sync(p, id);
    if tap {
        f.skill(true, false);
        f.skill(false, false);
    }
    let ctx = f.sample(p, None, None);
    let held = p
        .skill_environment
        .bindings
        .sample(ctx, &mut p.runtime, true);
    p.update(now, &held, None)?;
    p.apply_local_notifications()
}

/// 冷却中的二次按键必须能连打街头风暴并在毒雾有效期内引爆，退出后禁止继续输入。
#[test]
fn brawler_repeat_skill_touches() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for direct in [true, false] {
        for id in [77, 64] {
            let mut p = actor(&pvf, id)?;
            let mut fingers = Fingers::for_job(direct, 1);
            let before = p.usage.mp.value;
            tick(&mut p, &mut fingers, id, 10, true)?;
            assert!(p.usage.mp.value < before);
            let time = if id == 64 { 1810 } else { 20 };
            for now in (20..=time).step_by(10) {
                tick(&mut p, &mut fingers, id, now, false)?;
                if id == 64 && now == 100 {
                    assert!(p.shortcut_status(id, 0).reason.is_some());
                }
            }
            let (paid, uses) = (p.usage.mp.value, p.usage.counted_skill_uses);
            assert!(p.runtime.skills.skills[&id].isInCoolTime(time));
            assert_eq!(p.shortcut_status(id, 0).reason, None);
            if id == 64 {
                let x = p.runtime.physics.axes[0].position;
                p.runtime.physics.axes[0].position += 4000.;
                assert!(p.shortcut_status(id, 0).reason.is_some());
                p.runtime.physics.axes[0].position = x;
                tick(&mut p, &mut fingers, id, 1820, true)?;
                assert_eq!(
                    p.runtime.action.state.job::<FighterState>(),
                    Some(FighterState::PoisonMistExplosion)
                );
            } else {
                for now in (30..=260).step_by(10) {
                    tick(&mut p, &mut fingers, id, now, matches!(now, 30 | 90 | 150))?;
                }
                assert!(
                    p.runtime
                        .resources
                        .current_motion()
                        .unwrap()
                        .1
                        .speed_percent
                        > 100.
                );
            }
            assert_eq!(p.usage.mp.value, paid);
            assert_eq!(p.usage.counted_skill_uses, uses);
            p.receive_state(&StateRequest {
                state: CharacterState::Standing,
                arguments: vec![],
                priority: 1,
                sent: false,
            })?;
            assert!(p.shortcut_status(id, 0).reason.is_some());
        }
    }
    Ok(())
}

/// 千莲怒放只有投种结束后才能追加。旋转扫把只在自转攻击阶段接受追加，前摇保持锁定。
#[test]
fn flower_and_broom_repeat_windows() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for id in [67, 98] {
        let mut p = actor(&pvf, id)?;
        let mut fingers = Fingers::for_job(true, p.skill_environment.job as u8);
        tick(&mut p, &mut fingers, id, 10, true)?;
        assert!(p.shortcut_status(id, 0).reason.is_some());
        let time = if id == 67 { 3180 } else { 20 };
        for now in (20..=time).step_by(10) {
            tick(&mut p, &mut fingers, id, now, false)?;
        }
        if id == 98 {
            p.receive_state(&StateRequest {
                state: CharacterState::for_job(MageState::BroomSpin),
                arguments: vec![1],
                priority: 1,
                sent: false,
            })?;
        }
        let (paid, uses) = (p.usage.mp.value, p.usage.counted_skill_uses);
        assert!(p.runtime.skills.skills[&id].isInCoolTime(time));
        assert_eq!(p.shortcut_status(id, 0).reason, None);
        tick(&mut p, &mut fingers, id, time + 10, true)?;
        assert_eq!(p.usage.mp.value, paid);
        assert_eq!(p.usage.counted_skill_uses, uses);
    }
    Ok(())
}
