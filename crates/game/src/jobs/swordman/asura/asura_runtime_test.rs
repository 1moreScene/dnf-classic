//! 真实快捷键、两阶段施法、受击回调与原版地图通行条件。
use super::*;
use crate::{
    action::Key,
    character::equipment_effects::{AuraActor, AuraChanges},
    combat::character_hit::{DefenseHit, HitCharacter},
    input::BindingInputContext,
    passive_object::MovementBody,
    world::{CollisionFootprint, PassType},
};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, SET_STATE, SetStatePacket};

#[path = "bead_room_test.rs"]
mod bead_room_tests;

/// 将相关主动技能装到前三格。保留 PVF 原始消耗、冷却、维持和施法参数。
fn actor(a: &Archive) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 0, [600., 200., 0.], 0, 0, 60, 4)?;
    p.runtime.network_identity = Some([0x111, 22]);
    p.install_skills(a, &[[47, 5], [52, 3], [53, 5], [2, 1]])?;
    let slots = &mut p.runtime.skill_input.entries;
    for (i, id) in [47, 52, 2].into_iter().enumerate() {
        let index = slots
            .iter()
            .position(|s| *s == Some(id))
            .context("missing shortcut")?;
        slots.swap(i, index);
    }
    Ok(p)
}

/// 仅改变按键，所有状态都经过本地通知并同步到接收端。
fn step(
    p: &mut PlayerCharacter,
    device: &mut BindingInputContext,
    now: i32,
    slot: Option<usize>,
) -> Result<Vec<dnf_protocol::nudp::PeerMessage>> {
    step_on_map(p, device, now, slot, None)
}

/// 输入和报文沿用同一帧顺序，房间用真实地图处理角色和 PTL 的碰撞。
fn step_on_map(
    p: &mut PlayerCharacter,
    device: &mut BindingInputContext,
    now: i32,
    slot: Option<usize>,
    map: Option<&crate::world::CNRDMap>,
) -> Result<Vec<dnf_protocol::nudp::PeerMessage>> {
    for i in 0..3 {
        device
            .primary
            .set_key(p.skill_environment.bindings.shortcuts[i], slot == Some(i));
    }
    let keys = p
        .skill_environment
        .bindings
        .sample(device, &mut p.runtime, true);
    p.update(now, &keys, map)?;
    let mut out = vec![];
    p.apply_notifications(Some(&mut out))?;
    p.objects.publish_creations(1, &mut out)?;
    out.extend(p.objects.take_messages());
    p.objects.publish_removals(&mut out)?;
    Ok(out)
}

/// 波动刻印和杀意波动同时维持。没有受击的敌人只在范围内按时长损失生命。
#[test]
fn wave_switches_and_damage() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = actor(&a)?;
    let mut peer = actor(&a)?;
    peer.runtime.controlling = false;
    peer.objects.remote = true;
    let mut device = Default::default();
    let mut cost = 0;
    for now in (10..=3500).step_by(10) {
        peer.update(now, &Default::default(), None)?;
        for msg in step(
            &mut p,
            &mut device,
            now,
            match now {
                10 => Some(0),
                1600 => Some(1),
                _ => None,
            },
        )? {
            if msg.opcode == SET_STATE {
                let packet = SetStatePacket::decode_body(&msg.body)?;
                enter(&mut peer, p.runtime.action.state, &packet.arguments)?;
            }
        }
        if now == 10 {
            assert_eq!(p.runtime.casting.unwrap().skill, 47);
        }
        if now == 2400 {
            cost = p.usage.mp.value;
        }
    }
    for player in [&p, &peer] {
        assert!(player.runtime.common_skills.active(47));
        assert!(player.runtime.common_skills.active(52));
        for name in ["SM_WAVE_CARVING", "WAVE_CARVING_GET", "WAVE_CARVING",
            "WAVE_CARVING_LOOP", "SM_KILL_WAVE", "KILL_WAVE_LOOP"] {
            check_sound(player, name, 1);
        }
        assert_eq!(player.runtime.common_skills.wave_mark_count(), 1);
        assert!(
            player
                .effects
                .status_layers
                .iter()
                .any(|e| e.path.contains("wavemark/addmark1") && e.attached)
        );
        assert!(
            player
                .runtime
                .common_skills
                .changes()
                .any(|c| c.kind == 1 && c.value > 0.)
        );
    }
    assert!(p.usage.mp.value < cost, "{} >= {cost}", p.usage.mp.value);
    let me = AuraActor {
        identity: [0x111, 22],
        position: [600, 200, 0],
        team: 1,
        excluded: false,
    };
    let ally = AuraActor {
        identity: [0x111, 23],
        ..me
    };
    let enemy = AuraActor {
        identity: [0x211, 10],
        team: 2,
        ..me
    };
    let high = AuraActor {
        identity: [0x211, 11],
        position: [600, 200, 51],
        ..enemy
    };
    let actors = [me, ally, enemy, high];
    let mut changes = AuraChanges::default();
    p.advance_skill_auras(3500, me, &actors, &mut changes);
    let mut out = vec![];
    changes.append_to(&mut out);
    for id in [me.identity, ally.identity] {
        assert_eq!(
            out.iter()
                .filter(|(who, c)| *who == id && matches!(c.kind, 15 | 16) && c.value > 0.)
                .count(),
            2
        );
    }
    assert!(out.iter().all(|(id, _)| id[0] == 0x111));
    let size = crate::passive_object::visibility::BodySize {
        height: 90,
        idle_half_width: Some(37),
    };
    let heights = actors.map(|a| (a.identity, size)).into_iter().collect();
    let mut damage = vec![];
    for now in [3500, 4500] {
        p.damage_aura(now, 250., &actors, &heights, &mut damage)?;
    }
    assert_eq!(damage.len(), 1);
    assert_eq!(damage[0].0, enemy.identity);
    assert!(damage[0].1.tick(4500) < 0);
    let mut away = actors;
    away[2].position[0] += 1000;
    p.advance_skill_auras(4750, me, &away, &mut Default::default());
    p.damage_aura(5500, 250., &away, &heights, &mut damage)?;
    assert_eq!(damage.len(), 1);
    for now in (5500..=12000).step_by(50) {
        step(&mut p, &mut device, now, None)?;
    }
    assert_eq!(p.runtime.common_skills.wave_mark_count(), 2);
    for (slot, id) in [(0, 47), (1, 52)] {
        let time = 12100 + slot as i32 * 200;
        step(&mut p, &mut device, time, Some(slot))?;
        step(&mut p, &mut device, time + 100, None)?;
        assert!(!p.runtime.common_skills.active(id), "still on {id}");
        assert!(p.runtime.skills.skills[&id].isInCoolTime(time + 100));
    }
    assert_eq!(p.runtime.common_skills.wave_mark_count(), 2);
    step(&mut p, &mut device, 50000, None)?;
    assert_eq!(p.runtime.common_skills.wave_mark_count(), 0);
    check_sound(&p, "WAVE_CARVING", 2);
    check_sound(&p, "WAVE_CARVING_END", 1);
    check_sound(&p, "WAVE_CARVING_LOOP", 1);
    step(&mut p, &mut device, 52000, None)?;
    assert_eq!(p.runtime.resources.outputs.iter().filter(|e| matches!(
        e, crate::character::runtime_resources::ActionOutput::StopSoundGroup(14)
    )).count(), 1);
    Ok(())
}

/// 施法打断、STUCK、有效受击、受击增益淡出和到期。
#[test]
fn interruption_and_mind_flash() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = actor(&a)?;
    let mut device = Default::default();
    step(&mut p, &mut device, 10, Some(0))?;
    enter(&mut p, Action::Standing, &[])?;
    assert!(p.runtime.skills.skills[&47].isInCoolTime(10));
    assert!(!p.runtime.common_skills.active(47));
    for stuck in [true, false, false, false, false] {
        p.before_defense(DefenseHit {
            attack: &crate::attack::AttackInfo {
                damage: 55.,
                damage_reaction: 1,
                ..Default::default()
            },
            direction: Direction::Right,
            contact: crate::collision::CollisionBox::from_bounds([0, 0, 25, 20, 10, 30]),
            stuck,
            seed: None,
            attacker_flags: 0x211,
        })?;
        p.after_defense([0x211, 1])?;
        if stuck {
            assert_eq!(p.runtime.common_skills.mind_flash_count(), 0);
        }
    }
    assert_eq!(p.runtime.common_skills.mind_flash_count(), 3);
    assert_eq!(
        p.runtime.common_skills.status_changes(10)
            .filter(|(change, _, skill)| change.kind == 1 && *skill == Some(53))
            .count(),
        3
    );
    assert!(
        p.effects
            .following
            .iter()
            .any(|e| e.path.contains("mindflashhead"))
    );
    let duration = p.runtime.skills.skills[&53].level_data(1, 5, None);
    step(&mut p, &mut device, 10 + duration - 250, None)?;
    assert_eq!(
        p.effects
            .status_layers
            .iter()
            .filter(|e| e.path.contains("mindflash") && e.alpha == Some(127))
            .count(),
        2
    );
    assert_eq!(
        p.runtime
            .common_skills
            .changes()
            .filter(|c| c.kind == 1)
            .count(),
        3
    );
    step(&mut p, &mut device, 10 + duration, None)?;
    assert!(p.effects.status_layers.is_empty());
    assert_eq!(p.runtime.common_skills.mind_flash_count(), 0);
    assert!(p.runtime.common_skills.status_changes(10 + duration)
        .all(|(change, _, _)| change.kind != 1));
    Ok(())
}

/// 20032 本身 PASS ALL。敌方物件的足迹可阻挡，即使其动画没有任何受击框。
#[test]
fn bead_move_collision() -> Result<()> {
    let a = crate::test_archive()?;
    for pass in [
        PassType::PassAll,
        PassType::PassOnlyFloatType,
        PassType::DoNotPass,
    ] {
        let mut p = actor(&a)?;
        let mut peer = actor(&a)?;
        peer.runtime.controlling = false;
        peer.objects.remote = true;
        for player in [&mut p, &mut peer] {
            player.runtime.resources.facing = Direction::Right;
            asura::grant_mark(
                &mut player.runtime,
                &mut player.skill_environment.modifier,
                0,
            )?;
            player.objects.install_bodies(
                vec![MovementBody {
                    key: Key::Passive(None, 999),
                    foot: CollisionFootprint {
                        position: [810, 200, 0],
                        width: 24,
                        depth: 12,
                        team: 200,
                        bounded_by_map: false,
                    },
                    pass: Some(pass),
                    passage: Default::default(),
                    damage: Vec::new(),
                }]
                .into(),
            );
        }
        let mut device = Default::default();
        let (mut sent, mut destroyed, mut beyond) = (0, 0, false);
        for now in (10..=1300).step_by(10) {
            peer.update(now, &Default::default(), None)?;
            for msg in step(&mut p, &mut device, now, (now == 10).then_some(2))? {
                match msg.opcode {
                    SET_STATE => {
                        let packet = SetStatePacket::decode_body(&msg.body)?;
                        enter(&mut peer, p.runtime.action.state, &packet.arguments)?;
                    }
                    CREATE_PASSIVE_OBJECT => {
                        assert!(peer.receive_mastery_object(&msg.body, 1, now)?);
                        let bead = p.objects.instances.last().unwrap();
                        assert_eq!(bead.definition.index, 20032);
                        assert_eq!(bead.width, Some([1, 1]));
                        sent += 1;
                    }
                    DESTROY_OBJECT => {
                        let bead = peer
                            .objects
                            .instances
                            .iter()
                            .find(|o| !o.dead)
                            .context("peer did not wait for 17")?;
                        let id = bead.local_identity();
                        assert_eq!(msg.body, id.map(u16::to_le_bytes).concat());
                        peer.objects.receive_destroy(id)?;
                        peer.objects.receive_destroy(id)?;
                        destroyed += 1;
                    }
                    _ => {}
                }
            }
            beyond |= p.objects.instances.iter().any(|o| o.position()[0] > 830);
            if destroyed != 0 {
                peer.update(now + 1, &Default::default(), None)?;
                for player in [&mut p, &mut peer] {
                    assert!(player.objects.instances.iter().all(|o| o.dead));
                    let mut tail = player
                        .objects
                        .effects
                        .iter()
                        .filter(|e| e.path.ends_with("eg-ball-end.ani"));
                    let end = tail.next().context("no independent collision animation")?;
                    assert!(end.independent);
                    assert!(tail.next().is_none());
                }
                assert!(
                    !peer
                        .objects
                        .take_messages()
                        .iter()
                        .any(|m| m.opcode == DESTROY_OBJECT)
                );
                break;
            }
        }
        assert_eq!(sent, 1);
        assert_eq!(
            destroyed,
            i32::from(pass == PassType::DoNotPass),
            "{pass:?}"
        );
        assert_eq!(beyond, pass != PassType::DoNotPass, "{pass:?}");
    }
    Ok(())
}

/// 4E2F26 在控制者与副本上都判断余量，同时开关只扣一份合计并保留已经取得的印。
#[test]
fn maintain_and_room_change() -> Result<()> {
    let a = crate::test_archive()?;
    for controlled in [true, false] {
        let mut p = actor(&a)?;
        let mut device = Default::default();
        for now in (10..=2500).step_by(10) {
            step(
                &mut p,
                &mut device,
                now,
                match now {
                    10 => Some(0),
                    1500 => Some(1),
                    _ => None,
                },
            )?;
        }
        p.leave_room_objects(2500)?;
        p.update(2520, &Default::default(), None)?;
        p.update(2530, &Default::default(), None)?;
        check_sound(&p, "KILL_WAVE_LOOP", 2);
        check_sound(&p, "WAVE_CARVING_LOOP", 2);
        check_sound(&p, "WAVE_CARVING", 1);
        assert!(p.runtime.common_skills.active(47));
        assert!(p.runtime.common_skills.active(52));
        p.runtime.controlling = controlled;
        p.usage.mp.value = 0;
        p.update(3500, &Default::default(), None)?;
        assert!(!p.runtime.common_skills.active(47));
        assert!(!p.runtime.common_skills.active(52));
        assert_eq!(p.runtime.common_skills.wave_mark_count(), 1);
        assert!(p.runtime.skills.skills[&52].isInCoolTime(3500));
    }
    Ok(())
}

/// 792633 可驱散的范围父对象只占一份。原有刻印和生成器按各自时钟维持。
#[test]
fn swordman_dispel_wave() -> Result<()> {
    use crate::character::runtime_resources::ActionOutput;
    let a = crate::test_archive()?;
    for case in ["single", "all", "death"] {
        let mut p = actor(&a)?;
        let mut device = Default::default();
        for now in (10..=2500).step_by(10) {
            let key = match now {
                10 => Some(0),
                1500 => Some(1),
                _ => None,
            };
            step(&mut p, &mut device, now, key)?;
        }
        let me = AuraActor {identity:[0x111, 22], position:[600, 200, 0], team:1, excluded:false};
        let mut changes = AuraChanges::default();
        let mut rows = vec![];
        changes.begin(&[me]);
        p.advance_skill_auras(2500, me, &[me], &mut changes);
        changes.append_to(&mut rows);
        assert_eq!(rows.len(), 2);
        let r = &mut p.runtime;
        assert!(r.common_skills.has_dispellable());
        assert!(r.common_skills.active(52) && r.common_skills.active(47));
        r.resources.outputs.clear();
        if case == "single" {
            assert!(r.common_skills.remove_one_dispellable(&mut r.resources.enchantments));
            assert!(!r.common_skills.remove_one_dispellable(&mut r.resources.enchantments));
            p.flush_dispel()?;
        } else if case == "death" {
            let before = p.usage.mp.value;
            p.runtime.hp.dead = true;
            p.update(2501, &Default::default(), None)?;
            assert_eq!(p.usage.mp.value, before);
            assert!(!p.runtime.common_skills.active(52));
            assert!(p.runtime.common_skills.active(47));
            assert_eq!(p.runtime.common_skills.wave_mark_count(), 1);
            p.revive(1)?;
        } else {
            p.disenchant()?;
        }
        p.disenchant()?;
        let r = &p.runtime;
        assert!(r.common_skills.active(47));
        assert_eq!(r.common_skills.wave_mark_count(), 1);
        assert!(!r.common_skills.has_dispellable());
        assert!(!r.common_skills.active(52));
        assert!(r.skills.skills[&52].isInCoolTime(2501));
        for group in [7, 8] {
            assert_eq!(r.resources.outputs.iter().filter(|e| matches!(
                e, ActionOutput::StopSoundGroup(id) if *id == group
            )).count(), 1);
        }
        rows.clear();
        changes.begin(&[me]);
        p.advance_skill_auras(2501, me, &[me], &mut changes);
        changes.append_to(&mut rows);
        assert!(rows.is_empty());
    }
    Ok(())
}

/// 5CB4C0 上限独立于持续生成器。每枚印都有自己的消失位置。
#[test]
fn consume_marks_together() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = actor(&a)?;
    let mut device = Default::default();
    step(&mut p, &mut device, 10, Some(2))?;
    assert_eq!(p.runtime.action.state, Action::Standing);
    for n in 1..=6 {
        asura::grant_mark(&mut p.runtime, &mut p.skill_environment.modifier, 10 * n)?;
    }
    step(&mut p, &mut device, 1600, None)?;
    assert_eq!(p.runtime.common_skills.wave_mark_count(), 5);
    check_sound(&p, "WAVE_CARVING", 5);
    check_sound(&p, "WAVE_CARVING_LOOP", 1);
    let expiry = 50 + p.runtime.skills.skills[&47].static_data(1, None);
    let mut max = 0;
    for now in (expiry..=expiry + 850).step_by(10) {
        step(&mut p, &mut device, now, None)?;
        let points: BTreeSet<_> = p
            .effects
            .status_layers
            .iter()
            .filter(|e| e.path.ends_with("wavemark/remove.ani"))
            .map(|e| e.offset)
            .collect();
        max = max.max(points.len());
    }
    assert_eq!(max, 5);
    check_sound(&p, "WAVE_CARVING_END", 1);
    assert_eq!(p.runtime.common_skills.wave_mark_count(), 0);
    assert!(p.effects.status_layers.is_empty());
    Ok(())
}

/// 784BB0 从实际 20032 运动实例取方向和 PTL。在窗口两端验证技能消耗、跨席位 17 和 19 的重放。
#[test]
fn reflect_guard_mark() -> Result<()> {
    let a = crate::test_archive()?;
    let mut owner = actor(&a)?;
    let mut copy = actor(&a)?;
    copy.runtime.controlling = false;
    copy.objects.remote = true;
    for p in [&mut owner, &mut copy] {
        p.runtime.resources.facing = Direction::Right;
        asura::grant_mark(&mut p.runtime, &mut p.skill_environment.modifier, 0)?;
    }
    let mut device = Default::default();
    for now in (10..=1300).step_by(10) {
        copy.update(now, &Default::default(), None)?;
        for msg in step(&mut owner, &mut device, now, (now == 10).then_some(2))? {
            if msg.opcode == SET_STATE {
                let packet = SetStatePacket::decode_body(&msg.body)?;
                enter(&mut copy, owner.runtime.action.state, &packet.arguments)?;
            }
            if msg.opcode == CREATE_PASSIVE_OBJECT {
                assert!(copy.receive_mastery_object(&msg.body, 1, now)?);
            }
        }
        if !copy.objects.instances.is_empty() { break; }
    }
    let source = copy.objects.instances.last_mut().context("missing guard projectile")?;
    let id = source.local_identity();
    assert!(source.is_projectile());
    let contact = crate::collision::CollisionBox::from_bounds([0, 0, 25, 20, 10, 31]);
    let guard = Action::for_job(State::Guard);
    let identity = [0x111, 23];
    let defender = |dir: Direction, controlling: bool| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(&a, 0, [800., 200., 0.], 0, 0, 60, 4)?;
        p.runtime.network_identity = Some(identity);
        p.runtime.controlling = controlling;
        p.install_skills(&a, &[[1, 1], [2, 1], [47, 1]])?;
        enter(&mut p, guard, &[0, 0, 0, dir as i32])?;
        Ok(p)
    };
    let direction = source.direction(800);
    let mut p = defender(direction, true)?;
    let end = p.runtime.skills.skills[&2].static_data(0, None);
    assert_eq!(end, 250);
    let mut late = defender(direction, true)?;
    late.runtime.resources.now_ms = end + 1;
    assert!(!late.intercept_projectile(source, contact)?);
    let mut rear = defender(direction.opposite(), true)?;
    assert!(!rear.intercept_projectile(source, contact)?);
    let mut poor = defender(direction, true)?;
    poor.usage.mp.value = 0;
    assert!(!poor.intercept_projectile(source, contact)?);
    let movement = source.particle.take();
    assert!(!p.intercept_projectile(source, contact)?);
    source.particle = movement;
    let mut remote = defender(direction, false)?;
    let caster = owner.objects.instances.last_mut().unwrap();
    assert!(!remote.intercept_projectile(caster, contact)?);
    assert!(!owner.objects.receive_interception(id, [0x111, 24])?);
    assert!(!source.dead);
    p.runtime.resources.now_ms = end;
    let mp = p.usage.mp.value;
    assert!(p.intercept_projectile(source, contact)?);
    assert!(source.dead);
    assert!(p.usage.mp.value < mp);
    assert_eq!(p.runtime.common_skills.wave_mark_count(), 0);
    let args = p.runtime.pending_request().unwrap().arguments.clone();
    assert_eq!(args, [1, 40, 1, direction as i32]);
    let out = p.objects.take_messages();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].opcode, DESTROY_OBJECT);
    assert!(owner.objects.receive_interception(id, identity)?);
    assert!(!owner.objects.receive_interception(id, identity)?);
    let mut replies = Vec::new();
    owner.objects.publish_removals(&mut replies)?;
    assert!(replies.is_empty());
    for player in [&mut p, &mut remote] {
        enter(player, guard, &args)?;
        assert_eq!(player.runtime.common_skills.wave_mark_count(), 1);
        let sounds: Vec<_> = player.runtime.resources.outputs.iter().filter_map(|event| match event {
            crate::character::runtime_resources::ActionOutput::SoundResource(name)
                if matches!(name.as_str(), "SWD_GUARDED" | "WAVE_CARVING") => Some(name.as_str()),
            _ => None,
        }).collect();
        assert_eq!(sounds, ["SWD_GUARDED", "WAVE_CARVING"]);
        check_sound(player, "WAVE_CARVING_LOOP", 1);
        assert_eq!(player.runtime.physics.axes[0].velocity, 0.);
    }
    Ok(())
}

/// 波动刻印拒绝同帧错误重入时保留原层，只有真正打断准备动作时启动冷却。
#[test]
fn casting_swordman_rejected_preparation_keeps_mark() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = actor(&a)?;
    step(&mut p, &mut Default::default(), 10, Some(0))?;
    let before = p.effects.snapshot_layers();
    let end = p.runtime.skills.skills[&47].cool_time_end_ms;
    for bad in [&[0, 0, 47][..], &[0, 0, 47, 0, 0, 0, 4, 4], &[2], &[1, 9]] {
        assert!(enter(&mut p, Action::Casting, bad).is_err());
        assert_eq!(p.runtime.casting.unwrap().skill, 47);
        assert_eq!(p.effects.snapshot_layers(), before);
        assert_eq!(p.runtime.skills.skills[&47].cool_time_end_ms, end);
    }
    enter(&mut p, Action::Standing, &[])?;
    assert!(p.runtime.skills.skills[&47].isInCoolTime(10));
    assert!(p.runtime.casting.is_none());
    Ok(())
}
