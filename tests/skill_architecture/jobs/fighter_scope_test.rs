//! 复用同一组公开接收入口，在真实职业与房间中核对阶段、受体、参数长度和重复消息。
use crate::{
    character::{StateRequest, state::CharacterState},
    global::network::GetObjectId,
    jobs::{fighter::FighterState, player::PlayerCharacter},
};
use anyhow::Result;
use dnf_protocol::peer::{
    SkillEffectPacket, SkillTargetPacket, StationaryObjectPacket, passive_network,
};
use dnf_pvf::Archive;

const OWNER: [u16; 2] = [0x111, 7];
const OTHER: [u16; 2] = [0x111, 8];

/// 创建持有正式技能和职业实例的角色。网络所属、控制席和场景使用同一真实身份。
fn actor(growth: u8, learned: &[[u8; 2]], local: bool) -> Result<PlayerCharacter> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut p = PlayerCharacter::load_job(&a, 1, [300., 220., 0.], 0, 0, 60, growth)?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = local;
    p.runtime.physics.locally_controlled = local;
    p.skill_environment.controlling = local;
    p.objects.install_scene(OWNER, !local, [].into());
    p.install_skills(&a, learned)?;
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 职业入口只在已确认的状态内解释后续消息，未发送按键时不走本机技能消费。
fn enter(p: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 78 的 1A 只能在同一施放者准备 12 时受理，错误宽度、同席、重复及中断后迟到的通知均不得重开准备。
#[test]
fn fighter_scope_charge_confirmation() -> Result<()> {
    for local in [false, true] {
        let mut p = actor(1, &[[12, 1], [78, 1]], local)?;
        let charge = SkillEffectPacket {
            identity: OWNER,
            skill: 78,
            data: [],
        };
        assert!(!p.receive_empty_skill_effect(charge)?);
        enter(
            &mut p,
            CharacterState::Casting,
            &[0, 0, 12, 250, 500, 1, 4, 0],
        )?;
        let mp = p.usage.mp.value;
        assert!(!p.receive_empty_skill_effect(SkillEffectPacket {
            identity: OTHER,
            ..charge
        })?);
        assert!(!p.receive_word_skill_effect(SkillEffectPacket {
            identity: OWNER,
            skill: 78,
            data: [0, 0]
        })?);
        assert_eq!(p.receive_empty_skill_effect(charge)?, !local);
        assert!(!p.receive_empty_skill_effect(charge)?);
        assert_eq!(mp, p.usage.mp.value);
        enter(&mut p, CharacterState::Standing, &[])?;
        assert!(!p.receive_empty_skill_effect(charge)?);
        assert_eq!(mp, p.usage.mp.value);
    }
    Ok(())
}

/// 挑衅和龙虎啸的 1A 名单在正常收招后生效，错误来源、重复及换房前的旧名单不得消费。
#[test]
fn fighter_scope_target_lists_across_rooms() -> Result<()> {
    for (growth, skill, targets) in [(3, 44, vec![]), (1, 79, vec![OWNER])] {
        let packet = SkillTargetPacket {
            identity: OWNER,
            skill,
            targets,
        };
        for (leave, full) in [(true, false), (true, true), (false, false)] {
            let mut p = actor(growth, &[[skill, 1]], false)?;
            enter(&mut p, CharacterState::Buff, &[i32::from(skill)])?;
            assert!(!p.receive_skill_targets(packet.clone())?);
            enter(&mut p, CharacterState::Standing, &[])?;
            assert!(!p.receive_skill_targets(SkillTargetPacket {
                identity: OTHER,
                ..packet.clone()
            })?);
            if full {
                p.clear_object_effects()?;
            } else if leave {
                p.leave_room_objects(0)?;
            }
            assert_eq!(p.receive_skill_targets(packet.clone())?, !leave);
            assert!(!p.receive_skill_targets(packet.clone())?);
        }
    }
    Ok(())
}

/// 抛沙参数必须等于当前学习等级。被拒绝的创建不占用编号，成功后相同编号不得重复登记。
#[test]
fn fighter_scope_object_identity_and_level() -> Result<()> {
    let mut q = actor(3, &[[13, 1]], false)?;
    let sand = StationaryObjectPacket {
        owner: Some(OWNER),
        identity: [passive_network(0), 23],
        index: 21004,
        parameter: 1,
        position: [365, 220, 50],
        direction: true.into(),
        data: [],
    };
    assert!(!q.receive_fighter_stationary(sand.clone(), 1)?);
    for rejected in [
        StationaryObjectPacket {
            owner: Some(OTHER),
            ..sand.clone()
        },
        StationaryObjectPacket {
            parameter: 2,
            ..sand.clone()
        },
        StationaryObjectPacket {
            identity: [passive_network(0), u16::MAX],
            ..sand.clone()
        },
    ] {
        assert!(!q.receive_fighter_stationary(rejected, 0)?);
        assert!(q.objects.instances.is_empty());
    }
    assert!(q.receive_fighter_stationary(sand.clone(), 0)?);
    assert!(!q.receive_fighter_stationary(sand.clone(), 0)?);
    assert_eq!(q.objects.instances.len(), 1);
    let object = &q.objects.instances[0];
    assert_eq!(object.peer_id, Some(sand.identity));
    assert_eq!(object.definition.index, u32::from(sand.index));
    assert!(object.attack.is_some());
    Ok(())
}

/// 05 的组合键按原位宽拆分。两个独立 WORD 必须各自可转换，不能截断后取作目标。
#[test]
fn fighter_scope_grab_arguments() -> Result<()> {
    use FighterState::*;
    let p = actor(
        4,
        &[[9, 1], [49, 1], [62, 1], [63, 1], [87, 1], [89, 1]],
        false,
    )?;
    let target = [0xf012, 0x4567];
    let key = GetObjectId(target) as i32;
    let [net, id] = target.map(i32::from);
    let cases = [
        (Suplex, vec![key, 1], vec![key, 2]),
        (ThrowEnemy, vec![0, key], vec![1, key]),
        (HoldUp, vec![1, key], vec![0, key]),
        (Typhoon, vec![1, key], vec![2, key]),
        (SuplexCyclone, vec![2, key, 0], vec![1, key, 0]),
        (LegSuplex, vec![0, net, id], vec![0, net, -1]),
        (GrabExplosion, vec![1, net, id], vec![1, 65536, id]),
        (Mount, vec![0, key, 1], vec![0, key, 2]),
    ];
    for (action, mut args, invalid) in cases {
        let state = CharacterState::for_job(action).native_code() as u8;
        assert_eq!(
            p.peer_grab_request(state, &args),
            Some(target),
            "{action:?}"
        );
        assert_eq!(p.peer_grab_request(state, &invalid), None, "{action:?}");
        assert_eq!(
            p.peer_grab_request(state, &args[..args.len() - 1]),
            None,
            "{action:?}"
        );
        args.push(0);
        assert_eq!(p.peer_grab_request(state, &args), None, "{action:?}");
    }
    Ok(())
}

/// 4E8D23 的背包重启资格来自第二次准备。原地、换房、离场分别从相同出手帧取一次。
#[test]
fn fighter_scope_repeat_cooldown_across_rooms() -> Result<()> {
    use dnf_protocol::{avatar::Cell, inventory::Item};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let cell = Cell { slot: 3, id: 6001 };
    let item = catalog.1.stackables[&cell.id]
        .projectile
        .as_deref()
        .unwrap();
    let mut restart = None;
    for (leave, full) in [(false, false), (true, false), (true, true)] {
        let mut p = actor(3, &[[43, 1]], true)?;
        p.skill_environment.inventory.observe(&Item {
            slot: cell.slot,
            id: cell.id,
            additional: 2,
            ..Default::default()
        });
        enter(&mut p, CharacterState::Buff, &[43])?;
        enter(&mut p, CharacterState::Standing, &[])?;
        assert!(p.prepare_throw(&a, cell, item)?);
        p.apply_local_notifications()?;
        let mut first = false;
        for now in (5..2000).step_by(5) {
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
            if restart == Some(now) {
                assert!(first && leave);
                if full {
                    p.clear_object_effects()?;
                } else {
                    p.leave_room_objects(now)?;
                }
                assert_eq!(p.take_repeated_cooldown(), None);
                break;
            }
            if let Some(id) = p.take_repeated_cooldown() {
                assert!(first && !leave);
                assert_eq!(id, cell.id);
                assert_eq!(p.take_repeated_cooldown(), None);
                restart = Some(now);
                break;
            }
            if let Some(released) = p.release_throw() {
                assert!(!first);
                assert_eq!(released, cell);
                first = true;
            }
        }
        assert!(restart.is_some());
    }
    Ok(())
}
