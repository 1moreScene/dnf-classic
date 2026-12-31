//! 天击和空斩打从正式接收入口开始，分别读原版动作和武器。
use crate::{
    character::{
        StateRequest, movement::MovementDirection, runtime_resources::ActionOutput,
        state::CharacterState,
    },
    jobs::{mage::MageState, player::PlayerCharacter, priest::PriestState},
};
use anyhow::Result;
use dnf_pvf::Archive;

/// 以默认武器和同一技能等级分别构造本席和观察席。
fn actor(a: &Archive, job: u8, remote: bool) -> Result<PlayerCharacter> {
    let (weapon, skill, passive) = if job == 3 { (1, 12, 34) } else { (0, 1, 6) };
    let mut p = PlayerCharacter::load_job(a, job, [330., 230., 0.], weapon, 0, 60, 0)?;
    p.install_skills(a, &[[skill, 5], [passive, 1]])?;
    p.runtime.network_identity = Some([0x111, 7]);
    p.objects.install_scene([0x111, 7], remote, [].into());
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.skill_environment.controlling = !remote;
    p.runtime.resources.facing = MovementDirection::Right;
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 收取原状态和完整参数，保留公共重入与拒绝路径。
fn enter(p: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}
/// 取职业从正式动作入口发出的声音，不重放事件。
fn voice_count(p: &PlayerCharacter, tag: &str) -> usize {
    p.runtime
        .resources
        .outputs
        .iter()
        .filter(|o| matches!(o, ActionOutput::SoundResource(name) if name == tag))
        .count()
}

/// 74755E、73C534 验证起手、第一帧、重入、打断与错参。观察席不另采样本地纵向。
#[test]
fn upper_swing_owner_and_observer() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let action = CharacterState::for_job(MageState::UpperSwing);
    for remote in [false, true] {
        let mut p = actor(&a, 3, remote)?;
        p.update(0, &Default::default(), None)?;
        let initial = p.usage.mp.value;
        assert!(enter(&mut p, action, &[]).is_err());
        assert!(enter(&mut p, action, &[4]).is_err());
        p.runtime.resources.input_directions[1] = MovementDirection::Down;
        enter(&mut p, action, &[12])?;
        p.runtime.resources.input_directions[1] = MovementDirection::Up;
        enter(&mut p, action, &[12])?;
        if !remote {
            assert_eq!(p.runtime.movement.directions[1], MovementDirection::Up);
        }
        assert_eq!(voice_count(&p, "HEAVEN_HIT_MOVE"), 2);
        assert_eq!(voice_count(&p, "WZ_HEAVEN_HIT"), 0);
        let onset = p
            .runtime
            .resources
            .motions
            .getCurrentAnimation()
            .unwrap()
            .1
            .GetFrameStartTime(1);
        p.update(onset + 1, &Default::default(), None)?;
        if !remote {
            assert_eq!(p.runtime.movement.directions[1], MovementDirection::Down);
        }
        p.update(onset + 2, &Default::default(), None)?;
        assert_eq!(voice_count(&p, "WZ_HEAVEN_HIT"), usize::from(!remote));
        enter(&mut p, action, &[12])?;
        enter(&mut p, CharacterState::Standing, &[])?;
        p.update(onset * 2 + 4, &Default::default(), None)?;
        assert_eq!(voice_count(&p, "WZ_HEAVEN_HIT"), usize::from(!remote));
        assert!(
            !p.effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.ends_with("upperswing.ani"))
        );
        assert_eq!(p.usage.mp.value, initial);
    }
    Ok(())
}
/// 76C858、7621A1 取第三帧时持用的实际武器。离手拒绝发生在旧动作退出前。
#[test]
fn antiair_upper_late_weapon_and_interrupt() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let (_, chr) = dnf_pvf::character::Document::for_job(&a, 4)?;
    let action = CharacterState::for_job(PriestState::AntiairUpper);
    for remote in [false, true] {
        let mut p = actor(&a, 4, remote)?;
        let attached = |p: &PlayerCharacter| {
            p.effects
                .animations
                .iter()
                .filter(|e| e.attached && e.path.contains("antiairupper/"))
                .map(|e| e.scale)
                .collect::<Vec<_>>()
        };
        let mp = p.usage.mp.value;
        assert!(enter(&mut p, action, &[1]).is_err());
        enter(&mut p, action, &[])?;
        assert!(attached(&p).is_empty());
        p.change_weapon(&a, &chr, 4)?;
        let onset = p
            .runtime
            .resources
            .motions
            .getCurrentAnimation()
            .unwrap()
            .1
            .GetFrameStartTime(3);
        p.update(onset + 1, &Default::default(), None)?;
        assert_eq!(attached(&p), [0.86; 2]);
        p.runtime.resources.motions.setCarryWeapon(false);
        assert!(enter(&mut p, action, &[]).is_err());
        assert_eq!(attached(&p), [0.86; 2]);
        p.runtime.resources.motions.setCarryWeapon(true);
        enter(&mut p, action, &[])?;
        assert!(attached(&p).is_empty());
        enter(&mut p, CharacterState::Standing, &[])?;
        p.update(onset * 2 + 3, &Default::default(), None)?;
        assert!(attached(&p).is_empty());
        assert_eq!(p.usage.mp.value, mp);
    }
    Ok(())
}

/// 73B088 只消费本次前冲攻击的有效接触。龙花霸已学时未命中也跳过失衡。
#[test]
fn mage_dash_actor_contact_and_reset() -> Result<()> {
    use crate::combat::{character_hit::HitCharacter, hit_receive::HitCallback};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (learned, stuck, reset, fall) in [
        (false, true, false, true),
        (false, false, false, false),
        (false, false, true, true),
        (true, true, false, false),
    ] {
        let mut p = actor(&a, 3, false)?;
        if learned {
            p.install_skills(&a, &[[1, 1], [12, 5]])?;
        }
        enter(&mut p, CharacterState::DashAttack, &[])?;
        p.hit_notification(HitCallback::AttackerBefore, false)?;
        assert_eq!(voice_count(&p, "WZ_DASH_HIT"), 0);
        p.hit_notification(HitCallback::Attacker, stuck)?;
        assert_eq!(voice_count(&p, "WZ_DASH_HIT"), usize::from(!stuck));
        if reset {
            enter(&mut p, CharacterState::DashAttack, &[])?;
        }
        let mut tumbled = false;
        for now in (10..1200).step_by(10) {
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
            if p.runtime.action.state.job::<MageState>() == Some(MageState::Tumble) {
                tumbled = true;
                break;
            }
            if p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        assert_eq!(
            tumbled, fall,
            "learned={learned} stuck={stuck} reset={reset}"
        );
    }
    Ok(())
}
