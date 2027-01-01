//! 暗月降临的控制端选敌、出手包、目标附加和实际属性消费。
use super::*;
use crate::{
    action::{Candidate, Key, Kind},
    character::{
        StateRequest, input::LogicalKey, runtime_resources::ActionOutput, state::CharacterState,
    },
    jobs::common::Visual,
};
use dnf_protocol::peer::{CHANGE_SKILL_EFFECT, SET_STATE, SetStatePacket, SkillTargetPacket};

const OWNER: [u16; 2] = [0x111, 11];
const ALLY: [u16; 2] = [0x111, 22];

/// 7867EC 的两个分支共用 1 号主图，分类 6 既不是图像索引，也不能覆盖光晕。
fn check_icons<'a>(visuals: impl Iterator<Item = &'a Visual>, height: i32, ending: bool) {
    let layers = visuals
        .map(|v| {
            assert_eq!(v.offset, [0, 0, height + 30]);
            (v.path.rsplit('/').next().unwrap(), v.icon)
        })
        .collect::<Vec<_>>();
    if ending {
        assert_eq!(
            layers,
            [("buffendicon.ani", Some(1)), ("buffendiconglow.ani", None)]
        );
    } else {
        assert_eq!(
            layers,
            [
                ("buffstarticon.ani", Some(1)),
                ("buffstarticonglow.ani", None),
                ("selfbuff_end.ani", None)
            ]
        );
    }
}

/// 洛兰的鬼泣使用三级技能 30，保留真实绑定和学习表。
fn caster(a: &Archive, local: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 0, [180., 60., 0.], 1, 0, 60, 2)?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = local;
    p.install_skills(a, &[[30, 3]])?;
    let entries = &mut p.runtime.skill_input.entries;
    let i = entries
        .iter()
        .position(|s| *s == Some(30))
        .context("missing moon shortcut")?;
    entries.swap(i, 0);
    Ok(p)
}

/// 方向指令和快捷键共用技能入口，准备阶段被打断时不触发 1A 和加成。
#[test]
fn dark_moon_command() -> Result<()> {
    let (pvf, _, _, _) = fixture()?;
    let mut p = caster(&pvf, true)?;
    let mut dev = crate::input::BindingInputContext::default();
    for now in (10..=170).step_by(10) {
        let b = &mut p.skill_environment.bindings;
        dev.primary
            .set_key(b.keys[&(LogicalKey::Up as i32)].key, matches!(now, 10 | 70));
        dev.primary
            .set_key(b.keys[&(LogicalKey::Buff as i32)].key, now == 130);
        let keys = b.sample(&mut dev, &mut p.runtime, true);
        p.update(now, &keys, None)?;
        p.apply_local_notifications()?;
    }
    assert_eq!(
        p.runtime.casting.context("missing commanded moon")?.skill,
        30
    );
    p.receive_state(&StateRequest {
        state: CharacterState::Standing,
        arguments: vec![],
        priority: 1,
        sent: true,
    })?;
    p.update(1100, &Default::default(), None)?;
    let mut messages = vec![];
    p.apply_notifications(Some(&mut messages))?;
    assert!(!messages.iter().any(|m| m.opcode == CHANGE_SKILL_EFFECT));
    assert!(!p.runtime.common_skills.active(30));
    Ok(())
}

/// 出手时边界包含本人、同队角色和浮空怪物。无效包不改变接收端，离开半径后状态仍定时失效。
#[test]
fn dark_moon_targets() -> Result<()> {
    let (pvf, _, mut battle, party) = fixture()?;
    battle.install_control(11, Some(party), 0);
    let mut p = caster(&pvf, true)?;
    let mut remote = caster(&pvf, false)?;
    let mut ally = PlayerCharacter::load_job(&pvf, 0, [300., 60., 0.], 1, 0, 60, 1)?;
    ally.runtime.network_identity = Some(ALLY);
    let mob = &mut battle.monsters[0];
    mob.position = [430., 60., 100.];
    let base = mob.defense_values().elemental_resistance[2];
    let enemy = mob.object_candidate().context("missing monster")?;
    let me = Candidate {
        key: Key::Character(OWNER),
        kind: Kind::Character(0),
        team: Some(0),
        network: Some(OWNER),
        position: p.runtime.position(),
        ..enemy
    };
    let friend = Candidate {
        key: Key::Character(ALLY),
        kind: Kind::Character(1),
        network: Some(ALLY),
        position: ally.runtime.position(),
        ..me
    };
    let outsider = Candidate {
        key: Key::Monster([0x211, 55]),
        network: Some([0x211, 55]),
        position: [431, 60, 0],
        ..enemy
    };
    let dead = Candidate {
        key: Key::Monster([0x211, 56]),
        network: Some([0x211, 56]),
        alive: false,
        ..enemy
    };
    let obj = Candidate {
        key: Key::Passive(None, 9),
        kind: Kind::Passive(1),
        network: Some([0x21, 9]),
        ..enemy
    };
    let scene: Arc<[_]> = Arc::from([me, friend, enemy, outsider, dead, obj]);
    p.objects.install_scene(OWNER, false, scene.clone());
    remote.objects.install_scene(OWNER, true, scene);
    let mut input = crate::input::BindingInputContext::default();
    let mut release = None;
    let mut phases = vec![];
    for now in (10..=1300).step_by(10) {
        let b = &mut p.skill_environment.bindings;
        input.primary.set_key(b.shortcuts[0], now == 10);
        let keys = b.sample(&mut input, &mut p.runtime, true);
        p.update(now, &keys, None)?;
        remote.update(now, &Default::default(), None)?;
        let mut messages = vec![];
        p.apply_notifications(Some(&mut messages))?;
        for msg in messages {
            if msg.opcode == SET_STATE {
                let packet = SetStatePacket::decode_body(&msg.body)?;
                let state = CharacterState::from_native(packet.state.into());
                if state == CharacterState::Casting {
                    phases.push(packet.arguments.clone());
                }
                remote.receive_state(&StateRequest {
                    state,
                    arguments: packet.arguments,
                    priority: 1,
                    sent: true,
                })?;
            } else if msg.opcode == CHANGE_SKILL_EFFECT {
                assert!(release.replace(now).is_none());
                let packet = SkillTargetPacket::decode_body(&msg.body)?;
                assert_eq!(packet.identity, OWNER);
                assert_eq!(packet.targets, [OWNER, ALLY, enemy.network.unwrap()]);
                assert_eq!(packet.message()?, msg);
                assert!(SkillTargetPacket::decode_body(&msg.body[..msg.body.len() - 1]).is_err());
                // 只有控制方按出手位置排除圈外及死亡对象。对端拒绝重复或被动物件身份。
                for wrong in [OWNER, obj.network.unwrap()] {
                    let mut bad = packet.clone();
                    bad.targets[2] = wrong;
                    assert!(!remote.receive_skill_targets(bad)?);
                }
                assert!(!remote.runtime.common_skills.active(30));
                assert!(remote.receive_skill_targets(packet.clone())?);
                assert!(!remote.receive_skill_targets(packet)?);
                for actor in [&p, &remote] {
                    let mut layers = actor
                        .effects
                        .animations
                        .iter()
                        .filter(|e| e.attached && e.path.contains("mooncurtain"))
                        .collect::<Vec<_>>();
                    layers.sort_by_key(|e| e.layer);
                    assert_eq!(
                        layers.iter().map(|e| e.layer).collect::<Vec<_>>(),
                        [-3, -2, -1, 1, 2]
                    );
                    for e in layers {
                        assert_eq!(e.ground, e.layer == -3);
                        assert_eq!(
                            e.animation.image_rate.is_some(),
                            matches!(e.layer, -3 | -1 | 2)
                        );
                    }
                    assert_eq!(actor.runtime.common_skills.area_changes.len(), 2);
                }
                battle.deliver_area_changes([&mut p, &mut ally].into_iter())?;
                for actor in [&p, &remote, &ally] {
                    assert!(
                        actor
                            .runtime
                            .common_skills
                            .changes()
                            .any(|c| c.kind == 22 && c.value == 9. && !c.percent)
                    );
                    check_icons(
                        actor.runtime.common_skills.visuals(),
                        actor.runtime.height,
                        false,
                    );
                    let sounds = actor
                        .runtime
                        .resources
                        .outputs
                        .iter()
                        .filter_map(|event| match event {
                            ActionOutput::SoundResource(tag) if tag.starts_with("BUFF_") => {
                                Some(tag.as_str())
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>();
                    assert_eq!(sounds, ["BUFF_ICON_SET", "BUFF_MOONCURTAIN"]);
                }
                let mob = &mut battle.monsters[0];
                assert_eq!(mob.defense_values().elemental_resistance[2], base - 15);
                check_icons(mob.buff_visuals(), mob.hit_height(), false);
                assert_eq!(mob.native.sounds, ["BUFF_ICON_SET", "BUFF_MOONCURTAIN"]);
                mob.position[0] = 800.;
            }
        }
    }
    assert_eq!(phases, [vec![0, 0, 30, 400, 500, 1, 4, 4], vec![1]]);
    let now = release.context("missing target notification")?;
    let mob = &mut battle.monsters[0];
    mob.advance_equipment(now + 1000, true)?;
    assert_eq!(mob.buff_visuals().count(), 0);
    mob.advance_equipment(now + 8800, true)?;
    check_icons(mob.buff_visuals(), mob.hit_height(), true);
    assert_eq!(mob.native.sounds, ["BUFF_ICON_SET", "BUFF_MOONCURTAIN"]);
    for actor in [&mut p, &mut remote, &mut ally] {
        // 三席都要经过 578EF1 的释放窗口，不能从入场直接跳到临期分支。
        actor.update(now + 1000, &Default::default(), None)?;
        assert_eq!(actor.runtime.common_skills.visuals().count(), 0);
        actor.update(now + 8800, &Default::default(), None)?;
        check_icons(
            actor.runtime.common_skills.visuals(),
            actor.runtime.height,
            true,
        );
    }
    for dt in [9999, 10000] {
        mob.advance_equipment(now + dt, true)?;
        assert_eq!(
            mob.defense_values().elemental_resistance[2],
            if dt == 10000 { base } else { base - 15 }
        );
        for actor in [&mut p, &mut remote, &mut ally] {
            actor.update(now + dt, &Default::default(), None)?;
            let c = &actor.runtime.common_skills;
            assert_eq!(c.active(30), actor.runtime.network_identity == Some(OWNER) && dt < 10000);
            assert_eq!(c.changes().any(|v| v.kind == 22 && v.value == 9.), dt < 10000);
            assert!(!c.status_changes(now + dt).any(|(v, _, _)| v.kind == 22));
        }
    }
    Ok(())
}

/// 施法者已收招时才收到名单。目标在接收端一直位于圈外，离开房间的身份不影响其余对象。
#[test]
fn dark_moon_delayed_targets() -> Result<()> {
    let (pvf, _, mut battle, party) = fixture()?;
    battle.install_control(11, Some(party), 0);
    let mut remote = caster(&pvf, false)?;
    let mut enemy = battle.monsters[0].object_candidate().context("缺少怪物")?;
    enemy.position[0] = 900;
    let me = Candidate {
        key: Key::Character(OWNER),
        kind: Kind::Character(0),
        team: Some(0),
        network: Some(OWNER),
        position: remote.runtime.position(),
        ..enemy
    };
    remote
        .objects
        .install_scene(OWNER, true, Arc::from([me, enemy]));
    let packet = SkillTargetPacket {
        identity: OWNER,
        skill: 30,
        targets: vec![OWNER, [0x211, 55], enemy.network.unwrap()],
    };
    assert!(!remote.receive_skill_targets(packet.clone())?);
    for (now, state, arguments) in [
        (
            10,
            CharacterState::Casting,
            vec![0, 0, 30, 400, 500, 1, 4, 4],
        ),
        (510, CharacterState::Casting, vec![1]),
        (1400, CharacterState::Standing, vec![]),
    ] {
        remote.update(now, &Default::default(), None)?;
        remote.receive_state(&StateRequest {
            state,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    remote.update(1500, &Default::default(), None)?;
    assert!(remote.receive_skill_targets(packet.clone())?);
    assert!(!remote.receive_skill_targets(packet)?);
    assert!(remote.runtime.common_skills.active(30));
    let changes = &remote.runtime.common_skills.area_changes;
    assert_eq!(changes.len(), 1);
    assert_eq!(Some(changes[0].target), enemy.network);
    assert_eq!(changes[0].start, 1500);
    assert_eq!(changes[0].change.value, -15.);
    remote.disenchant()?;
    assert!(!remote.runtime.common_skills.active(30));
    assert!(!remote.runtime.common_skills.changes().any(|v| v.kind == 22 && v.value == 9.));
    Ok(())
}
