//! 从角色输入、受击回调到无双波的吸附、挥剑及冲击波。
use super::*;
use crate::{
    character::{equipment_effects::AuraActor, pull::PullActor},
    combat::{
        character_hit::{DefenseHit, HitCharacter},
        target_kind::TargetKind,
    },
};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket};

/// 同步双方都从本地 PVF 安装 52、53、62，手动放入两格快捷栏。
fn asura(a: &Archive, cube: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 0, [600., 200., 0.], 0, 0, 60, 4)?;
    p.runtime.network_identity = Some([0x111, 22]);
    p.install_skills(a, &[[52, 3], [53, 5], [62, 1]])?;
    if cube {
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                id: 3037,
                slot: 169,
                additional: 1,
                ..Default::default()
            });
    }
    let entries = &mut p.runtime.skill_input.entries;
    for (n, id) in [62, 52].into_iter().enumerate() {
        let i = entries
            .iter()
            .position(|t| *t == Some(id))
            .context("missing shortcut")?;
        entries.swap(i, n);
    }
    Ok(p)
}

/// 通过受击前后的职业回调叠挫折意志，不改公共层数。
fn hit(p: &mut PlayerCharacter, count: i32) -> Result<()> {
    for _ in 0..count {
        p.before_defense(DefenseHit {
            attack: &crate::attack::AttackInfo {
                damage: 50.,
                damage_reaction: 1,
                ..Default::default()
            },
            direction: Direction::Right,
            contact: crate::collision::CollisionBox::from_bounds([0, 0, 25, 20, 10, 30]),
            stuck: false,
            seed: None,
            attacker_flags: 0x211,
        })?;
        p.after_defense([0x211, 1])?;
    }
    assert_eq!(p.runtime.common_skills.mind_flash_count(), count);
    Ok(())
}

/// 原 781ED0 两项条件缺一不可。材料不足和条件不足均不能扣料、提前开始动作。
#[test]
fn prerequisite_and_cost() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for (area, stacks, cube) in [
        (false, 3, true),
        (true, 2, true),
        (true, 3, false),
        (true, 3, true),
    ] {
        let mut p = asura(&a, cube)?;
        if area {
            asura::start_dot_area(&mut p.runtime, &mut p.skill_environment)?;
        }
        hit(&mut p, stacks)?;
        let mut device = crate::input::BindingInputContext::default();
        device
            .primary
            .set_key(p.skill_environment.bindings.shortcuts[0], true);
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut device, &mut p.runtime, true);
        p.update(10, &keys, None)?;
        p.apply_local_notifications()?;
        let allowed = area && stacks >= 3 && cube;
        assert_eq!(p.charging_stand_alone(), allowed, "{area} {stacks} {cube}");
        assert_eq!(
            p.skill_environment.inventory.take_request().is_some(),
            allowed
        );
        if allowed {
            assert!(
                p.runtime
                    .common_skills
                    .changes()
                    .any(|c| c.kind == 5 && !c.percent && c.value == 4400.)
            );
            assert!(
                p.effects
                    .animations
                    .iter()
                    .any(|e| e.ground && e.attached && e.animation.flip_type == Some(3))
            );
            assert_eq!(p.runtime.resources.current_motion().unwrap().0.index, 20);
            enter(&mut p, Action::Standing, &[])?;
            assert!(!p.charging_stand_alone());
            assert!(
                !p.runtime
                    .common_skills
                    .changes()
                    .any(|c| c.kind == 5 && !c.percent && c.value == 4400.)
            );
            assert!(!p.effects.animations.iter().any(|e| e.ground && e.attached));
        }
    }
    Ok(())
}

/// 构造同一时刻的角色集合。首位是来源，其余均为可被统计的敌方对象。
fn target(slot: u16, pos: [i32; 3], kind: TargetKind) -> PullActor {
    PullActor {
        point: AuraActor {
            identity: if slot == 0 {
                [0x111, 22]
            } else {
                [0x211, slot]
            },
            position: pos,
            team: u16::from(slot != 0),
            excluded: false,
        },
        kind,
        fixture: false,
    }
}

/// 5AC3D0 的高度上限、投影距离及固定物件豁免。5AC180 斜向衰减、余数和独立时钟。
#[test]
fn radius_and_fraction() {
    use crate::character::pull::PullField;
    let mut area = PullField::new(240, [70, 40], 200);
    let normal = TargetKind::Normal;
    let mut actors = [
        target(0, [600, 200, 0], normal),
        target(1, [840, 200, 200], normal),
        target(2, [840, 200, 201], normal),
        target(3, [841, 200, 0], normal),
        target(4, [500, 180, 0], normal),
        target(5, [530, 200, 0], normal),
        target(6, [540, 200, 0], normal),
        target(7, [550, 200, 0], normal),
        target(8, [600, 270, 0], normal),
    ];
    actors[5].point.excluded = true;
    actors[6].point.team = 0;
    actors[7].fixture = true;
    let mut out = vec![];
    for now in [0, 13] {
        area.advance(now, actors[0].point, &actors, &mut out);
    }
    assert!(out.is_empty());
    area.advance(100, actors[0].point, &actors, &mut out);
    assert_eq!(out, vec![([0x211, 1], [-7, 0]), ([0x211, 4], [5, 3])]);
    out.clear();
    area.advance(200, actors[0].point, &actors, &mut out);
    assert_eq!(out, vec![([0x211, 1], [-7, 0]), ([0x211, 4], [6, 3])]);
    actors[4].point.position[0] = 100;
    out.clear();
    area.advance(250, actors[0].point, &actors, &mut out);
    assert_eq!(out, vec![([0x211, 1], [-3, 0])]);
}

/// 以真实快捷栏开启杀意，随后分别用指令和快捷键发动。再按攻击、技能或自然结束。
#[test]
fn release_and_peer() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let state = Action::for_job(State::StandAloneWave);
    for (right, weight, command, release) in [
        (true, 6, false, 2200),
        (false, 6, true, 2200),
        (true, 0, false, 0),
    ] {
        let (mut p, mut peer) = (asura(&a, true)?, asura(&a, false)?);
        peer.runtime.controlling = false;
        peer.objects.remote = true;
        for actor in [&mut p, &mut peer] {
            actor.runtime.resources.facing = if right {
                Direction::Right
            } else {
                Direction::Left
            };
        }
        let mut dev = crate::input::BindingInputContext::default();
        let mut cost = 0;
        let mut states = vec![];
        let mut waves = 0;
        let mut removed = 0;
        let mut boxes = false;
        let mut actors = vec![target(0, [600, 200, 0], TargetKind::Normal)];
        if weight > 0 {
            actors.push(target(1, [650, 200, 0], TargetKind::Boss));
            actors.push(target(2, [550, 200, 0], TargetKind::Hell));
        }
        for now in (10..=5100).step_by(10) {
            if now == 800 {
                hit(&mut p, 3)?;
            }
            if command && now == 1550 {
                p.runtime.pause_for_hit(50)?;
            }
            p.collect_pulls(now, &actors, &mut vec![]);
            let b = &mut p.skill_environment.bindings;
            dev.primary.set_key(b.shortcuts[1], now == 10);
            dev.primary
                .set_key(b.shortcuts[0], !command && (now == 1000 || now == release));
            for (key, when) in [
                (LogicalKey::Down, 900),
                (LogicalKey::Up, 950),
                (LogicalKey::Skill, 1000),
            ] {
                dev.primary
                    .set_key(b.keys[&(key as i32)].key, command && now == when);
            }
            dev.primary.set_key(
                b.keys[&(LogicalKey::Attack as i32)].key,
                now == 1400 || (command && (now == 2000 || now == release)),
            );
            let held = b.sample(&mut dev, &mut p.runtime, true);
            p.update(now, &held, None)?;
            peer.update(now, &BTreeSet::new(), None)?;
            let req = p.runtime.pending_request().cloned();
            p.apply_local_notifications()?;
            if let Some(q) = req {
                peer.receive_state(&q)?;
                if q.state == state {
                    states.push((now, q.arguments.clone()));
                    if q.arguments[0] == 1 {
                        for actor in [&p, &peer] {
                            assert!(!actor.charging_stand_alone());
                            assert_eq!(
                                actor.runtime.resources.current_motion().unwrap().0.index,
                                if weight == 0 { 21 } else { 22 }
                            );
                            assert_eq!(actor.runtime.resources.motions.attack.damage_bonus, 30);
                            assert!(
                                !actor
                                    .effects
                                    .animations
                                    .iter()
                                    .any(|e| e.attached && e.ground)
                            );
                        }
                    }
                }
            }
            if now == 1600 {
                assert!(
                    p.charging_stand_alone(),
                    "command={command}, states={states:?}"
                );
                let eye = p
                    .effects
                    .animations
                    .iter()
                    .find(|e| e.path.ends_with("charge2.ani") && e.attached);
                assert_eq!(eye.is_some(), weight > 0);
            }
            if let Some(items) = p.skill_environment.inventory.take_request() {
                for item in items {
                    assert_eq!(item.id, 3037);
                    cost += item.amount;
                }
            }
            let mut messages = vec![];
            p.objects.publish_creations(1, &mut messages)?;
            for msg in messages
                .iter()
                .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            {
                assert!(!peer.receive_mastery_object(&msg.body, 2, now)?);
                assert!(peer.receive_mastery_object(&msg.body, 1, now)?);
                assert!(!peer.receive_mastery_object(&msg.body, 1, now)?);
                let object = peer.objects.instances.last().unwrap();
                assert_eq!(object.definition.index, 20027);
                assert_eq!(object.motion.right, right);
                assert_eq!(object.attack.as_ref().unwrap().damage_bonus, 485);
                assert_eq!(object.body_scale(), 2.);
                assert_eq!(
                    object.position(),
                    p.objects.instances.last().unwrap().position()
                );
                waves += 1;
            }
            // 和战斗循环一样交付 17h。接收端无控制权，不能只凭自己的动画终点注销对象。
            let mut removals = vec![];
            p.objects.publish_removals(&mut removals)?;
            for packet in removals {
                assert_eq!(packet.opcode, DESTROY_OBJECT);
                let id = DestroyObjectPacket::decode_body(&packet.body)?.0;
                assert!(
                    peer.objects
                        .instances
                        .iter()
                        .any(|o| o.peer_id == Some(id) && o.definition.index == 20027)
                );
                peer.objects.receive_destroy(id)?;
                removed += 1;
            }
            boxes |= p
                .objects
                .instances
                .iter()
                .any(|o| !o.attack_boxes().is_empty());
        }
        assert_eq!(cost, 1);
        assert_eq!(states.len(), 2, "{states:?}");
        assert_eq!(states[0], (1000, vec![0]));
        assert_eq!(states[1].1, vec![1, weight]);
        // 7973A4 在带冲击的状态入口发一次，788F7E 在主体第 1 帧又发一次，不能按同名标签合并。
        for player in [&p, &peer] {
            check_sound(player, "SM_MUSSANG_START", 1);
            check_sound(player, "SM_MUSSANG_WEAK", usize::from(weight == 0));
            check_sound(player, "MUSSANG_ATK_01", usize::from(weight == 0));
            check_sound(player, "MUSSANG_ATK_02", if weight == 0 { 0 } else { 2 });
        }
        if release > 0 {
            assert_eq!(states[1].0, release);
        } else {
            assert!(states[1].0 >= 4000);
        }
        assert_eq!(waves, i32::from(weight > 0));
        assert_eq!(boxes, weight > 0);
        assert_eq!(removed, waves);
        assert!(p.objects.instances.is_empty() && peer.objects.instances.is_empty());
    }
    Ok(())
}
