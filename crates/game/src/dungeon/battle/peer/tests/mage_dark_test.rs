//! 16、18 与元素师技能在洛兰用正式命中框生成 13h，目标席扣血后以 14h 反馈到来源席。
use super::*;
use crate::character::{StateRequest, state::CharacterState};
use crate::passive_object::PassiveObject;
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket, SET_STATE, SetStatePacket};

/// 74E9A0 在发射前瞄准，首次施放时场上尚无杰克爆弹或雪人，也必须读取本帧的真实怪物。
#[test]
fn mage_missile_first_cast_aim() -> Result<()> {
    let (pvf, _, mut world, group) = map_fixture(3, 60)?;
    world.install_control(11, Some(group), 0);
    for m in &mut world.monsters {
        m.set_master(Some(11), 0);
        m.position = [1000., 700., 0.];
        m.animation.advance(0)?;
    }
    for (right, delta) in [(true, 10), (false, -10)] {
        let owner = [0x111, 11];
        let mut p = PlayerCharacter::load_job(&pvf, 3, [400., 230., 0.], 2, 0, 60, 1)?;
        p.runtime.network_identity = Some(owner);
        p.runtime.resources.facing = if right {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        p.install_skills(&pvf, &[[11, 1]])?;
        p.objects.install_scene(owner, false, Arc::from([]));
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments: vec![0, 0, 11, 420, 300, 0, 4, 4],
            priority: 1,
            sent: true,
        })?;
        world.monsters[0].position = [if right { 644. } else { 156. }, (230 + delta) as f32, 50.];
        assert!(p.objects.instances.is_empty());
        assert!(!world.projectile_targets(&p.runtime).is_empty());
        p.set_projectile_targets(&world);
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments: vec![1],
            priority: 1,
            sent: true,
        })?;
        let mut outgoing = Vec::new();
        p.objects.publish_creations(0, &mut outgoing)?;
        let packet =
            PassiveObjectPacket::decode_body(&outgoing.first().context("missing 23007")?.body)?;
        assert_eq!(packet.index, 23007);
        assert_eq!(packet.motion.yaw, if right { 9 } else { -9 });
        assert_eq!(packet.motion.life, 700);
        assert_eq!(packet.data, [65, 0, 0, 0, 70]);
    }
    Ok(())
}

/// 只让施法者发送 15h。观察席按真实武器伤害和当前 OBJ 判交，同帧重复 13h 必须拒绝。
#[test]
fn mage_elementalist_dark_monster_hit() -> Result<()> {
    // 提高同地图摆放怪物的等级，保留 13h 后施加 0E 所需的存活受体。
    let (pvf, room, _, group) = map_fixture(3, 60)?;
    let maps = MapCatalog::load(&pvf)?;
    for (skill, prepare, release, motion, rate, charge) in [
        (16, 500, 600, 3, 4, 800),
        (18, 600, 600, 0, 4, 800),
        (26, 800, 700, 1, 4, 1000),
        (27, 1000, 800, 1, 4, 1000),
        (31, 200, 10000, 3, 4, 500),
        (57, 700, 600, 1, 4, 0),
        (58, 1200, 800, 1, 0, 1500),
    ] {
        let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
        let mut guest = Battle::load(&pvf, &maps, &room, false, 0)?;
        host.install_control(11, Some(group.clone()), 0);
        guest.install_control(22, Some(group.clone()), 0);
        for b in [&mut host, &mut guest] {
            let m = &mut b.monsters[0];
            m.set_master(Some(11), 0);
            m.next_think = i32::MAX;
            m.animation.advance(0)?;
        }
        let owner = [0x111, 22];
        let cast = |local: bool| -> Result<PlayerCharacter> {
            let mut p = PlayerCharacter::load_job(&pvf, 3, [180., 60., 0.], 2, 0, 60, 1)?;
            p.runtime.network_identity = Some(owner);
            p.runtime.resources.facing = MovementDirection::Right;
            p.runtime.controlling = local;
            p.runtime.damage.clock = || 0;
            p.runtime.attributes.weapon_attack[1].base = 100;
            p.refresh_attributes()?;
            p.install_skills(&pvf, &[[skill as u8, 1], [73, 1]])?;
            p.objects.install_scene(owner, !local, Arc::from([]));
            let mut start = vec![0, 0, skill, prepare, release, motion, 4, rate];
            let mut finish = vec![1];
            if charge > 0 {
                start.extend([1000, 1000, -1, charge]);
                finish.push(charge);
            }
            for arguments in [start, finish] {
                p.receive_state(&StateRequest {
                    state: CharacterState::Casting,
                    arguments,
                    priority: 1,
                    sent: true,
                })?;
            }
            Ok(p)
        };
        let mut caster = cast(true)?;
        let mut remote = cast(false)?;
        let mut packets = vec![];
        caster.objects.publish_creations(1, &mut packets)?;
        let creation = packets.pop().context("missing mage 15h")?;
        if matches!(skill, 16 | 26) {
            let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(&creation.body)?;
            assert!(remote.receive_mage_moving(packet, 1, 0)?);
            if skill == 26 {
                remote.runtime.resources.worn_ids[9] = 33641;
            }
        } else if skill == 27 {
            let warning = StationaryObjectPacket::<129>::decode_body(&creation.body)?;
            assert_eq!(warning.index, 48012);
            assert!(remote.receive_mage_warning(warning, 1, 0)?);
        } else {
            assert!(remote.receive_mage_stationary_body(&creation.body, 1, 0)?);
        }
        let index = match skill {
            16 => 23009,
            18 => 23011,
            26 => 23012,
            27 => 23013,
            31 => 23015,
            57 => 23023,
            58 => 23025,
            _ => unreachable!(),
        };
        // 57 先等地面阶段结束，27 先等 48012 创建 23013，再取火球落到怪物身高范围的帧。
        for t in (10..=3500).step_by(10) {
            for p in [&mut caster, &mut remote] {
                p.update(t, &Default::default(), None)?;
            }
            let mut messages = vec![];
            caster.objects.publish_creations(1, &mut messages)?;
            messages.extend(caster.objects.take_messages());
            caster.objects.publish_removals(&mut messages)?;
            for m in messages {
                match m.opcode {
                    SET_STATE => remote
                        .objects
                        .receive_object_state(&SetStatePacket::decode_body(&m.body)?, t)?,
                    CREATE_PASSIVE_OBJECT if skill == 27 => {
                        let child = WarningChild::decode(&m.body)?;
                        assert!(matches!(&child,WarningChild::Moving(p) if p.index==23013));
                        assert!(remote.receive_source_warning_child(&child, t)?);
                    }
                    DESTROY_OBJECT => remote
                        .objects
                        .receive_destroy(DestroyObjectPacket::decode_body(&m.body)?.0)?,
                    _ => {}
                }
            }
            if remote.objects.instances.iter().any(|o| {
                o.definition.index == index
                    && o.attack_enabled
                    && !o.attack_boxes().is_empty()
                    && (!matches!(skill, 16 | 27) || o.position()[2] <= 65)
            }) {
                break;
            }
        }
        let obj = remote
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == index)
            .with_context(|| format!("missing {index}"))?;
        let attacker = obj.peer_id.context("missing peer identity")?;
        let pos = obj.position();
        let m = &mut host.monsters[0];
        m.position = [pos[0] as f32, pos[1] as f32, 30.];
        let frame = m
            .animation
            .current_frame()
            .context("missing monster motion")?;
        let bounds = intersect_animation_boxes(
            &obj.attack_boxes(),
            pos,
            obj.motion.right,
            &frame.damage_boxes,
            m.position(),
            m.right,
        )
        .with_context(|| format!("missing intersection for {skill}"))?;
        let before = m.hp;
        let target = m.identity();
        let packet = crate::global::network::SendHitObjectPacketWithNoStuck(
            &mut remote,
            attacker,
            target,
            bounds,
        );
        let packet = HitPacket::decode_body(&packet.encode_body())?;
        assert!(!packet.stuck);
        let curse = if skill == 26 {
            let (source, slot) = PassiveObject::void_status(&remote.runtime, MONSTER)?;
            let p = source.packet(target, &slot);
            assert!(
                host.receive_void_status(22, &p, std::iter::once(&mut remote))?
                    .is_none()
            );
            Some(p)
        } else {
            None
        };
        assert!(host.receive_hit(&mut remote, packet.clone())?);
        assert!(!host.receive_hit(&mut remote, packet)?);
        // D48B7C 的表不含 23009 和 23011，普通雪人和夜猫有效命中也不能触发 73。
        assert_eq!(
            host.monsters[0]
                .act_attributes
                .as_ref()
                .is_some_and(|a| !a.elemental_weak.is_empty()),
            !matches!(skill, 16 | 18),
            "73 target mismatch for {skill}"
        );
        if let Some(p) = curse {
            let mut invalid = p.clone();
            invalid.parameters[0] += 1;
            assert!(
                host.receive_void_status(22, &invalid, std::iter::once(&mut remote))?
                    .is_none()
            );
            assert_eq!(
                host.receive_void_status(22, &p, std::iter::once(&mut remote))?,
                Some(true)
            );
            assert!(
                host.receive_void_status(22, &p, std::iter::once(&mut remote))?
                    .is_none()
            );
        }
        let reports = host.monsters[0].take_damage_reports();
        assert_eq!(reports.len(), 1);
        let report = HpDamagePacket::decode_body(&reports[0].message().body)?;
        assert!(report.damage > 0 && report.applied > 0 && host.monsters[0].hp < before);
        assert_eq!(guest.monsters[0].hp, before);
        assert!(!guest.receive_damage(22, report, &room.collision)?);
        assert!(guest.receive_damage(11, report, &room.collision)?);
        assert_eq!(guest.monsters[0].hp, host.monsters[0].hp);
    }
    Ok(())
}
