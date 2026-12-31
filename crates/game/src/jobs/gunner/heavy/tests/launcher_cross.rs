//! 阿尔伯特教授的 2、11、42 在男女枪炮师上分别进入装弹、正常射击和受击召唤。
use super::*;
use crate::{
    attack::AttackInfo,
    character::{skill_use::SkillUseNotification, weapon::GunnerWeapon},
    jobs::{
        basic::BasicJob,
        gunner::{Gunner, mechanic::robots::valid_launch},
    },
};
use dnf_protocol::peer::{
    PassiveObjectPacket, SET_STATE, SetStatePacket, USE_SKILL, UseSkillPacket, passive_network,
};

/// 按本人职业读取 SKL 和 CHR，女漫游与男漫游共用同一受击、召唤和通知验证。
fn cross_player<const GROWTH: u8>(a: &Archive, job: u8, rank: u8, peer: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [500., 300., 0.], 3, 0, 60, GROWTH)?;
    let owner = [0x111, 10000];
    p.runtime.network_identity = Some(owner);
    p.skill_environment.network_identity = Some(owner);
    p.runtime.controlling = !peer;
    p.objects.install_scene(owner, peer, [].into());
    p.install_skills(a, &[[2, rank], [11, rank], [27, 5], [42, rank]])?;
    let n = usize::from(rank - 1);
    for (id, column, value) in [
        (2, 0, 7),
        (2, 1, 53),
        (2, 2, 310),
        (2, 4, 1437),
        (11, 0, 217 + i32::from(rank)),
        (42, 0, 0),
    ] {
        let s = p.runtime.skills.skills.get_mut(&id).unwrap();
        assert_eq!(s.level, i32::from(rank));
        s.data.level_info[column][n] = value;
    }
    let rx = p.runtime.skills.skills.get_mut(&27).unwrap();
    rx.data.level_info[0][4] = 39;
    rx.data.level_info[2][4] = 8625;
    p.runtime.resources.facing = if rank == 1 {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 保存真实角色的 19、05，并交由观察席使用相同等级、状态与参数。
fn relay(local: &mut PlayerCharacter, peer: &mut PlayerCharacter) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut cast = vec![];
    local.apply_notifications(Some(&mut out))?;
    for msg in out {
        match msg.opcode {
            USE_SKILL => {
                let q = UseSkillPacket::decode_body(&msg.body)?;
                assert_eq!(
                    Some([q.network_id, q.object_id]),
                    peer.runtime.network_identity
                );
                peer.receive_skill_use(&SkillUseNotification {
                    skill: q.skill,
                    level: q.level,
                    remaining_mp: q.remaining_mp,
                    run_skill_hooks: q.run_skill_hooks,
                })?;
                cast.push(q.skill);
            }
            SET_STATE => {
                let q = SetStatePacket::decode_body(&msg.body)?;
                peer.receive_state(&StateRequest {
                    state: CharacterState::from_native(q.state.into()),
                    arguments: q.arguments,
                    priority: 0,
                    sent: true,
                })?;
            }
            _ => {}
        }
    }
    Ok(cast)
}

/// 先装冰冻弹再按快速拔枪，用控制端实发的 15 核对两端的手炮子弹和各自余量。
#[test]
fn gunner_launcher_cross_ice_fast_shoot() -> Result<()> {
    ice_fast_shoot::<2>()
}

/// 转职后本职冰冻弹配合偷学快速拔枪，两个等级均按实际枪械核算。
#[test]
fn gunner_spitfire_cross_ice_fast_shoot() -> Result<()> {
    ice_fast_shoot::<4>()
}

/// 机械师的冰冻弹和快速拔枪均由阿尔伯特教授，两端按成长三的原始 SKL 处理。
#[test]
fn gunner_mechanic_cross_ice_fast_shoot() -> Result<()> {
    ice_fast_shoot::<3>()
}

/// 三个转职共用枪械、原始技能参数与对等收发。
fn ice_fast_shoot<const GROWTH: u8>() -> Result<()> {
    ice_fast_shoot_for_job::<GROWTH>(2)
}

/// 女枪炮师学习 2 和 11，双端实测手炮发射冰冻弹和余量。
#[test]
fn at_launcher_cross_ice_fast_shoot() -> Result<()> {
    ice_fast_shoot_for_job::<2>(5)
}

/// 只使用角色本人的手炮拔枪时间、技能等级列与发射物件。
fn ice_fast_shoot_for_job<const GROWTH: u8>(job: u8) -> Result<()> {
    let player = |a: &Archive, rank, peer| cross_player::<GROWTH>(a, job, rank, peer);
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let profession = if job == 5 { BasicJob::AtGunner } else { BasicJob::Gunner };
    let weapon = Gunner::load(&a, profession, GunnerWeapon::HandCannon)?;
    for rank in [1, 5] {
        let mut p = player(&a, rank, false)?;
        let mut q = player(&a, rank, true)?;
        let mut input = BindingInputContext::default();
        let mut cast = vec![];
        let mut fired = false;
        for now in (1..=3201).step_by(10) {
            if now == 1 || now == 1601 {
                let id = if now == 1 { 2 } else { 11 };
                let slots = &mut p.runtime.skill_input.entries;
                let at = slots
                    .iter()
                    .position(|v| *v == Some(id))
                    .context("missing cross-class slot")?;
                slots.swap(0, at);
            }
            q.update(now, &Default::default(), None)?;
            let b = &mut p.skill_environment.bindings;
            input
                .primary
                .set_key(b.shortcuts[0], now == 1 || now == 1601);
            let down = b.sample(&mut input, &mut p.runtime, true);
            p.update(now, &down, None)?;
            cast.extend(relay(&mut p, &mut q)?);
            for actor in [&p, &q] {
                if now == 1 {
                    assert_eq!(actor.runtime.action.state, CharacterState::Casting);
                }
                if now == 1601 {
                    assert_eq!(actor.runtime.action.state, CharacterState::NormalAttack);
                    assert_eq!(actor.runtime.common_skills.remaining_stock(2, now), 7);
                    assert_eq!(
                        actor.runtime.movement.animation_rate,
                        weapon.draw_rate(&actor.runtime) + 217 + i32::from(rank)
                    );
                }
            }
            for o in &mut p.objects.instances {
                let Some(packet) = o.take_creation(passive_network(1)) else {
                    continue;
                };
                let body = packet.encode_body()?;
                q.receive_passive(PassiveObjectPacket::decode_body(&body)?)?;
                assert!(
                    q.receive_passive(PassiveObjectPacket::decode_body(&body)?)
                        .is_err()
                );
                for bullet in [&*o, q.objects.instances.last().unwrap()] {
                    assert!(bullet.elemental_bullet());
                    let atk = bullet.attack.as_ref().unwrap();
                    assert!(atk.elemental_properties.contains(&1));
                    let ice = &atk.active_status[0];
                    assert_eq!(
                        (ice.status, ice.level, ice.probability, ice.duration),
                        (1, 53, 31., 1437)
                    );
                }
                fired = true;
            }
            if fired {
                for actor in [&p, &q] {
                    assert_eq!(actor.runtime.common_skills.remaining_stock(2, now), 6);
                }
                break;
            }
        }
        assert!(fired);
        assert_eq!(cast, [2, 11]);
    }
    Ok(())
}

/// 70979E 只有受伤且概率成功的控制端才能请求 42。观察席按 19 等待同一份 RX-78 召唤。
#[test]
fn gunner_launcher_cross_crisis() -> Result<()> {
    crisis::<2>()
}

/// 弹药专家偷学 42 时也必须使用已学的 RX-78 参数。
#[test]
fn gunner_spitfire_cross_crisis() -> Result<()> {
    crisis::<4>()
}

/// 漫游偷学 42。控制席完成受击抽样，双方在 19h 到达时核对冷却并按 27 的等级召唤。
#[test]
fn gunner_ranger_cross_crisis() -> Result<()> {
    crisis::<1>()
}

/// 三个转职共用受击、技能通知和机器人创建检查。
fn crisis<const GROWTH: u8>() -> Result<()> {
    crisis_for_job::<GROWTH>(2)
}

/// 42 只在职业 5、转职 1 本人的 27 已学时受击召唤，接收端不重采方向和概率。
#[test]
fn at_ranger_cross_crisis() -> Result<()> {
    crisis_for_job::<1>(5)
}

/// 女枪炮师受击释放 42，沿 27 的本职等级列读取机器人等级和时长。
#[test]
fn at_launcher_cross_crisis() -> Result<()> {
    crisis_for_job::<2>(5)
}

/// 两个职业共用同一份 19h 检查，在各自的技能实例上替换概率列和 RX-78 数据。
fn crisis_for_job<const GROWTH: u8>(job: u8) -> Result<()> {
    let player = |a: &Archive, rank, peer| cross_player::<GROWTH>(a, job, rank, peer);
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for rank in [1, 5] {
        let mut p = player(&a, rank, false)?;
        let mut q = player(&a, rank, true)?;
        let mut attack = AttackInfo::default();
        attack.damage = 100.;
        p.crisis_hit(&attack)?;
        assert!(relay(&mut p, &mut q)?.is_empty());
        for actor in [&mut p, &mut q] {
            actor
                .runtime
                .skills
                .skills
                .get_mut(&42)
                .unwrap()
                .data
                .level_info[0][usize::from(rank - 1)] = 100;
            actor.crisis_hit(&AttackInfo::default())?;
            assert!(
                actor
                    .gunner_actions.ordnance
                    .as_ref()
                    .unwrap()
                    .mechanic
                    .crisis
                    .get()
                    .is_none()
            );
        }
        q.crisis_hit(&attack)?;
        assert!(q.gunner_actions.ordnance.as_ref().unwrap().mechanic.crisis.get().is_none());
        p.crisis_hit(&attack)?;
        assert_eq!(relay(&mut p, &mut q)?, [42]);
        for actor in [&p, &q] {
            let bot = actor
                .gunner_actions.ordnance
                .as_ref()
                .unwrap()
                .mechanic
                .crisis
                .take()
                .context("missing RX-78")?;
            assert_eq!(
                (bot.model.template(), bot.level, bot.lifetime),
                (60002, 39, 8625)
            );
            assert!(!bot.double && !bot.second);
            let (_, launch) = bot.launch.context("missing RX-78 launch")?;
            assert_eq!(valid_launch(&launch), actor.runtime.controlling);
            assert!(
                actor.runtime.skills.skills[&42].isInCoolTime(actor.runtime.resources.now_ms)
            );
        }
        p.crisis_hit(&attack)?;
        assert!(relay(&mut p, &mut q)?.is_empty());
        assert!(p.gunner_actions.ordnance.as_ref().unwrap().mechanic.crisis.get().is_none());
    }
    Ok(())
}
