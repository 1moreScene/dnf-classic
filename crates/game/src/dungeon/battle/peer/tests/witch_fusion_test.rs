//! 从原角色状态依次检查 15h 工厂、16h 怪物、MON 的 15h 爆炸和移动冰块。
use super::*;
use crate::{character::StateRequest, jobs::mage::MageState};
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket, StationaryObjectPacket};

/// 装入相同的技能与角色身份，控制席独立产生装置和随机数。
fn witch(pvf: &Archive, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(pvf, 3, [400., 230., 0.], 4, 0, 60, 4)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.skill_environment.network_identity = p.runtime.network_identity;
    p.runtime.controlling = !remote;
    p.objects.install_scene([0x111, 11], remote, [].into());
    p.install_skills(pvf, &[[109, 1]])?;
    p.receive_state(&StateRequest {
        state: CharacterState::for_job(MageState::FusionCraft),
        arguments: vec![0],
        sent: true,
        priority: 1,
    })?;
    Ok(p)
}

/// 693890 只从控制席发送新名单，5D77B7 则由受体一侧发起。移出半径后按既有周期继续命中。
#[test]
fn witch_fluore_rasa_peer() -> Result<()> {
    let (a, room, mut host, party) = map_fixture(3, 60)?;
    let mut guest = Battle::load(&a, &MapCatalog::load(&a)?, &room, false, 0)?;
    host.install_control(11, Some(party), 0);
    guest.install_control(22, Some(party), 0);
    let mut p = witch(&a, false)?;
    let mut q = witch(&a, true)?;
    let target = host.monsters[0].identity();
    for b in [&mut host, &mut guest] {
        b.monsters.truncate(1);
        let m = &mut b.monsters[0];
        m.set_master(Some(22), 0);
        m.position = [510., 230., 0.];
        m.next_think = i32::MAX;
        m.animation.advance(0)?;
        m.hp = 100000;
    }
    let mut bound = None;
    let mut contacts = vec![];
    let mut circle = None;
    for now in (10..=10000).step_by(10) {
        host.install_native_targets(&mut p, &[])?;
        guest.install_native_targets(&mut q, &[])?;
        for x in [&mut p, &mut q] {
            x.update(now, &Default::default(), Some(&room.collision))?;
            x.runtime.attributes.stuck_on_attack = -1000.;
        }
        if let Some(req) = p.runtime.pending_request().cloned() {
            q.receive_state(&req)?;
        }
        let effects = p.take_device_effects();
        p.apply_local_notifications()?;
        let mut out = vec![];
        p.objects.publish_creations(0, &mut out)?;
        for msg in out {
            if let Ok(frost) = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body) {
                assert!(q.receive_mage_moving(frost, 0, now)?);
            } else {
                assert!(q.receive_mage_stationary_body(&msg.body, 0, now)?);
            }
        }
        for msg in effects {
            let change = dnf_protocol::peer::SkillTargetPacket::decode_body(&msg.body)?;
            assert_eq!(msg.body.len(), 15);
            assert_eq!(change.targets, [target]);
            assert!(bound.replace(now).is_none());
            circle = Some(change.identity);
            assert!(q.receive_device_effect(&msg.body)?);
            assert!(!q.receive_device_effect(&msg.body)?);
            assert!(q.take_device_effects().is_empty());
        }
        host.resolve_controlled_areas(&mut p, now, true)?;
        assert!(host.hits.is_empty());
        guest.resolve_controlled_areas(&mut q, now, true)?;
        guest.resolve_controlled_areas(&mut q, now, true)?;
        if let Some(hit) = guest.hits.pop() {
            assert!(guest.hits.is_empty());
            assert_eq!(Some(hit.attacker), circle);
            assert_eq!(hit.target, target);
            assert!(!hit.stuck);
            contacts.push(now - bound.unwrap());
            let object = p
                .objects
                .instances
                .iter()
                .find(|o| o.fluore_circle())
                .unwrap();
            let expected = if contacts.len() == 1 {
                100.
            } else {
                object.attack.as_ref().unwrap().active_status[0].probability
            };
            assert_eq!(
                object.shock_attack(target).unwrap().active_status[0].probability,
                expected
            );
            assert!(!host.receive_area_hit(33, &mut p, &hit)?);
            assert!(!host.receive_hit(&mut p, hit.clone())?);
            assert!(host.receive_area_hit(22, &mut p, &hit)?);
            assert!(!host.receive_area_hit(22, &mut p, &hit)?);
            assert!(guest.monsters[0].hp < 100000);
            let reports = guest.monsters[0].take_damage_reports();
            assert_eq!(reports.len(), 1);
            for b in [&mut host, &mut guest] {
                b.monsters[0].position = [970., 230., 0.];
            }
            if contacts.len() == 3 {
                break;
            }
        }
    }
    assert_eq!(contacts, [70, 570, 1070], "首次绑定 {bound:?}");
    Ok(())
}

/// 传递实际生成的通知，乱改冰块附加区、运动块或南瓜怪物等级时不占用合法网络号。
#[test]
fn witch_fusion_peer() -> Result<()> {
    let (a, room, mut host, party) = placement_fixture(7106, 0, 60)?;
    let mut guest = Battle::load(&a, &MapCatalog::load(&a)?, &room, false, 0)?;
    host.install_control(11, Some(party), 0);
    guest.install_control(22, Some(party), 0);
    let mut p = witch(&a, false)?;
    let mut q = witch(&a, true)?;
    host.install_native_targets(&mut p, &[])?;
    guest.install_native_targets(&mut q, &[])?;
    let mut runner = None;
    let mut frost = false;
    let mut rates = std::collections::BTreeSet::new();
    for now in (10..=12000).step_by(20) {
        p.update(now, &Default::default(), Some(&room.collision))?;
        q.update(now, &Default::default(), Some(&room.collision))?;
        if let Some(req) = p.runtime.pending_request().cloned() {
            q.receive_state(&req)?;
        }
        p.apply_local_notifications()?;
        let mut out = vec![];
        p.objects.publish_creations(0, &mut out)?;
        for msg in out {
            if let Ok(packet) = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)
            {
                assert_eq!(packet.index, 23066);
                let mut bad = packet.clone();
                bad.data[0] = 3;
                assert!(!q.receive_mage_moving(bad, 0, now)?);
                let mut bad = packet.clone();
                bad.motion.gravity += 1;
                assert!(!q.receive_mage_moving(bad, 0, now)?);
                assert!(q.receive_mage_moving(packet.clone(), 0, now)?);
                assert!(!q.receive_mage_moving(packet, 0, now)?);
                frost = true;
            } else {
                assert!(q.receive_mage_stationary_body(&msg.body, 0, now)?);
            }
        }
        host.resolve_lantern_runners(&a, &room.collision, &mut p, now)?;
        let mut messages = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut messages)?;
        messages.extend(p.objects.take_messages());
        for msg in messages {
            if msg.opcode == dnf_protocol::peer::CHANGE_SKILL_EFFECT {
                let rate = dnf_protocol::peer::SkillEffectPacket::<1>::decode_body(&msg.body)?;
                let source = q
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.network_identity() == Some(rate.identity))
                    .unwrap();
                let index = source.definition.index;
                assert!(matches!(index, 23063) && runner.is_some() || index == 23065 && frost);
                rates.insert(index);
                assert!(q.receive_device_effect(&msg.body)?);
                continue;
            }
            if msg.opcode != SUMMON_MONSTER {
                continue;
            }
            let packet = SummonPacket::decode_body(&msg.body)?;
            assert_eq!(packet.source, [0x111, 11]);
            let mon = &packet.monsters[0];
            assert_eq!((mon.index, mon.level), (60042, 51));
            runner = Some((mon.identity, now));
            let mut bad = packet.clone();
            bad.monsters[0].level += 1;
            assert!(!guest.receive_summon(&a, &room.collision, &q, bad, now)?);
            assert!(guest.receive_summon(&a, &room.collision, &q, packet.clone(), now)?);
            assert!(!guest.receive_summon(&a, &room.collision, &q, packet, now)?);
        }
        if runner.is_some() && frost {
            break;
        }
    }
    assert!(frost);
    assert_eq!(rates, std::collections::BTreeSet::from([23063, 23065]));
    let (id, created) = runner.context("missing 60042")?;
    for b in [&mut host, &mut guest] {
        let m = b.monsters.iter_mut().find(|m| m.identity() == id).unwrap();
        assert_eq!(m.source(), Some([0x111, 11]));
        m.set_master(Some(11), created);
    }
    let other = actor(&a, 22, [700, 230, 0])?;
    let now = created + 3000;
    p.runtime.resources.now_ms = now;
    host.update(&mut p, &room.collision, now, &[&other])?;
    let mut msgs = vec![];
    host.collect_peer([0x111, 11], [0; 2], now, &mut msgs)?;
    let packets: Vec<_> = msgs
        .iter()
        .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .filter_map(|m| StationaryObjectPacket::<2>::decode_body(&m.body).ok())
        .filter(|o| o.index == 23064 && o.owner == Some(id))
        .collect();
    assert_eq!(packets.len(), 1);
    let obj = &packets[0];
    assert_eq!(obj.data, 200u16.to_le_bytes());
    let mut bad = obj.clone();
    bad.data[0] ^= 1;
    assert!(!guest.receive_lantern_explosion(11, &bad, &mut q.particles, now)?);
    assert!(guest.receive_lantern_explosion(11, obj, &mut q.particles, now)?);
    assert!(!guest.receive_lantern_explosion(11, obj, &mut q.particles, now)?);
    Ok(())
}

/// 688CA0 的角色受体与施术者分属两席。决斗规则下核对 13、浮空请求、身体及落地的两次 15。
#[test]
fn witch_gravity_duel() -> Result<()> {
    use crate::combat::character_hit::{HitCharacter, receive_attack_hit};
    let (a, room, mut host, party) = placement_fixture(7106, 0, 60)?;
    let mut guest = Battle::load(&a, &MapCatalog::load(&a)?, &room, false, 0)?;
    host.install_control(11, Some(party), 0);
    guest.install_control(22, Some(party), 0);
    let table = std::sync::Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    let caster = |local: bool| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(&a, 3, [400., 230., 0.], 4, 0, 60, 4)?;
        p.install_skills(&a, &[[103, 1]])?;
        p.install_pvp_skills(&a, &table, &[])?;
        // 与正式入场相同，技能换算后还要重新安装决斗场基础属性。
        p.recalculate_attributes(&a, 60, 4)?;
        p.runtime.pvp_group = Some(1);
        p.runtime.regeneration_scene.pvp_elapsed_ms = Some(0);
        p.runtime.network_identity = Some([0x111, 11]);
        p.skill_environment.network_identity = p.runtime.network_identity;
        p.objects.install_scene([0x111, 11], !local, [].into());
        p.runtime.damage.clock = || 0;
        p.revive(1)?;
        p.runtime.controlling = local;
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(MageState::AntiGravityStarter),
            arguments: vec![0, 2],
            priority: 1,
            sent: true,
        })?;
        Ok(p)
    };
    let mut p = caster(true)?;
    let mut q = caster(false)?;
    let id = [0x111, 22];
    let mut t = PlayerCharacter::load_job(&a, 0, [470., 230., 0.], 0, 0, 60, 0)?;
    t.runtime.network_identity = Some(id);
    t.skill_environment.network_identity = Some(id);
    t.objects.install_scene(id, false, [].into());
    t.install_pvp_skills(&a, &table, &[])?;
    t.recalculate_attributes(&a, 60, 0)?;
    t.runtime.pvp_group = Some(2);
    t.runtime.regeneration_scene.pvp_elapsed_ms = Some(0);
    t.revive(1)?;
    t.runtime.resources.motions.advance(0)?;
    for now in (10..6000).step_by(20) {
        for mage in [&mut p, &mut q] {
            mage.update(now, &Default::default(), None)?;
        }
        if let Some(mut req) = p.runtime.pending_request().cloned() {
            req.sent = true;
            q.receive_state(&req)?;
        }
        p.apply_local_notifications()?;
        let mut out = vec![];
        p.objects.publish_creations(0, &mut out)?;
        for msg in out {
            assert!(q.receive_mage_stationary_body(&msg.body, 0, now)?);
        }
        let Some(source) = p
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 23047 && o.attack_enabled)
        else {
            continue;
        };
        let contact = source
            .shock_contact(id, t.runtime.position(), t.runtime.height)
            .context("missing 23047 contact")?;
        let identity = source.local_identity();
        let hit =
            crate::global::network::SendHitObjectPacketWithNoStuck(&mut p, identity, id, contact);
        let lift = p
            .skill_source()
            .gravity_launch(t.runtime.resources.attributes.weight)?;
        t.runtime.resources.now_ms = now;
        for mage in [&mut p, &mut q] {
            let i = mage
                .objects
                .instances
                .iter()
                .position(|o| o.local_identity() == identity)
                .unwrap();
            let mut source = mage.objects.instances.remove(i);
            t.runtime.controlling = !mage.runtime.controlling;
            let result = receive_attack_hit(&hit, mage, &mut t, &host.rules, Some(&mut source))?;
            assert!(result.received);
            mage.objects.instances.insert(i, source);
            if !t.runtime.controlling {
                assert!(t.runtime.pending_request().is_none());
            }
        }
        assert!(
            !t.runtime.hp.dead,
            "攻击后 HP {} 最大 {}",
            t.runtime.hp.value,
            t.runtime.attributes.integer("[hp max]")?
        );
        let req = t
            .runtime
            .pending_request()
            .context("missing gravity reaction")?;
        assert_eq!((req.state, req.priority), (CharacterState::Damage, 3));
        assert_eq!(req.arguments, [4, 0, 0, 0, lift]);
        t.apply_local_notifications()?;
        let mut seen = vec![];
        let mut airborne = false;
        let mut landed = false;
        for elapsed in (0..4000).step_by(20) {
            let ms = now + elapsed;
            t.update(ms, &Default::default(), None)?;
            t.apply_local_notifications()?;
            host.sync_gravity_hits(&mut p, &[&t], ms)?;
            guest.sync_gravity_hits(&mut q, &[&t], ms)?;
            let height = t.runtime.position()[2];
            landed |= airborne && height == 0;
            airborne |= height > 0;
            let mut out = vec![];
            p.objects.publish_creations(0, &mut out)?;
            for msg in out {
                let (packet, _) = StationaryObjectPacket::<0>::decode_stationary_data(&msg.body)?;
                assert_eq!(packet.index, 23048);
                assert!(!guest.receive_gravity_hit(&mut q, 0, &msg.body, ms)?);
                assert!(guest.receive_gravity_targets(&mut q, &[&t], 0, &msg.body, ms)?);
                assert!(!guest.receive_gravity_targets(&mut q, &[&t], 0, &msg.body, ms)?);
                seen.push(packet.index);
            }
            let mut out = vec![];
            q.publish_gravity_landings(&mut t.objects, 1, &mut out)?;
            for msg in out {
                let (packet, _) = StationaryObjectPacket::<0>::decode_stationary_data(&msg.body)?;
                assert_eq!(packet.index, 23049);
                assert!(landed);
                assert_eq!(packet.position[2], 0);
                assert_eq!(packet.owner, p.runtime.network_identity);
                assert!(!host.receive_gravity_targets(&mut p, &[&t], 0, &msg.body, ms)?);
                assert!(host.receive_gravity_targets(&mut p, &[&t], 1, &msg.body, ms)?);
                assert!(!host.receive_gravity_targets(&mut p, &[&t], 1, &msg.body, ms)?);
                seen.push(packet.index);
            }
            if landed {
                // 4CC862 贴地后还会按最大高度的五分之一弹起，A8 此时已经注销。
                assert!(
                    p.objects
                        .instances
                        .iter()
                        .any(|o| o.definition.index == 23048 && o.dead)
                );
            } else if height > 0 {
                for mage in [&p, &q] {
                    let body = mage
                        .objects
                        .instances
                        .iter()
                        .find(|o| o.definition.index == 23048)
                        .unwrap();
                    assert_eq!(
                        body.position(),
                        t.runtime.position(),
                        "时间 {ms} 控制席 {} 死亡 {}",
                        mage.runtime.controlling,
                        body.dead
                    );
                    assert!(body.excludes_target(id));
                }
            }
        }
        assert!(airborne && landed);
        assert_eq!(seen, [23048, 23049]);
        return Ok(());
    }
    anyhow::bail!("missing anti gravity")
}
