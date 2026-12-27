//! 暗影斗篷与变异苍蝇拍的真实怪物判交、控制端结算和另一席回放。
use super::*;
use crate::character::{equipment::EquipmentRules, movement::MovementDirection};
use dnf_protocol::peer::{
    CHANGE_SKILL_EFFECT, HIT, HitPacket, SET_STATE, SetStatePacket, SkillEffectPacket,
};

/// 装入实际扫把图层，仅使用房间内的真实受击框触发 13，不以手工回调代替首次抓取。
#[test]
fn witch_broom_room() -> Result<()> {
    let (a, maps) = antberr_archive();
    let rules = EquipmentRules::load(a)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(a)?;
    let gear = rules.collect(
        a,
        &catalog,
        3,
        &[dnf_protocol::player::EquippedItem {
            slot: 9,
            id: 34236,
            durability: 10,
            additional: 0,
            attribute: 0,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        }],
    )?;
    use crate::character::equipment_effects::summon::Summons;
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, SUMMON_MONSTER, SummonActorPacket, SummonCircleData,
    };
    let mut killed = false;
    let mut spawned = false;
    for (id, seed) in [(92, None), (95, None)]
        .into_iter()
        .chain((0..20).map(|n| (95, Some(n))))
    {
        if spawned {
            break;
        }
        let hp = if seed.is_some() { 1 } else { 100000 };
        let mut summons = Summons::default();
        let mut remote = Summons::default();
        let (room, mut host, group) = placement_with_maps(a, maps, 3, 0, 1)?;
        let mut guest = Battle::load(a, maps, &room, false, 0)?;
        host.install_control(11, Some(group), 0);
        guest.install_control(22, Some(group), 0);
        let owner = [0x111, 11];
        let [x, y, _] = host.monsters[0].position();
        let other = actor(a, 22, [x - 150, y, 0])?;
        let mut actors = Vec::new();
        for (b, local) in [(&mut host, true), (&mut guest, false)] {
            let m = &mut b.monsters[0];
            m.set_master(Some(11), 0);
            m.next_think = 10000;
            m.hp = hp;
            m.animation.advance(0)?;
            let mut p = PlayerCharacter::load_job(
                a,
                3,
                [(x - 100) as f32, y as f32, 0.],
                gear.weapon_index()?,
                0,
                60,
                4,
            )?;
            p.runtime.network_identity = Some(owner);
            p.skill_environment.network_identity = Some(owner);
            p.objects
                .install_scene(owner, !local, Arc::from([m.instance_candidate()]));
            p.install_skills(a, &[[id, 1], [85, 1], [91, 1]])?;
            gear.install_attacks(&mut p.runtime.resources);
            gear.install_modifiers(&mut p.skill_environment.modifier);
            gear.install_motion_layers(a, &catalog, &mut p.runtime.resources)?;
            p.runtime.resources.facing = MovementDirection::Right;
            p.update(0, &Default::default(), None)?;
            p.runtime.controlling = local;
            p.runtime.physics.locally_controlled = local;
            p.runtime.damage.clock = || 0;
            if let Some(seed) = seed {
                p.runtime.damage.random.borrow_mut().seed = seed;
            }
            actors.push(p);
        }
        let [p, q] = actors.as_mut_slice() else {
            unreachable!()
        };
        summoner::press(p, id.into())?;
        let mut held = false;
        let mut hits = 0;
        let mut grabs = 0;
        for now in (10..=2200).step_by(10) {
            if now != 10 {
                p.update(now, &Default::default(), Some(&room.collision))?;
            }
            q.update(now, &Default::default(), Some(&room.collision))?;
            let mut out = Vec::new();
            p.apply_notifications(Some(&mut out))?;
            for msg in out.drain(..) {
                match msg.opcode {
                    SET_STATE => {
                        let packet = SetStatePacket::decode_body(&msg.body)?;
                        assert!(q.receive_object(
                            ObjectMessage::State(packet),
                            0,
                            &room.collision,
                            &mut None
                        )?);
                    }
                    CHANGE_SKILL_EFFECT => {
                        let packet = SkillEffectPacket::<4>::decode_body(&msg.body)?;
                        assert!(q.receive_mantle(packet)?);
                        assert!(!q.receive_mantle(packet)?);
                        grabs += 1;
                    }
                    _ => (),
                }
            }
            if seed.is_some() {
                host.deliver_skill_circles(a, p, &mut summons, 0, 0, now, std::iter::empty())?;
                summons.advance(now, &[owner])?;
                remote.advance(now, &[owner])?;
                p.refresh_skill_delivery(&mut summons)?;
                for msg in summons.publish(&mut p.objects, &[owner], now)? {
                    if msg.opcode == CREATE_PASSIVE_OBJECT {
                        let (packet, data) = SummonCircleData::decode(&msg.body)?;
                        assert!(q.receive_skill_circle(a, &mut remote, &packet, data, 0, now)?);
                        assert!(!q.receive_skill_circle(a, &mut remote, &packet, data, 0, now)?);
                    }
                    if msg.opcode == SUMMON_MONSTER {
                        let packet = SummonActorPacket::decode(msg.opcode, &msg.body)?;
                        q.refresh_skill_delivery(&mut remote)?;
                        assert!(remote.receive_creation(a, owner, packet, now)?);
                        assert!(!remote.receive_creation(a, owner, packet, now)?);
                        for (b, ss, actor) in [
                            (&mut host, &mut summons, &mut *p),
                            (&mut guest, &mut remote, &mut *q),
                        ] {
                            b.install_equipment_summons(
                                a,
                                &room.collision,
                                &room,
                                &catalog,
                                &rules,
                                ss,
                                &[],
                                actor,
                                now,
                            )?;
                            let mob = b
                                .monsters
                                .iter()
                                .find(|m| m.identity() == packet.identity)
                                .context("missing transformed monster")?;
                            assert_eq!(mob.info.monster_index, packet.index);
                            assert_eq!(mob.team(), packet.team);
                        }
                        spawned = true;
                        break;
                    }
                }
                if spawned || killed && summons.0.is_empty() && hits > 0 {
                    break;
                }
            }
            p.runtime.attributes.stuck_on_attack = -1000.;
            host.update(p, &room.collision, now, &[&other])?;
            let m = &host.monsters[0];
            held |= m.state == State::Held;
            if seed.is_some() && m.hp <= 0 {
                killed = true;
            }
            host.collect_peer(owner, [0; 2], now, &mut out)?;
            for msg in out.into_iter().filter(|m| m.opcode == HIT) {
                let packet = HitPacket::decode_body(&msg.body)?;
                assert!(
                    guest.receive_hit(q, packet.clone())?,
                    "{id} {now} {packet:?}"
                );
                assert!(!guest.receive_hit(q, packet)?);
                hits += 1;
            }
        }
        assert_eq!(grabs, i32::from(id == 92), "skill {id}: hits={hits}");
        assert_eq!(held, id == 92);
        assert_eq!(hits, if id == 92 { 2 } else { 1 });
        assert!(host.monsters[0].hp < hp);
        assert_eq!(guest.monsters[0].hp, hp);
        assert!(host.monsters[0].held.is_none());
        if seed.is_none() {
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
        }
    }
    assert!(killed && spawned);
    Ok(())
}
