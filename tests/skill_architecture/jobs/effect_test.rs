//! 施法者的 1A 单字节技能与名单通知走各自接收入口。错席、重复和越段均在原阶段检查。
use crate::{
    character::{StateRequest, state::CharacterState},
    jobs::{player::PlayerCharacter, priest::PriestState},
};
use anyhow::Result;
use dnf_protocol::peer::{SkillEffectPacket, SkillTargetPacket};
use dnf_pvf::Archive;
const ID: [u16; 2] = [0x111, 2];
/// 用当前版本的角色、职业及同一个网络身份分别模拟控制席和观察席。
fn actor(a: &Archive, job: u8, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [0.; 3], 2, 0, 60, if job == 3 { 3 } else { 1 })?;
    if job == 3 {
        p.install_skills(a, &[[84, 1]])?;
    } else {
        p.install_skills(a, &[[26, 1]])?;
    }
    p.runtime.network_identity = Some(ID);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.skill_environment.controlling = !remote;
    p.skill_environment.network_identity = Some(ID);
    p.objects.install_scene(ID, remote, [].into());
    Ok(p)
}
/// 739F2D。非法阶级、错误身份和重复通知不能改写当前有效阶级。
#[test]
fn groove_byte_identity_and_stage() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for remote in [true, false] {
        let mut p = actor(&a, 3, remote)?;
        let signal = |skill, value| SkillEffectPacket {
            skill,
            identity: ID,
            data: [value],
        };
        let mut other = signal(84, 1);
        other.identity[1] += 1;
        assert!(!p.receive_skill_effect(other)?);
        assert!(!p.receive_skill_effect(signal(84, 7))?);
        assert!(!p.receive_skill_effect(signal(97, 1))?);
        assert_eq!(p.receive_skill_effect(signal(84, 1))?, remote);
        assert!(!p.receive_skill_effect(signal(84, 1))?);
        assert_eq!(p.receive_skill_effect(signal(84, 6))?, remote);
        assert_eq!(p.receive_skill_effect(signal(84, 0))?, remote);
        assert!(!p.receive_skill_effect(signal(84, 0))?);
    }
    Ok(())
}
/// 771BF9、764D84。错误身份、错序与重复名单不消费期望阶段，合法恢复只产生一次。
#[test]
fn heal_wind_phase_rejection_preserves_delivery() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut p = actor(&a, 4, true)?;
    let state = CharacterState::for_job(PriestState::HealWind);
    for phase in [0, 1] {
        p.receive_state(&StateRequest {
            state,
            arguments: vec![phase],
            priority: 1,
            sent: true,
        })?;
    }
    assert!(p.runtime.damage.delayed.is_empty());
    let list = SkillTargetPacket {
        identity: ID,
        skill: 26,
        targets: vec![ID],
    };
    let recover = list.heal_wind_message(0)?;
    let guard = list.heal_wind_message(1)?;
    let finish = SkillTargetPacket {
        identity: ID,
        skill: 26,
        targets: vec![],
    }
    .heal_wind_message(2)?;
    let wrong = SkillTargetPacket {
        identity: [0x111, 3],
        skill: 26,
        targets: vec![[0x111, 3]],
    }
    .heal_wind_message(0)?;
    assert!(!p.receive_priest_blessing(&wrong.body)?);
    assert!(!p.receive_priest_blessing(&guard.body)?);
    assert!(p.receive_priest_blessing(&recover.body)?);
    assert_eq!(p.runtime.damage.delayed.len(), 1);
    assert!(!p.receive_priest_blessing(&recover.body)?);
    assert!(!p.receive_priest_blessing(&finish.body)?);
    assert!(p.receive_priest_blessing(&guard.body)?);
    assert!(!p.receive_priest_blessing(&guard.body)?);
    assert!(p.receive_priest_blessing(&finish.body)?);
    assert!(!p.receive_priest_blessing(&finish.body)?);
    assert_eq!(p.runtime.damage.delayed.len(), 1);
    assert!(p.take_blessing_packets().is_empty());
    Ok(())
}
