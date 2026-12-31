//! 频道穿戴和 NUDP 创建分别交付，两份洛兰场景经过真实触控、施放、装备重装与观察席接收入口。
use super::*;
use dnf_protocol::peer::PassiveObjectHeader;

#[derive(Clone, Copy, Debug)]
enum Exchange {
    After(bool),
    Skip(i32),
    Coat(bool),
    Released {
        cut: bool,
        retire: bool,
    },
    Conflict {
        cut: bool,
    },
    Cut {
        late: bool,
        button: bool,
        after: bool,
        hit_pause: bool,
    },
}

/// 真实发射后换图腾。两边已经换装，接收席分别刚过发射帧、还差一帧。
#[test]
fn edge_actual_throw_exchange() -> Result<()> {
    exercise([Exchange::After(false), Exchange::After(true)])
}

/// 单次更新跨过发射和收招的对照。控制者走实际碰撞前通知及创建发布顺序。
#[test]
fn edge_throw_skipped_frames() -> Result<()> {
    exercise([Exchange::Skip(0), Exchange::Skip(1500)])
}

/// 上衣给巨旋风加级，第九槽完全相同。只有真实穿戴确认可以授权重验。
#[test]
fn edge_throw_coat() -> Result<()> {
    exercise([Exchange::Coat(false), Exchange::Coat(true)])
}

/// 真实收招不撤销已到的创建。注销早于频道回执时则不得再生成。
#[test]
fn edge_equipment_after_standing() -> Result<()> {
    exercise(
        [false, true]
            .into_iter()
            .flat_map(|cut| [false, true].map(move |retire| Exchange::Released { cut, retire })),
    )
}

/// 用同一份在场物件模拟身份在装备回执前已被占用。频道确认时必须重新检查本机角色的物件表。
#[test]
fn edge_equipment_identity_collision() -> Result<()> {
    exercise([
        Exchange::Conflict { cut: false },
        Exchange::Conflict { cut: true },
    ])
}

/// 黑暗切割满蓄松手后换加级念珠，分别用技能环和独立键复核 15h 先到、后到及出剑后换装。
#[test]
fn edge_magic_wear() -> Result<()> {
    exercise([false, true].into_iter().flat_map(|button| {
        [
            (false, false, true),
            (true, false, true),
            (true, false, false),
            (false, true, false),
        ]
        .map(|(late, after, hit_pause)| Exchange::Cut {
            button,
            late,
            after,
            hit_pause,
        })
    }))
}

/// 只改变两条通路的送达时序。穿戴和物件均从原角色实例获取，补发不得二次生成。
fn exercise(cases: impl IntoIterator<Item = Exchange>) -> Result<()> {
    let mut a = exorcist_assets()?;
    a.touch_controls = true;
    crate::town::mobile::configure(2400, 1080);
    let canvas = Canvas::mobile()?;
    assert_eq!((canvas.width, canvas.height), (1067, 480));
    for case in cases {
        let cut = matches!(
            case,
            Exchange::Cut { .. }
                | Exchange::Conflict { cut: true }
                | Exchange::Released { cut: true, .. }
        );
        let late = matches!(
            case,
            Exchange::Coat(true)
                | Exchange::Cut { late: true, .. }
                | Exchange::Conflict { .. }
                | Exchange::Released { .. }
        );
        let after = matches!(case, Exchange::After(_) | Exchange::Cut { after: true, .. });
        let lag = matches!(
            case,
            Exchange::After(true) | Exchange::Cut { after: true, .. }
        );
        let hit_pause = matches!(
            case,
            Exchange::Cut {
                hit_pause: true,
                ..
            }
        );
        let skill = if cut { 100 } else { 50 };
        let index = if cut { 24033 } else { 24014 };
        let load = |a: &Assets, seat| -> Result<_> {
            let (c, mut d) = exorcist(a, seat, if cut { 35900 } else { 35001 })?;
            if cut && seat == 9 {
                d.skills = vec![[100, 1]];
            }
            Ok((c, d))
        };
        let (_room, mut owner) = party_with_loadout(&mut a, 9, 1, load)?;
        let (mut peer, mut other) = party_with_loadout(&mut a, 10, 1, load)?;
        let (role, mut changed) = exorcist(
            &a,
            9,
            match case {
                Exchange::After(_) => 35600,
                Exchange::Cut { .. }
                | Exchange::Conflict { cut: true }
                | Exchange::Released { cut: true, .. } => 35328,
                _ => 35001,
            },
        )?;
        if cut {
            changed.skills = vec![[100, 1]];
        }
        if matches!(
            case,
            Exchange::Coat(_)
                | Exchange::Conflict { cut: false }
                | Exchange::Released { cut: false, .. }
        ) {
            changed.equipment.push(dnf_protocol::player::EquippedItem {
                slot: 11,
                id: 11294,
                look: 11294,
                durability: 1,
                attribute: 0,
                additional: 0,
                enchant: 0,
                enhance_type: 0,
                enhance_value: 0,
                avatar_sockets: vec![],
            });
        } else if matches!(case, Exchange::After(_)) {
            changed.equipment[0].attribute = 11;
        }
        // 频道单角色 USERINFO 1 使用正式写入和解析，确认非武器部位、强化、技能行均未丢失。
        let mut details = CharacterDetails::parse(&changed.body()?)?;
        assert_eq!(details.as_slice(), std::slice::from_ref(&changed));
        let changed = details.remove(0);
        let mut touch = Fingers::for_job(matches!(case, Exchange::Cut { button: true, .. }), 4);
        let mut began = None;
        let mut shot = false;
        let mut launched = None;
        let mut pause = None;
        let p = &mut owner.player;
        p.update(110, &Default::default(), None)?;
        p.apply_local_notifications()?;
        if !p.runtime.skill_input.entries.contains(&Some(skill)) {
            p.runtime.skill_input.entries[0] = Some(skill);
        }
        touch.sync(p, skill);
        touch.skill(true, false);
        for now in (120..=4500).step_by(10) {
            if let Exchange::Skip(gap) = case
                && began.is_some_and(|start| now < start + gap)
            {
                continue;
            }
            let p = &mut owner.player;
            if now == if cut { 1710 } else { 420 } {
                if cut {
                    assert_eq!(pause.is_some(), hit_pause);
                    assert_eq!(p.skill_hold(skill).unwrap().progress, 1.);
                    assert!(p.objects.instances.is_empty());
                }
                touch.skill(false, false);
            }
            touch.sync(p, skill);
            let devices = touch.sample(p, None, None);
            let held = p
                .skill_environment
                .bindings
                .sample(devices, &mut p.runtime, true);
            if hit_pause && let Some(h) = p.skill_hold(skill) {
                if let Some((start, progress)) = pause {
                    if now <= start + 100 {
                        assert_eq!(h.progress, progress);
                    }
                } else if h.active && h.progress > 0. && h.progress < 1. {
                    pause = Some((now, h.progress));
                    p.runtime.pause_for_hit(100)?;
                }
            }
            let mut out = vec![];
            p.update(now, &held, None)?;
            p.apply_before_collisions(Some(&mut out))?;
            p.objects.advance(now, p.runtime.position(), true)?;
            p.objects.publish_creations(0, &mut out)?;
            let q = &mut peer.others[0].active.player;
            if !lag || !out.iter().any(|msg| msg.opcode == CREATE_PASSIVE_OBJECT) {
                q.update(now, &Default::default(), None)?;
                q.apply_local_notifications()?;
            }
            other.player.runtime.resources.now_ms = now;
            if out.is_empty() {
                continue;
            }
            for msg in priest_common::udp(out)? {
                if let Some((id, retire)) = launched {
                    assert_eq!(msg.opcode, SET_STATE);
                    let state = SetStatePacket::decode_body(&msg.body)?;
                    assert_eq!(state.state, 0);
                    assert!(peer.receive(9, msg, &mut other, &a.pvf)?);
                    let original = owner
                        .player
                        .objects
                        .instances
                        .iter()
                        .find(|o| !o.dead && o.network_identity() == Some(id))
                        .unwrap();
                    assert!(peer.character_uses_identity(&other, id));
                    if retire {
                        let removal = dnf_protocol::peer::ObjectMessage::Destroy(id).message()?;
                        assert!(!peer.receive(10, removal.clone(), &mut other, &a.pvf)?);
                        assert!(peer.receive(9, removal.clone(), &mut other, &a.pvf)?);
                        assert!(!peer.receive(9, removal, &mut other, &a.pvf)?);
                    }
                    peer.others[0].active.player.runtime.resources.facing =
                        dnf_game::character::movement::MovementDirection::Left;
                    assert!(peer.member_equipment_in_scene(
                        &mut a,
                        changed.clone(),
                        Some(&other)
                    )?);
                    let q = &peer.others[0].active.player;
                    assert!(q.pending_equipment_creation().is_none());
                    assert_eq!(q.objects.instances.len(), usize::from(!retire));
                    if !retire {
                        let obj = &q.objects.instances[0];
                        assert!(!obj.dead);
                        assert_eq!(obj.network_identity(), Some(id));
                        assert_eq!(obj.thrown_weapon(), original.thrown_weapon());
                        assert_eq!(
                            obj.attack.as_ref().unwrap().damage_bonus,
                            original.attack.as_ref().unwrap().damage_bonus
                        );
                    }
                    shot = true;
                    break;
                }
                if msg.opcode != CREATE_PASSIVE_OBJECT {
                    let starts = msg.opcode == SET_STATE
                        && SetStatePacket::decode_body(&msg.body)?.arguments.first()
                            == Some(&if cut { 1 } else { 3 });
                    assert!(peer.receive(9, msg, &mut other, &a.pvf)?);
                    if starts {
                        assert!(began.replace(now).is_none());
                        if !after && !matches!(case, Exchange::Skip(_)) {
                            let before = owner.player.runtime.resources.motions.attack.damage_bonus;
                            owner.install_details(&a.pvf, &role, &changed, true)?;
                            assert_eq!(owner.player.runtime.skills.skills[&skill].level, 2);
                            if cut {
                                assert_eq!(
                                    owner.player.runtime.resources.motions.attack.damage_bonus,
                                    before
                                );
                                assert!(owner.player.objects.instances.is_empty());
                            }
                            if !late {
                                assert!(peer.member_equipment_in_scene(
                                    &mut a,
                                    changed.clone(),
                                    Some(&other)
                                )?);
                            }
                        }
                    }
                    continue;
                }
                assert!(!shot && began.is_some(), "{case:?}");
                let header = PassiveObjectHeader::decode(&msg.body)?;
                assert_eq!(header.index, index);
                let original = &owner.player.objects.instances[0];
                let thrown = original.thrown_weapon();
                if !cut {
                    assert_eq!(thrown.unwrap().0, 35001);
                }
                let damage = original.attack.as_ref().unwrap().damage_bonus;
                if after {
                    assert!(owner.player.can_change_equipment(9));
                    owner.install_details(&a.pvf, &role, &changed, true)?;
                    assert!(peer.member_equipment_in_scene(
                        &mut a,
                        changed.clone(),
                        Some(&other)
                    )?);
                }
                assert!(!peer.receive(10, msg.clone(), &mut other, &a.pvf)?);
                let accepted = peer.receive(9, msg.clone(), &mut other, &a.pvf)?;
                if late {
                    let q = &peer.others[0].active.player;
                    assert!(q.objects.instances.is_empty());
                    assert_eq!(
                        q.pending_equipment_creation(),
                        Some((index, header.identity))
                    );
                    assert!(peer.character_uses_identity(&other, header.identity));
                    assert_eq!(q.runtime.skills.skills[&skill].level, 1);
                    assert!(!peer.receive(9, msg.clone(), &mut other, &a.pvf)?);
                    if let Exchange::Released { retire, .. } = case {
                        assert!(!accepted);
                        launched = Some((header.identity, retire));
                        continue;
                    }
                    if matches!(case, Exchange::Conflict { .. }) {
                        assert!(!accepted);
                        let original = owner.player.objects.instances.remove(0);
                        assert_eq!(original.network_identity(), Some(header.identity));
                        other.player.objects.instances.push(original);
                        assert!(peer.member_equipment_in_scene(
                            &mut a,
                            changed.clone(),
                            Some(&other)
                        )?);
                        assert!(!peer.receive(9, msg, &mut other, &a.pvf)?);
                        let q = &peer.others[0].active.player;
                        assert!(
                            q.pending_equipment_creation().is_none()
                                && q.objects.instances.is_empty()
                        );
                        assert_eq!(other.player.objects.instances.len(), 1);
                        shot = true;
                        break;
                    }
                    assert!(peer.member_equipment_in_scene(
                        &mut a,
                        changed.clone(),
                        Some(&other)
                    )?);
                    assert_eq!(
                        peer.others[0].active.player.runtime.skills.skills[&skill].level,
                        2
                    );
                    assert!(!peer.member_equipment_in_scene(
                        &mut a,
                        changed.clone(),
                        Some(&other)
                    )?);
                }
                let q = &mut peer.others[0].active.player;
                q.update(now + 10, &Default::default(), None)?;
                q.apply_local_notifications()?;
                assert_eq!(
                    q.objects.instances.len(),
                    1,
                    "{case:?} t={now} 换装确认后必须在重投前完成创建"
                );
                let replay = peer.receive(9, msg, &mut other, &a.pvf)?;
                let q = &peer.others[0].active.player;
                let remote = &q.objects.instances;
                eprintln!(
                    "{case:?} t={now} accepted={accepted} replay={replay} peer={}",
                    remote.len()
                );
                assert_eq!(
                    (accepted, replay, remote.len()),
                    (!late, false, 1),
                    "{case:?}"
                );
                assert_eq!(remote[0].network_identity(), Some(header.identity));
                assert_eq!(remote[0].thrown_weapon(), thrown);
                assert_eq!(remote[0].attack.as_ref().unwrap().damage_bonus, damage);
                assert_eq!(owner.player.objects.instances.len(), 1);
                assert!(q.pending_equipment_creation().is_none());
                shot = true;
            }
            if shot {
                break;
            }
        }
        assert!(shot, "未发射 {case:?}");
    }
    Ok(())
}
