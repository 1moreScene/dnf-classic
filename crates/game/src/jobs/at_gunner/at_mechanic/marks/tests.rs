//! 锁定附加对象跨控制席、接收席的原包顺序、时钟和清理。
use super::*;
use crate::{
    action::{Candidate, Key, Kind},
    passive_object::HoldTarget,
};
use dnf_protocol::peer::CHANGE_SKILL_EFFECT;
const SOURCE: Identity = [0x111, 22];
const TARGET: Identity = [0x211, 0x3456];

/// 51CCE0 按两段身份查场景，锚点应使用实际身高和这一帧的脚点。
fn scene(p: &mut PlayerCharacter, x: i32, alive: bool) {
    let victim = Candidate {
        key: Key::Monster(TARGET),
        network: Some(TARGET),
        kind: Kind::Monster(1),
        team: Some(100),
        position: [x, 199, 17],
        right: false,
        level: 60,
        hp: Some(if alive { 1000 } else { 0 }),
        max: Some(1000),
        mp: None,
        alive,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    };
    p.objects.hold_targets = vec![HoldTarget {
        key: victim.key,
        height: 101,
        hittable: true,
        grabbable: true,
        grabbable_without_flag: true,
    }]
    .into();
    p.objects
        .install_scene(SOURCE, !p.runtime.controlling, [victim].into());
}

/// 直接进入角色的 43 状态，技能键和施法前置由完整技能回放覆盖。
fn character(a: &Archive, controlling: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 5, [500., 200., 0.], 1, 0, 60, 3)?;
    p.install_skills(a, &[[79, 3], [80, 5], [81, 7], [96, 1]])?;
    p.runtime.network_identity = Some(SOURCE);
    p.runtime.controlling = controlling;
    p.runtime.action.state = CharacterState::for_job(GunnerState::G0);
    scene(&mut p, 430, true);
    Ok(p)
}

/// 逐次检查间隔和动画消费。调用者主动指定绝对时钟，避免实时时序引入非确定性。
fn advance(p: &mut PlayerCharacter, now: i32) -> Result<()> {
    p.runtime.resources.now_ms = now;
    p.gunner_actions.at_mechanic
        .as_mut()
        .unwrap()
        .marks
        .advance(&mut p.runtime, &mut p.objects, &mut p.effects)
}

/// 原负载的目标 DWORD 在来源头之后，接收侧不能再次发包、重复登记或创建攻击。
#[test]
fn at_mechanic_mark_notification() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut local = character(&a, true)?;
    let mut remote = character(&a, false)?;
    for p in [&mut local, &mut remote] {
        let marks = &mut p.gunner_actions.at_mechanic.as_mut().unwrap().marks;
        for _ in 0..2 {
            marks.send(&mut p.runtime, TARGET, false, 2, 2)?;
        }
        assert_eq!(marks.targets().count(), usize::from(p.runtime.controlling));
    }
    let mut out = vec![];
    local.apply_notifications(Some(&mut out))?;
    local.apply_notifications(Some(&mut out))?;
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].kind, out[0].opcode), (2, CHANGE_SKILL_EFFECT));
    assert_eq!(
        out[0].body,
        [17, 1, 22, 0, 96, 7, 0, 0, 0, 0x56, 0x34, 17, 2, 0, 2, 2]
    );
    let packet = Notice::decode_body(&out[0].body)?;
    assert!(!local.receive_g0_mark(packet));
    assert!(!remote.receive_g0_mark(Notice {
        identity: [SOURCE[0], 23],
        ..packet
    }));
    assert!(!remote.receive_g0_mark(Notice {
        skill: 95,
        ..packet
    }));
    for (index, value) in [(0, 0), (4, 2), (5, 0), (5, 3), (6, 0)] {
        let mut bad = packet;
        bad.data[index] = value;
        assert!(!remote.receive_g0_mark(bad));
    }
    assert!(remote.receive_g0_mark(packet));
    assert!(!remote.receive_g0_mark(packet));
    remote.apply_notifications(Some(&mut out))?;
    assert_eq!(out.len(), 1);
    for p in [&mut local, &mut remote] {
        assert_eq!(
            p.gunner_actions.at_mechanic
                .as_ref()
                .unwrap()
                .marks
                .targets()
                .collect::<Vec<_>>(),
            [(TARGET, 2)]
        );
        for (now, groups, flash, full) in [
            (0, 1, false, false),
            (179, 1, false, false),
            (180, 2, false, false),
            (400, 2, true, false),
            (550, 2, false, false),
            (580, 2, true, true),
            (1500, 2, false, true),
        ] {
            scene(p, 430 + now / 10, true);
            advance(p, now)?;
            let mark = &p.gunner_actions.at_mechanic.as_ref().unwrap().marks.active[0];
            assert_eq!(mark.appearing.len(), groups, "t={now}");
            assert_eq!(mark.full.len(), if full { 3 } else { 0 }, "t={now}");
            assert_eq!(p.g0_mark_flashes().count(), usize::from(flash), "t={now}");
            assert!(p.g0_mark_layers().count() >= 3);
            assert!(
                p.g0_mark_layers()
                    .all(|l| l.position == [430 + now / 10, 199, 67] && l.scale == 0.75)
            );
            assert!(p.objects.instances.is_empty());
        }
        p.runtime.action.state = CharacterState::Standing;
        advance(p, 1501)?;
        assert!(p.g0_mark_layers().next().is_none());
        assert!(!p.receive_g0_mark(packet));
    }
    Ok(())
}

/// 未满特殊目标不触发 Full，变更 SD 采样值会移动第二组的创建帧。受体死亡与换房清空附加对象。
#[test]
fn at_mechanic_mark_special_partial() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut p = character(&a, true)?;
    let marks = &mut p.gunner_actions.at_mechanic.as_mut().unwrap().marks;
    assert_eq!(marks.interval, 180);
    marks.interval = 53;
    marks.send(&mut p.runtime, TARGET, true, 2, 4)?;
    assert_eq!(p.take_g0_marks()[0].data, [0x56, 0x34, 17, 2, 1, 2, 4]);
    for (now, count) in [(0, 1), (52, 1), (53, 2), (799, 2)] {
        advance(&mut p, now)?;
        let mark = &p.gunner_actions.at_mechanic.as_ref().unwrap().marks.active[0];
        assert_eq!(mark.appearing.len(), count);
        assert!(mark.full.is_empty());
        assert!(p.g0_mark_layers().all(|l| l.scale == 1.));
    }
    scene(&mut p, 450, false);
    advance(&mut p, 800)?;
    assert_eq!(p.g0_mark_layers().count(), 0);
    scene(&mut p, 420, true);
    let marks = &mut p.gunner_actions.at_mechanic.as_mut().unwrap().marks;
    marks.send(&mut p.runtime, TARGET, true, 1, 4)?;
    marks.reset();
    assert!(marks.outgoing.is_empty() && marks.active.is_empty());
    Ok(())
}
