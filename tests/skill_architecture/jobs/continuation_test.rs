//! 同一状态编号的两种蓄力和蓝拳派生，均通过正式技能预览、05 与 1A 接口检查。
use crate::{
    character::{StateRequest, skill_use::SkillShortcut, state::CharacterState},
    jobs::{
        mage::MageState,
        player::PlayerCharacter,
        priest::{CNPriest, PriestState},
    },
};
use anyhow::Result;
use dnf_protocol::peer::SkillEffectPacket;
use dnf_pvf::Archive;

const OWNER: [u16; 2] = [0x121, 4];

/// 用本版技能表分别准备战斗法师及蓝拳圣使。武器离手仍走职业原允许位刷新。
fn actor(a: &Archive, job: u8, remote: bool) -> Result<PlayerCharacter> {
    let mut p = if job == 3 {
        let mut p = PlayerCharacter::load_job(a, 3, [330., 230., 0.], 2, 0, 60, 3)?;
        p.install_skills(a, &[[14, 5], [68, 1]])?;
        p
    } else {
        let mut p = PlayerCharacter::load_job(a, 4, [400., 230., 0.], 3, 0, 60, 2)?;
        p.install_skills(a, &[[13, 1], [14, 10], [17, 10], [30, 1], [78, 1], [80, 1]])?;
        p.runtime.resources.motions.setCarryWeapon(false);
        p.runtime.refresh_availability(&CNPriest)?;
        p
    };
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.skill_environment.controlling = !remote;
    p.skill_environment.network_identity = Some(OWNER);
    p.objects.install_scene(OWNER, remote, [].into());
    Ok(p)
}

/// 送入原始 05，拒绝、合法接续和打断都走相同入口。
fn enter(p: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 7477B1 共用 HandStrike 状态，跨技能时上一动作已解除。预览只显示和转发本次发动键。
#[test]
fn hand_strike_shared_state_shortcut() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let state = CharacterState::for_job(MageState::HandStrike);
    for remote in [false, true] {
        let mut p = actor(&a, 3, remote)?;
        let mp = p.usage.mp.value;
        for (current, previous) in [(68, 14), (14, 68), (68, 14)] {
            enter(&mut p, state, &[0, current])?;
            for _ in 0..2 {
                let (preview, hold) = p.skill_shortcut(current);
                assert_eq!(
                    preview,
                    if remote {
                        SkillShortcut::Disabled
                    } else {
                        SkillShortcut::InputOnly
                    }
                );
                let hold = hold.unwrap();
                assert!(hold.active);
                assert_eq!(hold.progress, 0.);
                assert!(!p.skill_hold(previous).unwrap().active);
                assert_eq!(p.usage.mp.value, mp);
                assert!(p.runtime.queue.unsent().is_none());
            }
        }
        enter(&mut p, CharacterState::Standing, &[])?;
        for id in [14, 68] {
            assert!(!p.skill_hold(id).unwrap().active);
        }
        assert!(enter(&mut p, state, &[1, 0]).is_err());
    }
    Ok(())
}

/// 7614C8 只有观察席当前零段可接收合法单精度频率。身份错、阶段错与畸形数据均不可接收。
#[test]
fn jab_frequency_seat_replay_and_stale_phase() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let state = CharacterState::for_job(PriestState::MachineGunJab);
    for remote in [false, true] {
        let mut p = actor(&a, 4, remote)?;
        let mp = p.usage.mp.value;
        let packet = |skill: u8, rate: f32| SkillEffectPacket {
            identity: OWNER,
            skill,
            data: rate.to_le_bytes(),
        };
        assert!(enter(&mut p, state, &[1]).is_err());
        enter(&mut p, state, &[0])?;
        assert!(enter(&mut p, state, &[0]).is_err());
        assert!(enter(&mut p, state, &[2]).is_err());
        assert!(!p.receive_machine_jab(packet(77, 3.125))?);
        for rate in [-1., f32::NAN, f32::INFINITY] {
            assert!(!p.receive_machine_jab(packet(78, rate))?);
        }
        let mut other = packet(78, 3.125);
        other.identity[1] += 1;
        assert!(!p.receive_machine_jab(other)?);
        for _ in 0..2 {
            assert_eq!(p.receive_machine_jab(packet(78, 3.125))?, remote);
            assert!(p.take_machine_jab().is_none());
        }
        enter(&mut p, state, &[1])?;
        assert!(!p.receive_machine_jab(packet(78, 3.125))?);
        assert!(enter(&mut p, state, &[1]).is_err());
        enter(&mut p, state, &[2])?;
        enter(&mut p, CharacterState::Standing, &[])?;
        assert!(!p.receive_machine_jab(packet(78, 3.125))?);
        assert!(enter(&mut p, state, &[2]).is_err());
        assert_eq!(p.usage.mp.value, mp);
    }
    Ok(())
}
