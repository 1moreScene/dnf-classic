//! 玩家青色法阵及投掷人偶的 05、15、16、17 回放，分别使用本席和观察席的场景。
use super::*;
use crate::character::{
    StateRequest, equipment::EquipmentRules, equipment_effects::summon::Summons,
    movement::MovementDirection,
};

/// 保留角色实际 CHR、技能等级及两段施法参数。
fn mage(pvf: &Archive, skill: u8, level: u8, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(pvf, 3, [321., 230., 0.], 4, 0, 60, 0)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.runtime.controlling = !remote;
    p.objects.install_scene([0x111, 11], remote, [].into());
    p.runtime.resources.facing = MovementDirection::Right;
    p.install_skills(pvf, &[[skill, level]])?;
    let (motion, release) = if skill == 25 { (2, 700) } else { (0, 600) };
    for arguments in [
        vec![0, 0, skill.into(), 0, release, motion, 4, 4],
        vec![1, 0],
    ] {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(p)
}

/// 7416FC 读条后只产生阵，6BE180 在触发帧交付一只怪物；同一阵既不能换号重放，也不能提前释放名额。
#[test]
fn mage_summon_hodor_circle_and_lifetime() -> Result<()> {
    let (pvf, room, mut host, party) = placement_fixture(7106, 0, 60)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    host.install_control(11, Some(party), 0);
    let mut actor = mage(&pvf, 25, 10, false)?;
    let mut peer = mage(&pvf, 25, 10, true)?;
    let mut summons = Summons::default();
    let mut remote = Summons::default();
    actor.create_skill_circle(&pvf, &mut summons, 0, 0, 0)?;
    assert_eq!(summons.0.len(), 1);
    let owner = [0x111, 11];
    host.refresh_summon_counts(&mut actor, &summons);
    assert_eq!(actor.skill_environment.summon_counts[&900], 1);
    // 7350B0 仍在阵阶段时也占本人名额，不能误拦另一名法师，而且拒绝时不扣蓝。
    for (uid, allowed) in [(11, false), (22, true)] {
        let mut probe = PlayerCharacter::load_job(&pvf, 3, [321., 230., 0.], 4, 0, 60, 0)?;
        probe.runtime.network_identity = Some([0x111, uid]);
        probe.skill_environment.network_identity = probe.runtime.network_identity;
        probe.install_skills(&pvf, &[[25, 1]])?;
        host.refresh_summon_counts(&mut probe, &summons);
        let entries = &mut probe.runtime.skill_input.entries;
        let slot = entries
            .iter()
            .position(|v| *v == Some(25))
            .context("missing 25 shortcut")?;
        entries.swap(0, slot);
        let mp = probe.usage.mp.value;
        let mut devices = crate::input::BindingInputContext::default();
        devices
            .primary
            .set_key(probe.skill_environment.bindings.shortcuts[0], true);
        let held = probe
            .skill_environment
            .bindings
            .sample(&mut devices, &mut probe.runtime, true);
        probe.update(10, &held, None)?;
        assert_eq!(probe.runtime.pending_request().is_some(), allowed);
        if !allowed {
            assert_eq!(probe.usage.mp.value, mp);
        }
    }
    let start = summons.publish(&mut actor.objects, &[owner], 0)?;
    assert_eq!(start.len(), 1);
    let (p, data) = SummonCircleData::decode(&start[0].body)?;
    assert_eq!(
        (
            data.index,
            data.level,
            data.options.flags,
            data.options.duration
        ),
        (900, 23, [1, 2, 10], 200000)
    );
    assert_eq!(p.position, [421, 230, 0]);
    let mut invalid = data;
    invalid.options.flags[2] = 11;
    assert!(!peer.receive_skill_circle(&pvf, &mut remote, &p, invalid, 0, 0)?);
    assert!(peer.receive_skill_circle(&pvf, &mut remote, &p, data, 0, 0)?);
    assert!(!peer.receive_skill_circle(&pvf, &mut remote, &p, data, 0, 0)?);
    for source in [&mut actor, &mut peer] {
        source
            .runtime
            .attributes
            .set_base("[physical attack]", 123)?;
        source
            .runtime
            .attributes
            .set_base("[magical attack]", 321)?;
    }
    let mut packets = vec![];
    for now in (1..2000).step_by(17) {
        summons.advance(now, &[owner])?;
        actor.refresh_skill_delivery(&mut summons)?;
        for msg in summons.publish(&mut actor.objects, &[owner], now)? {
            packets.push(msg.opcode);
            if msg.opcode == SUMMON_MONSTER {
                let q = SummonActorPacket::decode(msg.opcode, &msg.body)?;
                assert_ne!(q.identity, p.identity);
                assert_eq!(q.stat, 321);
                peer.refresh_skill_delivery(&mut remote)?;
                assert!(remote.receive_creation(&pvf, owner, q, now)?);
                assert!(!remote.receive_creation(&pvf, owner, q, now)?);
                host.install_equipment_summons(
                    &pvf,
                    &room.collision,
                    &room,
                    &catalog,
                    &rules,
                    &mut summons,
                    &[],
                    &mut actor,
                    now,
                )?;
            }
        }
    }
    assert_eq!(packets, [SUMMON_MONSTER, DESTROY_OBJECT]);
    assert!(summons.0[0].circle.is_empty());
    assert!(remote.remove_circle(owner, p.identity));
    assert!(remote.0[0].circle.is_empty());
    host.refresh_summon_counts(&mut actor, &summons);
    assert_eq!(actor.skill_environment.summon_counts[&900], 1);
    let m = host
        .monsters
        .iter_mut()
        .find(|m| m.info.monster_index == 900)
        .context("missing Hodor")?;
    assert_eq!(m.source(), Some(owner));
    assert_eq!(m.inherited(), Some(321));
    assert_eq!(
        m.data.skills.iter().map(|s| s.cooltime).collect::<Vec<_>>(),
        [1145, 38158, 1526, 1526, 7632, 7632, 20526]
    );
    assert_eq!(
        m.data.skills[2].attack.as_ref().unwrap().active_status[0].level,
        23
    );
    assert_eq!(
        m.data.skills[4]
            .throws
            .iter()
            .map(|t| t.after_frame + 1)
            .collect::<Vec<_>>(),
        [2, 6, 10]
    );
    assert_eq!(m.data.skills[5].throws.len(), 5);
    let bomb = &m.data.skills[6].throws[0].object;
    for (distance, speed, lift) in [(200, 150, 200), (201, 150, 400), (500, 180, 400)] {
        let (shot, yaw) = bomb.aimed_polar(0, distance)?;
        let motion = shot.movement([421, 230, 60], true, yaw)?;
        assert_eq!(motion.first[0], [speed; 2]);
        assert_eq!(motion.first[2], [lift, 200]);
    }
    let born = m.summon.as_ref().unwrap().born;
    let id = m.identity();
    let hp = m.hp;
    m.set_master(Some(11), 2000);
    m.switch(State::Attack(6), 2000)?;
    assert!(m.attached.iter().any(|(layer, _)| layer.layer == 100));
    let mut next = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 3000)?;
    next.enter_from(&host, 3000);
    let gate = crate::dungeon::PathGate {
        direction: crate::dungeon::Direction::Left,
        position: [321, 230],
        object: 0,
        destination: None,
    };
    next.transfer_apcs(&mut host, &mut summons, &room, &gate, &[owner], 3000)?;
    assert!(!host.has_object(id));
    assert_eq!(summons.0.len(), 1);
    assert!(
        summons
            .publish(&mut actor.objects, &[owner], 3000)?
            .is_empty()
    );
    let m = next
        .monsters
        .iter_mut()
        .find(|m| m.identity() == id)
        .context("lost linked summon")?;
    assert_eq!((m.hp, m.master(), m.source()), (hp, Some(11), Some(owner)));
    assert!(m.objects.instances.is_empty() && m.attached.is_empty());
    m.check_lifetime(born + 199999)?;
    assert!(m.hp > 0);
    m.check_lifetime(born + 200000)?;
    assert_eq!(m.state_packet().state, 13);
    next.refresh_summon_counts(&mut actor, &summons);
    assert!(!actor.skill_environment.summon_counts.contains_key(&900));
    Ok(())
}

/// 角色本体的 23017 落地必须实际推进到 60010，观察席不能凭第二个 UID 复制召唤。
#[test]
fn mage_summon_doll_player_peer() -> Result<()> {
    let (pvf, room, mut host, party) = placement_fixture(7106, 0, 60)?;
    let mut replica = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    host.install_control(11, Some(party), 0);
    replica.install_control(22, Some(party), 0);
    let mut actor = mage(&pvf, 43, 1, false)?;
    let mut peer = mage(&pvf, 43, 1, true)?;
    host.install_native_targets(&mut actor, &[])?;
    replica.install_native_targets(&mut peer, &[])?;
    let mut output = vec![];
    actor.objects.publish_creations(0, &mut output)?;
    let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&output[0].body)?;
    assert_eq!(p.index, 23017);
    assert!(peer.receive_mage_moving(p, 0, 0)?);
    output.clear();
    for now in (1..2000).step_by(10) {
        actor.update(now, &Default::default(), Some(&room.collision))?;
        host.deliver_player_dolls(&pvf, &room.collision, &mut actor, now, &mut output)?;
        output.extend(actor.objects.take_messages());
        actor.objects.publish_removals(&mut output)?;
        if output.iter().any(|m| m.opcode == SUMMON_MONSTER) {
            break;
        }
    }
    assert_eq!(
        output
            .iter()
            .map(|m| m.opcode)
            .filter(|v| matches!(*v, SUMMON_MONSTER | DESTROY_OBJECT))
            .collect::<Vec<_>>(),
        [SUMMON_MONSTER, DESTROY_OBJECT]
    );
    let msg = output
        .iter()
        .find(|m| m.opcode == SUMMON_MONSTER)
        .context("missing doll")?;
    let mut packet = SummonPacket::decode_body(&msg.body)?;
    assert_eq!(packet.inherited, 0);
    assert_eq!(packet.source, [0x111, 11]);
    assert!(replica.receive_summon(&pvf, &room.collision, &peer, packet.clone(), 1000)?);
    packet.monsters[0].identity[1] ^= 1;
    assert!(!replica.receive_summon(&pvf, &room.collision, &peer, packet, 1000)?);
    for battle in [&mut host, &mut replica] {
        let m = battle
            .monsters
            .iter_mut()
            .find(|m| m.info.monster_index == 60010)
            .context("missing 60010")?;
        assert_eq!(m.doll_parameters(), Some([10000, 200, 384]));
        m.advance_doll(true, true, m.created + 10000)?;
        assert_eq!(m.hp, 0);
    }
    assert!(actor.objects.take_doll_summons().is_empty());
    Ok(())
}

/// 从五种原 EQU 依次换入真实武器，原阵参数不动，16h 的继承值在第九帧重取。
#[test]
fn mage_summon_weapon_tables() -> Result<()> {
    use dnf_protocol::player::EquippedItem;
    let (pvf, _, _, _) = placement_fixture(7106, 0, 60)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let (_, chr) = dnf_pvf::character::Document::for_job(&pvf, 3)?;
    let default = rules.collect(&pvf, &catalog, 3, &[])?;
    for kind in 0..5 {
        let id = catalog
            .0
            .iter()
            .find_map(|(&id, e)| {
                (e.slot == 9
                    && e.allows_job(3)
                    && !e.usable(0)
                    && e.parameters.as_ref().and_then(|p| p.sub_type) == Some(kind))
                .then_some(id)
            })
            .context("missing mage weapon")?;
        let bonus = rules.collect(
            &pvf,
            &catalog,
            3,
            &[EquippedItem {
                slot: 9,
                id,
                additional: 0,
                attribute: 0,
                durability: 1,
                look: default.weapon_id,
                enchant: 0,
                enhance_type: 0,
                enhance_value: 0,
                avatar_sockets: vec![],
            }],
        )?;
        let mut source = mage(&pvf, 25, 10, false)?;
        let mut summons = Summons::default();
        let owner = [0x111, 11];
        source.create_skill_circle(&pvf, &mut summons, 0, 0, 0)?;
        summons.publish(&mut source.objects, &[owner], 0)?;
        source.change_weapon(&pvf, &chr, bonus.weapon_index()?)?;
        source.install_skills(&pvf, &[[25, 10], [43, 1]])?;
        for (id, cost) in [(25, 120), (43, 40)] {
            let skill = &source.runtime.skills.skills[&id];
            let mut owner = source.skill_environment.owner();
            assert_eq!(skill.mp_cost(1, Some(&mut owner))?, cost);
            assert_eq!(skill.cool_time(1, Some(&mut owner))?, 20000);
        }
        bonus.apply(&mut source.runtime.attributes)?;
        bonus.install_modifiers(&mut source.skill_environment.modifier);
        let stats = source.runtime.attributes.primary_stats()?;
        assert_eq!(source.getWeaponSubType(), kind);
        summons.advance(2000, &[owner])?;
        source.refresh_skill_delivery(&mut summons)?;
        let packets = summons.publish(&mut source.objects, &[owner], 2000)?;
        let msg = packets
            .iter()
            .find(|msg| msg.opcode == SUMMON_MONSTER)
            .context("missing delivery")?;
        let q = SummonActorPacket::decode(msg.opcode, &msg.body)?;
        assert_eq!(q.stat, stats[0].max(stats[1]) as i16);
        assert_eq!(q.options.flags, [1, 2, 10]);
    }
    Ok(())
}
