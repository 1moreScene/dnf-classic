//! 523F20 的等级分派和 4BFB20 的 0E 正文经两个真实 MAP 怪物实例往返。
use super::*;
use crate::{
    attack::AttackActiveStatus,
    character::active_status::{ActiveStatus::Poison, ActiveStatusSource},
    random::SeededRandom,
};

/// 目标一级、施加者六十级时，普通场景能中毒。切换房间模式后，即使沿用接收端已分配的槽也必须重新判定。
#[test]
fn status_projection_monster_mode_and_removal() -> Result<()> {
    let (a, maps) = antberr_archive();
    let (room, mut host, group) = placement_with_maps(a, maps, 3, 0, 1)?;
    let mut peer = Battle::load(a, maps, &room, false, 0)?;
    host.install_control(11, Some(group.clone()), 0);
    peer.install_control(22, Some(group), 0);
    host.monsters[0].set_master(Some(11), 0);
    peer.monsters[0].set_master(Some(11), 0);
    let mut p = actor(a, 11, [180, 60, 0])?;
    p.runtime.level = 60;
    let source = ActiveStatusSource::character(&p.runtime)?;
    let slot = AttackActiveStatus {
        status: Poison as i32,
        level: 1,
        probability: 100.,
        duration: 4000,
        parameters: vec![100],
        ..Default::default()
    };
    let seed = (0..)
        .find(|&seed| (1000..2000).contains(&(SeededRandom { seed }.next_value() % 10000)))
        .unwrap();
    let m = &mut host.monsters[0];
    let id = m.identity();
    for mode in [3, 4, 6, 7, 9, 10] {
        p.runtime.resources.statuses.mode = mode;
        p.runtime.damage.random.borrow_mut().seed = seed;
        m.install_hit_statuses(
            &mut p.runtime,
            std::slice::from_ref(&slot),
            [0x111, 11],
            None,
            0,
            None,
            false,
            false,
        )?;
        let states = m.statuses.as_mut().unwrap();
        assert_eq!(states.mode, mode);
        assert_eq!(states.outgoing.len(), usize::from(mode == 3), "模式 {mode}");
        assert_eq!(states.has(Poison), mode == 3, "模式 {mode}");
        if mode != 3 {
            continue;
        }
        let clear = AttackActiveStatus {
            level: 1,
            duration: 0,
            ..Default::default()
        };
        assert!(states.request_monster_status(id, Poison, &clear, source, 1)?);
        assert!(!states.has(Poison));
        let wire = transfer(
            0,
            states
                .outgoing
                .drain(..)
                .map(|p| p.message())
                .collect::<Result<_>>()?,
        )?;
        assert_eq!(wire.len(), 2);
        for (i, msg) in wire.iter().enumerate() {
            let packet = ActiveStatusPacket::decode_body(&msg.body)?;
            assert_eq!(
                (packet.status, packet.level),
                (Poison as u8, u16::from(i == 0))
            );
            assert_eq!(packet.duration == 0, i == 1);
            assert!(!peer.receive_monster_status(a, 33, &packet, source, i as i32)?);
            assert!(peer.receive_monster_status(a, 11, &packet, source, i as i32)?);
            let received = peer.monsters[0].statuses.as_ref().unwrap();
            assert_eq!(received.has(Poison), i == 0);
            assert!(received.outgoing.is_empty());
        }
    }
    Ok(())
}

/// 用 15 的正文分别创建本地和接收端临时物件。偏移一格的 13 必须被拒绝，正确接触仍走原受击结算。
#[test]
fn status_projection_temporary_contact() -> Result<()> {
    use crate::{
        character::active_status::StatusAttack,
        collision::CollisionBox,
        combat::{character_hit::receive_status_hit, hit_dispatch::quantize_hit_contact},
    };
    use dnf_protocol::peer::{HitPacket, StatusObjectPacket};
    let (a, maps) = antberr_archive();
    let (_, battle, _) = placement_with_maps(a, maps, 3, 0, 1)?;
    let mut source = actor(a, 11, [180, 60, 0])?;
    let owner = source.runtime.network_identity.unwrap();
    let contact = CollisionBox {
        origin: [200., 60., 50.],
        size: [5., 10., 15.],
    };
    let mut draws = [0, 90, 119].into_iter();
    for attack in [
        StatusAttack::Stone {
            damage: 50,
            owner: Some(owner),
        },
        StatusAttack::lightning(50, owner, contact, || draws.next().unwrap()),
        StatusAttack::Burn {
            damage: 50,
            filter_team: false,
        },
    ] {
        let mut original: Option<Vec<u8>> = None;
        for local in [true, false] {
            let mut target = actor(a, 22, [200, 60, 0])?;
            target.runtime.controlling = true;
            target.runtime.resources.motions.advance(0)?;
            let mut packet = if let Some(body) = original.as_deref() {
                StatusObjectPacket::decode_body(body)?
            } else {
                attack.packet(&target.runtime)?
            };
            if packet.index == StatusAttack::LIGHTNING {
                assert_eq!(packet.position, [200, 60, 50]);
                assert_eq!(packet.contact, [170, 60, 79, 5, 10, 15]);
            }
            let mut object =
                StatusAttack::create(a, &mut target.objects, &mut packet, local.then_some(1), 0)?;
            original = Some(packet.message().body);
            let [x, y, z, w, d, h] = packet.contact.map(f32::from);
            let (contact_x_bits, contact_remaining) = quantize_hit_contact(CollisionBox {
                origin: [x, y, z],
                size: [w, d, h],
            });
            let mut hit = HitPacket {
                attacker: packet.identity,
                target: packet.target,
                contact_x_bits,
                contact_remaining,
                stuck: false,
                random_seed: 0,
            };
            hit.contact_remaining[0] += 1;
            assert!(
                !receive_status_hit(&hit, None, &mut target, &battle.rules, &mut object)?.received
            );
            hit.contact_remaining[0] -= 1;
            let before = target.runtime.hp.value;
            let source = packet
                .owner
                .map(|_| &mut source as &mut dyn crate::combat::character_hit::HitCharacter);
            let result = receive_status_hit(&hit, source, &mut target, &battle.rules, &mut object)?;
            assert!(
                result.received && target.runtime.hp.value < before,
                "物件 {} 本机 {local}",
                packet.index
            );
            assert!(result.report.is_some());
        }
    }
    Ok(())
}

/// 猛龙首击由剑魂发出，怪物交给另一席结算。冲刺后两席攻击者坐标不同，13、14 仍应一致。
#[test]
fn delayed_contact_rapid_lightning() -> Result<()> {
    use crate::{
        character::{
            StateRequest,
            active_status::{ActiveStatus::Lightning, StatusAttack},
        },
        collision::CollisionBox,
        combat::{damage_number::DamageNumber, hit_receive::hit_contact},
        jobs::swordman::state::SwordmanState,
    };
    let (pvf, maps) = antberr_archive();
    let (room, mut local, group) = placement_with_maps(pvf, maps, 3, 0, 1)?;
    let mut remote = Battle::load(pvf, maps, &room, false, 0)?;
    local.install_control(11, Some(group.clone()), 0);
    remote.install_control(22, Some(group), 0);
    let owner = [0x111, 11];
    let target = local.monsters[0].identity();
    let make = |control| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(pvf, 0, [300., 180., 0.], 5, 0, 60, 1)?;
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = control;
        p.runtime.damage.clock = || 0;
        p.install_skills(pvf, &[[27, 1], [4, 7], [72, 1]])?;
        for args in [[0, 1], [1, 4]] {
            p.receive_state(&StateRequest {
                state: CharacterState::for_job(SwordmanState::RapidMoveSlash),
                arguments: args.to_vec(),
                priority: 1,
                sent: true,
            })?;
        }
        // 只固定触发概率，感电等级、次数、伤害和追击延时都从原技能读。
        let attack = &mut p.runtime.resources.motions.attack;
        attack.stuck = -100.;
        attack.critical_hit = 100.;
        attack
            .active_status
            .iter_mut()
            .find(|s| s.status == Lightning as i32)
            .unwrap()
            .probability = 100.;
        Ok(p)
    };
    let mut p = make(true)?;
    let mut copy = make(false)?;
    let mut controller = actor(pvf, 22, [100, 180, 0])?;
    let bounds = CollisionBox::from_bounds([330, 180, 25, 20, 10, 10]);
    let first =
        crate::global::network::SendHitObjectPacketWithNoStuck(&mut p, owner, target, bounds);
    for (battle, player, controls) in [(&mut local, &mut p, false), (&mut remote, &mut copy, true)]
    {
        let m = &mut battle.monsters[0];
        m.set_master(Some(22), 0);
        m.hp = 100000;
        m.position = [340., 180., 0.];
        m.animation.advance(0)?;
        assert!(m.receive_attack(
            player,
            &first,
            controls,
            &battle.rules,
            &mut battle.effects,
            None
        )?);
        assert_eq!(m.take_damage_reports().len(), usize::from(controls));
        if controls {
            let states = m.statuses.as_mut().unwrap();
            assert!(states.has(Lightning));
            states.attacks.clear();
        }
        battle.effects.clear();
        m.position = [410., 210., 95.];
        m.right = false;
        m.switch(State::Damage, 1)?;
        m.animation.advance(1)?;
        player.runtime.resources.now_ms = 200;
    }
    let mut messages = vec![];
    p.objects.publish_creations(0, &mut messages)?;
    let wire = transfer(0, messages)?;
    assert!(copy.receive_mastery_object(&wire[0].body, 0, 0)?);
    for msg in &wire[1..] {
        let event = DualSwordHitPacket::decode_body(&msg.body)?;
        assert!(event.follow_owner);
        assert_eq!(event.center, [340, 185, 30]);
        assert!(copy.receive_dual_hit(event));
    }
    p.runtime.physics.axes[0].position = 80.;
    p.runtime.physics.axes[1].position = 160.;
    let m = &local.monsters[0];
    let frame = m
        .attack_body()
        .body_images
        .current(
            &local.monster_resources.frames,
            &m.animation,
            m.motion_scale(),
        )?
        .unwrap();
    let expected = [410 - frame.right, 165, 95];
    assert!(frame.right != 0 && expected[0] > 120);
    local.advance_dual_hit(&mut p, 199, true)?;
    assert!(local.hits.is_empty());
    if std::env::var_os("DNF_DELAYED_COMPARE").is_some() {
        let m = &local.monsters[0];
        let motion = m.attack_body();
        assert_eq!(m.animation.frame, Some(0));
        assert_eq!(m.motion_scale(), 1.);
        let o = p
            .objects
            .instances
            .iter_mut()
            .find(|o| o.definition.index == 20029)
            .unwrap();
        let (_, event) = o.next_dual(200, Some).unwrap();
        // 无动画跳过两轴限制。空图仍有动画，X 退到受体原点，Z 使用缓存高度。
        for (image, point) in [
            (None, [120, 165, 30]),
            (Some(Default::default()), [410, 165, 95]),
        ] {
            let contact =
                event.contact([80, 160, 0], m.position(), m.right, m.hit_height(), || {
                    Ok(image)
                })?;
            assert_eq!(contact.center(), point);
        }
        let mut samples = vec![];
        for scaled in [false, true] {
            let mut clock = m.animation.clone();
            if scaled {
                clock.image_rate = Some([1.5; 2]);
                clock.set_flip_type(1);
            }
            for right in [false, true] {
                for owner in [[80, 160, 0], [370, 200, 80], [720, 230, 300]] {
                    let point =
                        event.contact(owner, m.position(), right, m.hit_height(), || {
                            motion.body_images.current(
                                &local.monster_resources.frames,
                                &clock,
                                m.motion_scale(),
                            )
                        })?;
                    samples.push((owner, right, scaled, point.center()));
                }
            }
        }
        println!(
            "delayed-hit {}",
            serde_json::to_string(&(&motion.body, m.hit_height(), samples))?
        );
    }
    local.advance_dual_hit(&mut p, 200, true)?;
    assert_eq!(local.hits.len(), 1);
    let hit = HitPacket::decode_body(&local.hits[0].encode_body())?;
    assert!(!hit.stuck);
    assert_eq!(hit_contact(&hit).center(), expected);
    assert_eq!(hit_contact(&hit).size, [0.; 3]);
    assert_eq!(local.monsters[0].hp, 100000);
    assert!(remote.receive_hit(&mut copy, hit.clone())?);
    for battle in [&local, &remote] {
        assert_eq!(
            battle.effects.last().unwrap().position,
            [expected[0], 210, expected[2]]
        );
    }
    let m = &mut remote.monsters[0];
    let reports = m.take_damage_reports();
    assert_eq!(reports.len(), 1);
    let report = HpDamagePacket::decode_body(&reports[0].message().body)?;
    assert!(report.critical && report.applied > 0);
    let number = DamageNumber::hit(report, m.position()[1], true, false, || 0);
    assert_eq!(number.position, [expected[0] - 10, 210, 135]);
    assert_eq!(number.flags, 17);
    let attacks = std::mem::take(&mut m.statuses.as_mut().unwrap().attacks);
    assert_eq!(attacks.len(), 1);
    let obj = attacks[0].packet_for(m.identity(), m.position(), m.hit_height());
    assert_eq!(obj.index, StatusAttack::LIGHTNING);
    assert_eq!(obj.position.map(i32::from), expected);
    assert_eq!(obj.contact[3..], [0; 3]);
    for (a, b) in obj.contact.iter().zip(expected) {
        assert!((-30..30).contains(&(i32::from(*a) - b)));
    }
    let (obj, extra) = remote
        .immediate_hit(pvf, &mut controller, obj, None, None)?
        .unwrap();
    assert_eq!(obj.contact, hit_contact(&extra).temporary_contact());
    let replay = StatusObjectPacket::decode_body(&obj.message().body)?;
    assert!(
        local
            .immediate_hit(pvf, &mut p, replay, Some(extra), None)?
            .is_some()
    );
    assert!(
        remote.monsters[0]
            .statuses
            .as_ref()
            .unwrap()
            .attacks
            .is_empty()
    );
    assert!(!remote.receive_hit(&mut copy, hit)?);
    Ok(())
}

/// 同一 13 在扣血端击杀、在观察端保留原生命。两端必须各播放一组 +104，死亡清槽不提前截断。
#[test]
fn equipment_completion_weakness_lethal_peer() -> Result<()> {
    use crate::character::{action_entry::ActionEntryEnvironment, motion_player::AttackSelection};
    use dnf_protocol::peer::HitPacket;
    let (a, maps) = antberr_archive();
    let (room, mut host, group) = placement_with_maps(a, maps, 3, 0, 1)?;
    let mut peer = Battle::load(a, maps, &room, false, 0)?;
    host.install_control(11, Some(group.clone()), 0);
    peer.install_control(22, Some(group), 0);
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(a)?;
    let gear = crate::character::equipment::EquipmentRules::load(a)?.test_gear(a, &catalog, 0, &[27713])?;
    for (b, controller) in [(&mut host, true), (&mut peer, false)] {
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        m.hp = 1;
        m.animation.advance(0)?;
        let [x, y, _] = m.position();
        let mut p = actor(a, 11, [x - 30, y, 0])?;
        p.runtime.controlling = controller;
        let r = &mut p.runtime.resources;
        gear.install_attacks(r);
        let handle = r.load_attack(a, AttackSelection::Normal(0))?;
        r.install_attack_info(handle)?;
        r.statuses.room_seed = 0;
        let hit = HitPacket {
            attacker: [0x111, 11],
            target: m.identity(),
            contact_x_bits: (x as f32).to_bits(),
            contact_remaining: [y as i16, 30, 2, 2, 2],
            random_seed: 109,
            stuck: false,
        };
        assert!(m.receive_attack(&mut p, &hit, controller, &b.rules, &mut b.effects, None)?);
        assert_eq!(m.hp, if controller { 0 } else { 1 });
        for now in [0, 100, 1600] {
            m.advance_equipment(now, controller)?;
            let pos = m.position();
            let states = m.statuses.as_mut().context("受击层提前清除")?;
            states.advance_visuals(a, &mut p.particles, pos, m.right, now)?;
            let n = states.layers().filter(|l| l.path.contains("/weakness")).count();
            assert_eq!(n, if now < 1600 { 2 } else { 0 });
        }
        m.advance_equipment(1601, controller)?;
        if controller {
            assert!(m.statuses.is_none());
        }
    }
    Ok(())
}
