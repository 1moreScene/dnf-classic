//! 从角色公共入口核对枪手的武器预览、所有者、重算、追射和抓取确认。
use crate::{
    character::{StateRequest, state::CharacterState},
    jobs::player::PlayerCharacter,
};
use anyhow::Result;
use dnf_pvf::Archive;

/// 与正式职业装载共用项目中的同一份原档。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 为两席独立创建角色和场景，允许对象本地号相同。
fn player(
    a: &Archive,
    job: u8,
    weapon: usize,
    growth: u8,
    skills: &[[u8; 2]],
    remote: bool,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [300., 210., 0.], weapon, 0, 60, growth)?;
    let owner = [0x111, 11];
    p.runtime.network_identity = Some(owner);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.skill_environment.network_identity = Some(owner);
    p.skill_environment.controlling = !remote;
    p.objects.install_scene(owner, remote, [].into());
    p.install_skills(a, skills)?;
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 从 05 状态接收入口提交原参数，不提前改动动作或绑定对象。
fn enter(p: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 946D55 实际命中入口只在有伤害、已学追击者的控制席触发一次反击冷却。
#[test]
fn phase6_gunner_crisis_contact() -> Result<()> {
    use crate::{attack::AttackInfo, combat::character_hit::HitCharacter};
    let a = archive()?;
    for job in [2, 5] {
        for remote in [false, true] {
            let mut p = player(&a, job, 0, 3, &[[27, 5], [42, 1]], remote)?;
            let attack = AttackInfo {
                damage: 101.,
                ..Default::default()
            };
            p.runtime
                .skills
                .skills
                .get_mut(&42)
                .unwrap()
                .data
                .level_info[0][0] = 100;
            assert_eq!(p.has_hit_appendages(), !remote);
            p.receive_hit_appendages(&AttackInfo::default(), false)?;
            assert!(!p.runtime.skills.skills[&42].isInCoolTime(0));
            p.receive_hit_appendages(&attack, false)?;
            p.apply_local_notifications()?;
            assert_eq!(p.runtime.skills.skills[&42].isInCoolTime(0), !remote);
            let mp = p.usage.mp.value;
            p.receive_hit_appendages(&attack, false)?;
            p.apply_local_notifications()?;
            assert_eq!(p.usage.mp.value, mp);
            assert!(!p.runtime.skills.skills[&27].isInCoolTime(0));
        }
    }
    Ok(())
}

/// 施法中断丢弃未完成的增益；成功离开才安装强化参数、临时装备和完成音。
#[test]
fn phase6_gunner_buff_commit() -> Result<()> {
    use crate::character::runtime_resources::ActionOutput;
    let a = archive()?;
    for job in [2, 5] {
        for remote in [false, true] {
            let mut p = player(&a, job, 0, 2, &[[46, 1], [60, 1], [62, 1]], remote)?;
            for (id, sound) in [(46, "POWER_UP"), (60, "DEATH_BUFF"), (62, "MIRACLE_BUFF")] {
                enter(&mut p, CharacterState::Buff, &[id])?;
                enter(&mut p, CharacterState::Buff, &[id])?;
                assert!(!p.runtime.common_skills.active(id));
                assert!(p.runtime.skill_effects.launcher_equipment.is_none());
                assert!(
                    !p.runtime
                        .resources
                        .outputs
                        .iter()
                        .any(|v| matches!(v,ActionOutput::SoundResource(s) if s==sound))
                );
                enter(&mut p, CharacterState::Standing, &[])?;
                assert!(p.runtime.common_skills.active(id));
                assert_eq!(
                    p.runtime.skill_effects.launcher_equipment.is_some(),
                    id == 62
                );
                assert_eq!(
                    p.runtime
                        .resources
                        .outputs
                        .iter()
                        .filter(|v| matches!(v,ActionOutput::SoundResource(s) if s==sound))
                        .count(),
                    1
                );
            }
            let skill = &p.runtime.skills.skills[&46];
            let expected = [1, 2, 3, 4].map(|column| skill.level_data(column, skill.level, None));
            assert_eq!(p.robotics(0), Some(expected));
            assert_eq!(p.robotics(skill.level_data(0, skill.level, None) + 1), None);
        }
    }
    Ok(())
}

/// 原 15h 实际发射包只允许同角色观察席消费一次。异主和未知模板不消耗当发资格。
#[test]
fn phase6_gunner_emission_owner() -> Result<()> {
    use dnf_protocol::peer::{PassiveObjectPacket, passive_network};
    let a = archive()?;
    for job in [2, 5] {
        let mut local = player(&a, job, 0, 1, &[], false)?;
        let mut peer = player(&a, job, 0, 1, &[], true)?;
        for p in [&mut local, &mut peer] {
            for _ in 0..2 {
                enter(p, CharacterState::NormalAttack, &[0, 0])?;
            }
        }
        let mut seen = false;
        for now in (1..550).step_by(5) {
            for p in [&mut local, &mut peer] {
                p.update(now, &Default::default(), None)?;
                p.apply_local_notifications()?;
            }
            let Some(packet) = local
                .objects
                .instances
                .iter_mut()
                .find_map(|o| o.take_creation(passive_network(0)))
            else {
                continue;
            };
            let bytes = packet.encode_body()?;
            let decode = || PassiveObjectPacket::decode_body(&bytes);
            let mut wrong = decode()?;
            wrong.owner[1] += 1;
            assert!(peer.receive_passive(wrong).is_err());
            let mut wrong = decode()?;
            wrong.index = u16::MAX;
            assert!(peer.receive_passive(wrong).is_err());
            assert!(local.receive_passive(decode()?).is_err());
            assert!(peer.objects.instances.is_empty());
            peer.receive_passive(decode()?)?;
            assert!(peer.receive_passive(decode()?).is_err());
            assert_eq!(peer.objects.instances.len(), 1);
            assert_eq!(
                peer.objects.instances[0].network_identity(),
                Some(packet.identity)
            );
            seen = true;
            break;
        }
        assert!(seen);
    }
    Ok(())
}

/// 7085C3 仅在同一发射阶段接受一次 43 的队伍表，坏表、错席、错动作不得消耗授权。
#[test]
fn phase6_gunner_mechanic_commands() -> Result<()> {
    use crate::character::casting::Casting;
    use dnf_protocol::peer::SkillTargetPacket;
    let a = archive()?;
    for job in [2, 5] {
        for remote in [false, true] {
            let mut p = player(&a, job, 0, 3, &[[43, 1]], remote)?;
            let identity = p.runtime.network_identity.unwrap();
            let packet = || SkillTargetPacket {
                identity,
                skill: 43,
                targets: vec![identity],
            };
            let skill = &p.runtime.skills.skills[&43];
            let args = Casting::arguments(
                43,
                skill.casting_time(&mut p.skill_environment),
                skill.static_data(0, None),
                1,
            );
            assert!(!p.receive_robot_command(packet(), None));
            enter(&mut p, CharacterState::Casting, &args)?;
            assert!(!p.receive_robot_command(packet(), None));
            enter(&mut p, CharacterState::Casting, &[1])?;
            let mut wrong = packet();
            wrong.identity[1] += 1;
            assert!(!p.receive_robot_command(wrong, None));
            let mut duplicate = packet();
            duplicate.targets.push(identity);
            assert!(!p.receive_robot_command(duplicate, None));
            assert!(!p.receive_robot_command(packet(), Some([0xffff; 2])));
            assert_eq!(p.receive_robot_command(packet(), None), remote);
            assert!(!p.receive_robot_command(packet(), None));
        }
    }
    Ok(())
}
