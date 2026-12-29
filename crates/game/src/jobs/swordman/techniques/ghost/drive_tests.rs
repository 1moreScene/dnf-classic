//! 直接驱动已安装真实 SKL 的角色，不需要持久化角色、网络服务或客户端窗口。
use super::*;
use crate::{character::active_status::ActiveStatus, jobs::player::PlayerCharacter};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, ObjectMessage};

const OWNER: [u16; 2] = [0x111, 22];

/// 从状态入口同时覆盖职业阶段校验、动作安装和被动对象生成。
fn enter(p: &mut PlayerCharacter, state: Action, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 鬼阵准备段被打断时不能改写 +37A2。
fn field(p: &mut PlayerCharacter, id: i32, finish: bool) -> Result<()> {
    let skill = &p.runtime.skills.skills[&id];
    let modifier = &mut p.skill_environment.modifier;
    let prepare = skill.casting_time(modifier);
    let hold = skill.static_data(0, Some(modifier));
    enter(p, Action::Casting, &[0, 0, id, prepare, hold, 0, 4, 0])?;
    if finish {
        enter(p, Action::Casting, &[1])?;
    }
    enter(p, Action::Standing, &[])
}

/// 鬼斩冷却早于卡赞追击加成结束。第二次出手另挂两项能力，不更新第一次的起点。
#[test]
fn ghost_drive_khazan_repeat() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut p = PlayerCharacter::load_job(&a, 0, [500., 200., 0.], 0, 0, 60, 2)?;
    p.runtime.network_identity = Some(OWNER);
    p.install_skills(&a, &[[5, 8], [6, 6]])?;
    let hard = Action::for_job(State::HardAttack);
    for now in [0, 7000] {
        p.update(now, &Default::default(), None)?;
        enter(&mut p, hard, &[1, 0])?;
        enter(&mut p, hard, &[2, 500])?;
        enter(&mut p, hard, &[3, 0])?;
        enter(&mut p, Action::Standing, &[])?;
    }
    p.disenchant()?;
    for (now, expected) in [(7000, vec![3000, 10000]), (10000, vec![7000]), (17000, vec![])] {
        p.update(now, &Default::default(), None)?;
        for kind in [0, 1] {
            let c = &p.runtime.common_skills;
            let clocks = c.status_changes(now)
                .filter(|(v, _, source)| v.kind == kind && *source == Some(6))
                .map(|(_, left, _)| left.unwrap()).collect::<Vec<_>>();
            assert_eq!(clocks, expected);
            assert_eq!(c.changes().filter(|v| v.kind == kind && v.value == 30.).count(), expected.len());
        }
    }
    Ok(())
}

/// 用 6 级噬灵鬼斩验证三个鬼神的数据列、双端创建和独立计时。
#[test]
fn ghost_drive() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let hard = Action::for_job(State::HardAttack);
    let make = |remote: bool, right: bool| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(&a, 0, [500., 200., 0.], 0, 0, 60, 2)?;
        p.runtime.network_identity = Some(OWNER);
        p.runtime.controlling = !remote;
        p.objects.remote = remote;
        p.runtime.resources.facing = if right {
            Direction::Right
        } else {
            Direction::Left
        };
        p.install_skills(&a, &[[5, 8], [6, 6], [25, 6], [36, 3], [41, 5]])?;
        Ok(p)
    };
    let mut early = make(true, false)?;
    enter(&mut early, hard, &[1, 0])?;
    enter(&mut early, hard, &[2, 499])?;
    assert!(enter(&mut early, hard, &[3, 0]).is_err());
    assert!(!early.runtime.common_skills.active(6));
    assert!(early.objects.instances.is_empty());
    for (name, casts, expected, status, right) in [
        ("khazan", vec![], [25_u16, 128, 30, 30, 10000], None, true),
        (
            "saya",
            vec![41, 36],
            [36, 153, 32, 41, 1556],
            Some(ActiveStatus::Freeze),
            false,
        ),
        (
            "bremen",
            vec![36, 41],
            [41, 141, 42, 41, 4667],
            Some(ActiveStatus::Sleep),
            true,
        ),
        (
            "khazan",
            vec![36, 25],
            [25, 128, 30, 30, 10000],
            None,
            false,
        ),
    ] {
        let mut local = make(false, right)?;
        let mut peer = make(true, right)?;
        for p in [&mut local, &mut peer] {
            for &id in &casts {
                field(p, id, true)?;
            }
            field(p, if name == "saya" { 41 } else { 36 }, false)?;
            enter(p, hard, &[1, 0])?;
            enter(p, hard, &[2, 500])?;
            assert!(!p.runtime.common_skills.active(6));
            enter(p, hard, &[3, 0])?;
            let dust = p
                .objects
                .effects
                .iter()
                .find(|fx| fx.path.ends_with("hardattackchargeafterdust.ani"))
                .context("missing dust")?;
            assert!(dust.independent);
            assert_eq!(dust.position, [500, 200, 0]);
            assert_eq!(dust.right, right);
        }
        let mut out = vec![];
        local.objects.publish_creations(1, &mut out)?;
        let mut packet = None;
        for msg in out.iter().filter(|m| m.opcode == CREATE_PASSIVE_OBJECT) {
            if PassiveObjectHeader::decode(&msg.body)?.index == OBJECT {
                let mut forged =
                    StationaryObjectPacket::<10>::decode_with_secondary(&msg.body, OWNER)?;
                assert_eq!(forged.data, expected.map(u16::to_le_bytes).as_flattened());
                forged.data[2] ^= 1;
                assert!(!peer.receive_mastery_object(
                    &forged.message_with_secondary(OWNER).body,
                    1,
                    0
                )?);
                assert!(!peer.receive_mastery_object(&msg.body, 2, 0)?);
                assert!(!peer.runtime.common_skills.active(6));
                assert!(peer.receive_mastery_object(&msg.body, 1, 0)?);
                assert!(!peer.receive_mastery_object(&msg.body, 1, 0)?);
                assert!(packet.replace(forged.identity).is_none());
            }
        }
        let id = packet.context("missing ghost drive creation")?;
        for p in [&mut local, &mut peer] {
            let obj = p
                .objects
                .instances
                .iter()
                .find(|o| o.local_identity() == id)
                .context("missing instance")?;
            assert_eq!(obj.position(), [500, 201, 1]);
            assert_eq!(obj.motion.right, right);
            assert!(obj.animation_path().ends_with(&format!("/{name}-down.ani")));
            assert_eq!(obj.attached.len(), 1);
            assert!(obj.attached[0].path.ends_with(&format!("/{name}-up.ani")));
            assert_eq!(obj.attached[0].layer, 1);
            assert_eq!(obj.attack_boxes().len(), 1);
            let attack = obj.attack.as_ref().context("missing ghost drive ATK")?;
            assert_eq!(attack.damage_bonus, i32::from(expected[1]));
            assert_eq!(attack.hit_wav, "GHOST_DRIVE_HIT");
            assert!(attack.weapon_damage_apply && attack.attack_enemy);
            if let Some(kind) = status {
                assert!(!p.runtime.common_skills.active(6));
                let s = &attack.active_status[0];
                assert_eq!(s.status, kind as i32);
                assert_eq!(s.probability, f32::from(expected[2]));
                assert_eq!(s.level, i32::from(expected[3]));
                assert_eq!(s.duration, i32::from(expected[4]));
            } else {
                assert!(p.runtime.common_skills.active(6));
                for kind in [0, 1] {
                    assert!(
                        p.runtime
                            .common_skills
                            .changes()
                            .any(|c| c.kind == kind && !c.percent && c.value == 30.)
                    );
                }
            }
            p.objects.advance_on_map(340, [570, 200, 0], true, None)?;
            let obj = p
                .objects
                .instances
                .iter()
                .find(|o| o.local_identity() == id)
                .context("lost final frame")?;
            assert_eq!(obj.position(), [500, 201, 1]);
            assert!(obj.attack_boxes().is_empty());
            p.objects.advance_on_map(425, [600, 200, 0], true, None)?;
        }
        out.clear();
        local.objects.publish_removals(&mut out)?;
        assert!(out.contains(&ObjectMessage::Destroy(id).message()?));
        assert!(
            peer.objects
                .instances
                .iter()
                .any(|o| o.local_identity() == id && !o.dead)
        );
    }
    Ok(())
}
