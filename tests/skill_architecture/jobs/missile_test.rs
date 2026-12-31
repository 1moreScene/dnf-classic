//! 以真实 05 进入同一施法实例，确认 15h 的创建、运动参数、消费与副本去重。
use crate::{
    character::{
        StateRequest, casting::Casting, movement::MovementDirection,
        runtime_resources::ActionOutput, state::CharacterState,
    },
    jobs::player::PlayerCharacter,
};
use anyhow::Result;
use dnf_protocol::peer::PassiveObjectPacket;
use dnf_pvf::Archive;
const OWNER: [u16; 2] = [0x111, 7];

/// 同版角色以实际技能时间准备，测试不另设施法时长。
fn actor(a: &Archive, remote: bool, dir: MovementDirection) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 3, [330., 230., 0.], 2, 0, 60, 1)?;
    p.install_skills(a, &[[11, 1]])?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.skill_environment.controlling = !remote;
    p.skill_environment.network_identity = Some(OWNER);
    p.runtime.resources.facing = dir;
    p.objects.install_scene(OWNER, remote, [].into());
    let skill = &p.runtime.skills.skills[&11];
    let m = &mut p.skill_environment.modifier;
    let args = Casting::arguments(11, skill.casting_time(m), skill.static_data(0, Some(m)), 0);
    for arguments in [args.to_vec(), vec![1]] {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(p)
}

/// 74E29E 主体负责准备语音，副本在接收物件前不生成弹体。误报后仍能重放原包一次。
#[test]
fn missile_single_factory_ownership_and_replay() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for dir in [MovementDirection::Left, MovementDirection::Right] {
        let mut local = actor(&a, false, dir)?;
        let mut copy = actor(&a, true, dir)?;
        for p in [&local, &copy] {
            assert_eq!(p.runtime.resources.outputs.iter().filter(|x|matches!(x,ActionOutput::StatusLoop(s,18) if s=="R_WZ_MAGIC_MISSILE_READY")).count(),1);
            assert!(!p.runtime.resources.outputs.iter().any(
                |x| matches!(x,ActionOutput::SoundResource(s) if s=="R_WZ_MAGIC_MISSILE_READY")
            ));
        }
        assert!(copy.objects.instances.is_empty());
        let mut messages = Vec::new();
        local.objects.publish_creations(0, &mut messages)?;
        assert_eq!(messages.len(), 1);
        let packet = PassiveObjectPacket::decode_body(&messages[0].body)?;
        assert_eq!(packet.owner, OWNER);
        assert_eq!(packet.index, 23007);
        assert_eq!(packet.motion.right, dir == MovementDirection::Right);
        assert!(local.receive_passive(packet.clone()).is_err());
        let mut wrong = packet.clone();
        wrong.owner[1] += 1;
        assert!(copy.receive_passive(wrong).is_err());
        let mut wrong = packet.clone();
        wrong.motion.pitch = 1;
        assert!(copy.receive_passive(wrong).is_err());
        assert!(copy.objects.instances.is_empty());
        copy.receive_passive(packet.clone())?;
        assert!(copy.receive_passive(packet).is_err());
        assert_eq!(copy.objects.instances.len(), 1);
        let mut echo = Vec::new();
        copy.objects.publish_creations(0, &mut echo)?;
        assert!(echo.is_empty());
    }
    Ok(())
}
