//! 玩家召唤怪物交付后的原槽、本体和控制迁移回放，法阵收发另见 mage_summons。
use super::*;

/// 两端分别从玩家当前 SKL 构造 L4…L20，交付时沿用真实 16h 格式及模板加载。
pub(super) fn install(
    pvf: &Archive,
    room: &Room,
    battle: &mut Battle,
    player: &PlayerCharacter,
    skill: i32,
) -> Result<()> {
    let s = &player.runtime.skills.skills[&skill];
    let mut p = native_summon()?;
    p.source = [0x111, 11];
    p.team = 0;
    p.inherited = 100;
    let row = &mut p.monsters[0];
    row.index = s.static_data(2, None) as u16;
    row.level = s.level_data(0, s.level, None) as u8;
    row.position = [321, 230, 0];
    row.identity = [dnf_protocol::peer::passive_network(0), 25000 + skill as u16];
    row.direction = 1;
    row.action = 0;
    row.factory_argument = 0;
    row.data.clear();
    let params = row.parameters.as_mut().unwrap();
    params.skill_level = s.level as u8;
    params.link = 1;
    params.on_source_lost = 2;
    params.lifetime = s.level_data(3, s.level, None);
    let columns = std::array::from_fn(|i| s.level_data(4 + i as i32, s.level, None));
    assert!(battle.install_summon_batch(
        pvf,
        &room.collision,
        0,
        p.clone(),
        0,
        None,
        Some(columns)
    )?);
    assert!(!battle.install_summon_batch(pvf, &room.collision, 0, p, 0, None, Some(columns))?);
    let m = battle.monsters.last_mut().unwrap();
    m.set_master(Some(11), 0);
    assert_eq!(m.source(), Some([0x111, 11]));
    assert_eq!(m.team(), 0);
    assert_eq!(m.inherited(), Some(100));
    assert!(m.hp > 0);
    assert_eq!(m.data.summon_skill.as_ref().unwrap().columns, columns);
    Ok(())
}

/// 860910、860A0C、82663A 的 15h，错值、重号、重复发射和换控制席都不得重放。
#[test]
fn summoner_monsters_slots_and_native_shots() -> Result<()> {
    let (pvf, room, mut guest, party) = placement_fixture(7106, 0, 60)?;
    guest.install_control(22, Some(party), 0);
    let skills = [21u8, 22, 23, 24, 44, 45, 46, 47, 76, 77, 78, 79, 80, 82];
    let p = super::summoner::actor(&pvf, &skills.map(|i| [i, 1]), true)?;
    for skill in skills {
        install(&pvf, &room, &mut guest, &p, skill.into())
            .with_context(|| format!("SKL {skill}"))?;
        let m = guest.monsters.last().unwrap();
        let timers = m.data.skills.iter().map(|s| s.cooltime).collect::<Vec<_>>();
        match skill {
            44 => assert_eq!(timers, [1500, 2000, 60000, 60000, 60000, 90000, 60000]),
            46 => assert_eq!(timers, [1500, 6000, 7500, 7500, 90000, 90000]),
            47 => assert_eq!(timers, [1200, 10000, 10000, 60000, 60000, 20000]),
            80 => assert_eq!(timers[1..], [1500, 3000, 10000]),
            82 => assert_eq!(timers, [1200, 2400, 4800]),
            _ => assert!(!timers.is_empty()),
        }
    }
    for (id, slot, index, value, right) in [
        (60030, 1, 30566, 281u16, true),
        (60030, 2, 30565, 328, false),
        (60023, 1, 30564, 212, false),
    ] {
        let m = guest
            .monsters
            .iter_mut()
            .find(|m| m.info.monster_index == id)
            .unwrap();
        let i = m.data.attack_slot(slot).unwrap();
        m.right = right;
        m.switch(State::Attack(i), 100)?;
        let [x, y, z] = m.position();
        let throw = &m.data.skills[i].throws[0];
        let [dx, dy, dz] = throw.offset;
        let mut packet = dnf_protocol::peer::PassiveObjectPacket {
            owner: m.identity(),
            secondary: [u16::MAX, 0],
            parameter: 0,
            index,
            identity: [dnf_protocol::peer::passive_network(0), index],
            motion: throw.object.movement(
                [x + if right { dx } else { -dx }, y + dy, z + dz],
                right,
                throw.yaw,
            )?,
            data: (value + 1).to_le_bytes().to_vec(),
        };
        assert!(!guest.receive_native_throw(11, &packet, &room.collision, 101)?);
        packet.data = value.to_le_bytes().to_vec();
        assert!(guest.receive_native_throw(11, &packet, &room.collision, 101)?);
        assert!(!guest.receive_native_throw(11, &packet, &room.collision, 102)?);
        packet.identity[1] += 100;
        assert!(!guest.receive_native_throw(11, &packet, &room.collision, 102)?);
        let m = guest
            .monsters
            .iter_mut()
            .find(|m| m.info.monster_index == id)
            .unwrap();
        assert_eq!(
            m.objects
                .instances
                .last()
                .unwrap()
                .attack
                .as_ref()
                .unwrap()
                .damage,
            f32::from(value)
        );
        m.set_master(Some(22), 103);
        m.set_master(Some(11), 104);
        assert!(!guest.receive_native_throw(11, &packet, &room.collision, 105)?);
    }
    Ok(())
}

/// 7D20C0 的阶段 0 至 4 对齐同一份原 ANI。移交控制不能重复消费唯一追加操作。
#[test]
fn summoner_casillas_move_slash_replay() -> Result<()> {
    let (pvf, room, mut host, party) = placement_fixture(7106, 0, 60)?;
    let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    host.install_control(11, Some(party.clone()), 0);
    guest.install_control(22, Some(party), 0);
    let p = super::summoner::actor(&pvf, &[[82, 1]], false)?;
    let owner = [0x111, 11];
    for battle in [&mut host, &mut guest] {
        install(&pvf, &room, battle, &p, 82)?;
        assert_eq!(battle.casillas_stage(owner), Some((true, -1)));
        assert_eq!(battle.monsters.last().unwrap().state_packet().state, 17);
        assert_eq!(battle.casillas_stage([0x111, 22]), None);
    }
    guest.command_casillas(owner, [0, 421, 230, 1], 0)?;
    assert_eq!(guest.casillas_stage(owner), Some((true, -1)));
    host.command_casillas(owner, [0, 421, 230, 1], 0)?;
    let mut stages = vec![];
    for now in (0..15000).step_by(10) {
        let m = host.monsters.last_mut().unwrap();
        let other = guest.monsters.last_mut().unwrap();
        for a in [&mut *m, &mut *other] {
            a.last = Some(now);
            a.animation.advance(now)?;
            a.advance_slash(now)?;
        }
        m.next_slash(now)?;
        let packet = m.state_packet();
        if packet.state != 18 {
            break;
        }
        let stage = packet.arguments[0];
        if stages.last() != Some(&stage) {
            stages.push(stage);
            assert!(other.receive(&room.collision, ObjectMessage::State(packet.clone()))?);
            assert!(!other.receive(&room.collision, ObjectMessage::State(packet))?);
            if stage == 2 {
                m.set_master(Some(22), now);
                m.set_master(Some(11), now);
            }
        }
        assert_eq!(m.position(), other.position());
    }
    assert_eq!(stages, [0, 1, 2, 3, 4]);
    assert_eq!(host.monsters.last().unwrap().position(), [321, 230, 0]);
    assert_eq!(host.casillas_stage(owner), Some((false, -1)));
    host.command_casillas(owner, [0, 221, 230, 0], 16000)?;
    assert_eq!(host.casillas_stage(owner), Some((false, -1)));
    Ok(())
}

/// 对手只改变相对站位，召唤者不出招。观察实际索敌、原攻击槽、派生和扣血。
#[test]
fn summoner_monsters_natural_damage() -> Result<()> {
    let (pvf, room, _, _) = placement_fixture(7106, 0, 60)?;
    let maps = MapCatalog::load(&pvf)?;
    let mut missed = Vec::new();
    for skill in [21u8, 22, 23, 24, 44, 45, 46, 47, 76, 77, 78, 79, 80, 82] {
        let mut landed = false;
        // 56408 初始待机的复活动作没有受击框。保留贴身开场，若被敌方反击打断，再独立测从远处接近。
        for approach in [0, 500] {
            let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
            b.install_control(11, None, 0);
            let mut p =
                super::summoner::actor(&pvf, &[[skill, if skill == 82 { 1 } else { 10 }]], false)?;
            p.runtime.hit_enabled = false;
            p.runtime.attack_enabled = false;
            p.runtime.damage.clock = || 0;
            p.runtime.damage.random.borrow_mut().seed = 17;
            let enemy = b.monsters[0].identity();
            let initial = b.monsters[0].hp;
            install(&pvf, &room, &mut b, &p, i32::from(skill))?;
            let mut slots = std::collections::BTreeSet::new();
            let mut objects = std::collections::BTreeSet::new();
            let mut selected = false;
            let mut active = false;
            let mut possible_contact = false;
            for now in (0..=15000).step_by(20) {
                let m = &b.monsters[1];
                let [x, y, _] = m.position();
                let step = if now >= approach && now % 6000 < 4000 {
                    50
                } else {
                    180
                };
                let dx = if m.right { step } else { -step };
                b.monsters[0].set_attack_position([x + dx, y, 0]);
                p.runtime.resources.now_ms = now;
                b.update(&mut p, &room.collision, now, &[])
                    .with_context(|| format!("SKL {skill} at {now}"))?;
                b.resolve_zealots(&pvf, &room.collision, &mut p, now)?;
                let damageable = b.monsters[0]
                    .animation
                    .current_frame()
                    .is_some_and(|f| !f.damage_boxes.is_empty());
                let m = &mut b.monsters[1];
                p.particles.advance_monster_particles(
                    &pvf,
                    &mut m.objects,
                    &mut m.object_particles,
                    now,
                )?;
                selected |= m.control.target == Some(crate::action::Key::Monster(enemy));
                if let State::Attack(i) = m.state {
                    slots.insert(m.data.skills[i].index);
                    if m.animation
                        .current_frame()
                        .is_some_and(|f| !f.attack_boxes.is_empty())
                    {
                        active = true;
                        possible_contact |= damageable;
                    }
                }
                objects.extend(m.objects.instances.iter().map(|o| o.definition.index));
                if m.hp == 0
                    || b.monsters[0].hp <= 0
                    || selected
                        && !slots.is_empty()
                        && b.monsters[0].sync.reports.iter().any(|q| q.applied > 0)
                {
                    break;
                }
            }
            let damage = b.monsters[0]
                .take_damage_reports()
                .into_iter()
                .filter(|p| p.target == enemy && p.applied > 0)
                .map(|p| p.applied)
                .sum::<i32>();
            eprintln!(
                "SKL {skill} approach {approach} selected {selected} slots {slots:?} OBJ {objects:?} hp {} / {initial} damage {damage}",
                b.monsters[0].hp
            );
            if selected && !slots.is_empty() && b.monsters[0].hp < initial && damage > 0 {
                landed = true;
                break;
            }
            if approach == 0 {
                assert!(
                    selected && !slots.is_empty() && active && !possible_contact && damage == 0,
                    "SKL {skill} 贴身开场未命中，选敌 {selected} 原槽 {slots:?} 攻击框 {active} 同帧受击框 {possible_contact}"
                );
            }
        }
        if !landed {
            missed.push(skill);
        }
    }
    assert!(missed.is_empty(), "未命中的技能 {missed:?}");
    Ok(())
}

/// 活体自然到期，控制者只发一枚 30567，副本只从原 15h 安装，三秒后销毁。
#[test]
fn summoner_monsters_sword_rain() -> Result<()> {
    use dnf_protocol::peer::StationaryObjectPacket;
    let (pvf, room, mut host, party) = placement_fixture(7106, 0, 60)?;
    let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    host.install_control(11, Some(party.clone()), 0);
    guest.install_control(22, Some(party), 0);
    let mut p = super::summoner::actor(&pvf, &[[82, 1]], false)?;
    let remote = actor(&pvf, 22, [510, 230, 0])?;
    for b in [&mut host, &mut guest] {
        b.monsters.clear();
        install(&pvf, &room, b, &p, 82)?;
        b.monsters[0].switch(State::Waiting, 0)?;
    }
    let time = p.runtime.skills.skills[&82].level_data(3, 1, None);
    let mut seen = 0;
    let mut removed = Vec::new();
    let mut id = None;
    let parent = host.monsters[0].identity();
    for now in (time..=time + 4000).step_by(10) {
        p.runtime.resources.now_ms = now;
        host.update(&mut p, &room.collision, now, &[&remote])?;
        let mut output = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut output)?;
        for msg in output {
            match msg.opcode {
                0x15 => {
                    let packet = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                    assert_eq!(packet.index, 30567);
                    id = Some(packet.identity);
                    assert!(
                        guest.receive_laser(11, &packet, &room.collision, now)?,
                        "{:?} {:?} {:?}",
                        guest.monsters[0].state,
                        guest.monsters[0].position(),
                        packet
                    );
                    assert!(!guest.receive_laser(11, &packet, &room.collision, now)?);
                    seen += 1;
                }
                4 | 5 | 0x0c | 0x17 => {
                    let packet =
                        ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| guest.motion(id))?
                            .context("missing summon packet")?;
                    if msg.opcode == 0x17 {
                        removed.push(packet.identity());
                    }
                    guest.monsters[0].last = Some(now);
                    assert!(
                        guest.receive_object(11, packet, &room.collision)?,
                        "opcode {} at {now}",
                        msg.opcode
                    );
                }
                _ => {}
            }
        }
    }
    assert_eq!(seen, 1);
    assert_eq!(removed, [parent, id.unwrap()]);
    Ok(())
}

/// 上位暗与火的本体回调共用 5% 的一级概率边界。接收端不能抽第二次或改参数。
#[test]
fn summoner_monsters_spirit_explosion_replay() -> Result<()> {
    use dnf_protocol::peer::StationaryObjectPacket;
    let (pvf, room, mut host, party) = placement_fixture(7106, 0, 60)?;
    let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    host.install_control(11, Some(party.clone()), 0);
    guest.install_control(22, Some(party), 0);
    let mut p = super::summoner::actor(&pvf, &[[76, 1], [79, 1]], false)?;
    for (skill, index) in [(76, 44001), (79, 30563)] {
        for b in [&mut host, &mut guest] {
            install(&pvf, &room, b, &p, skill)?;
        }
        for slot in 0..=1 {
            let now = slot as i32 * 1000;
            for (b, controls) in [(&mut host, true), (&mut guest, false)] {
                let m = b.monsters.last_mut().unwrap();
                m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), now)?;
                assert!(m.spirit_contact([1, 1], [351, 230, 0], 61, true, controls, || panic!()));
                assert!(
                    m.spirit_contact([1, 2], [352, 230, 1], 61, false, controls, || {
                        assert!(controls);
                        5
                    })
                );
                assert!(
                    m.spirit_contact([1, 3], [353, 230, 2], 61, false, controls, || {
                        assert!(controls);
                        4
                    })
                );
                assert!(!m.spirit_contact([1, 3], [353, 230, 2], 61, false, controls, || panic!()));
            }
            let m = host.monsters.last_mut().unwrap();
            m.publish_spirit_explosions(&mut p, &mut host.summons, 0, true, now)?;
            assert_eq!(host.summons.contact_creations.len(), 1);
            let mut packet = StationaryObjectPacket::<0>::decode_body(
                &host.summons.contact_creations.pop().unwrap().body,
            )?;
            assert_eq!(
                (packet.index, packet.parameter, packet.position),
                (index, 302, [353, 230, 32])
            );
            packet.position[2] += 1;
            assert!(!guest.receive_laser(11, &packet, &room.collision, now)?);
            packet.position[2] -= 1;
            assert!(guest.receive_laser(11, &packet, &room.collision, now)?);
            packet.identity[1] ^= 0x8000;
            assert!(!guest.receive_laser(11, &packet, &room.collision, now)?);
            let o = guest
                .monsters
                .last()
                .unwrap()
                .objects
                .instances
                .last()
                .unwrap();
            assert_eq!(o.attack.as_ref().unwrap().damage, 302.);
        }
    }
    Ok(())
}

/// 精灵王激光的攻击框来自一个 30555，四种颜色是四个带周期差的独立图形。
#[test]
fn summoner_monsters_king_laser_replay() -> Result<()> {
    use dnf_protocol::peer::StationaryObjectPacket;
    let (pvf, room, _, party) = placement_fixture(7106, 0, 60)?;
    let maps = MapCatalog::load(&pvf)?;
    for (right, swap) in [(false, false), (true, false), (true, true)] {
        let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
        let mut guest = Battle::load(&pvf, &maps, &room, false, 0)?;
        let mut p = super::summoner::actor(&pvf, &[[47, 10]], false)?;
        let remote = actor(&pvf, 22, [510, 230, 0])?;
        for (b, seat) in [(&mut host, 11), (&mut guest, 22)] {
            b.install_control(seat, Some(party.clone()), 0);
            b.monsters.clear();
            install(&pvf, &room, b, &p, 47)?;
            let m = &mut b.monsters[0];
            m.right = right;
            m.switch(State::Attack(m.data.attack_slot(5).unwrap()), 0)?;
            let (charge,offset)=m.attached.iter().find(|(_,offset)|*offset==[30,-85]).context("SpiritKing ETC7")?;
            assert_eq!((*offset,charge.scale),([30,-85],m.motion_scale()));
            assert!(charge.scale>1.);
        }
        let mut seen = 0;
        if swap {
            super::summoner_contract::swap_staff(&pvf, &mut p, &[[47, 10]])?;
            assert_eq!(p.runtime.skills.skills[&47].level, 11);
            guest.monsters[0].refresh_contract_attack(std::iter::once(&p));
        }
        for now in (0..3000).step_by(10) {
            p.runtime.resources.now_ms = now;
            host.update(&mut p, &room.collision, now, &[&remote])?;
            let mut messages = Vec::new();
            host.collect_peer([0x111, 11], [0; 2], now, &mut messages)?;
            for msg in messages.into_iter().filter(|m| m.opcode == 0x15) {
                let mut packet = StationaryObjectPacket::<4>::decode_body(&msg.body)?;
                assert_eq!(
                    (packet.index, packet.parameter, packet.position),
                    (30555, 0, [if right { 421 } else { 221 }, 230, 60])
                );
                let expected = if swap { 190 } else { 180 };
                assert_eq!(f32::from_le_bytes(packet.data), expected as f32);
                packet.data[0] ^= 1;
                assert!(!guest.receive_king_laser(11, &packet, now)?);
                packet.data[0] ^= 1;
                assert!(guest.receive_king_laser(11, &packet, now)?);
                assert!(!guest.receive_king_laser(11, &packet, now)?);
                let world = &mut guest.monsters[0].objects;
                world.advance_on_map(now, [321, 230, 0], true, Some(&room.collision))?;
                assert_eq!(world.instances.len(), 1);
                assert_eq!(
                    world.instances[0].attack.as_ref().unwrap().damage_bonus,
                    expected
                );
                assert_eq!(world.effects.len(), 4);
                assert!(
                    world
                        .effects
                        .iter()
                        .all(|fx| fx.independent && fx.right == right && !fx.attached.is_empty())
                );
                assert_eq!(
                    world
                        .effects
                        .iter()
                        .map(|fx| fx.position)
                        .collect::<std::collections::BTreeSet<_>>()
                        .len(),
                    4
                );
                world.advance_on_map(now + 510, [321, 230, 0], true, Some(&room.collision))?;
                assert!(world.effects.is_empty());
                seen += 1;
            }
        }
        assert_eq!(seen, 1);
    }
    Ok(())
}

/// 83C3C2 退场限一发，状态五限两发。即使母体先 17，仍须核验预警、运动块、落地子体。
#[test]
fn summoner_monsters_luis_meteor_replay() -> Result<()> {
    use dnf_protocol::peer::{StationaryObjectPacket, WarningChild, WarningData};
    let (pvf, room, _, party) = placement_fixture(7106, 0, 60)?;
    let maps = MapCatalog::load(&pvf)?;
    for expire in [true, false] {
        let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
        let mut guest = Battle::load(&pvf, &maps, &room, false, 0)?;
        let mut p = super::summoner::actor(&pvf, &[[46, 10]], false)?;
        let mut remote = actor(&pvf, 22, [460, 230, 0])?;
        remote.runtime.pvp_group = Some(1);
        for (b, seat) in [(&mut host, 11), (&mut guest, 22)] {
            b.install_control(seat, Some(party.clone()), 0);
            b.monsters[0].set_attack_position([220, 230, 0]);
            b.monsters[0].next_attack = i32::MAX;
            install(&pvf, &room, b, &p, 46)?;
        }
        let parent = host.monsters[1].identity();
        let m = &mut host.monsters[1];
        if expire {
            m.exit_summon(0)?
        } else {
            m.hp = 0;
            m.switch(State::Down, 0)?;
        }
        let mut counts = [0; 3];
        for now in (0..4000).step_by(10) {
            p.runtime.resources.now_ms = now;
            host.update(&mut p, &room.collision, now, &[&remote])?;
            let mut msgs = Vec::new();
            host.collect_peer([0x111, 11], [0; 2], now, &mut msgs)?;
            for msg in msgs {
                if msg.opcode == 0x15 {
                    if let Ok(w) = StationaryObjectPacket::<127>::decode_body(&msg.body) {
                        assert_eq!(w.owner, Some(parent));
                        let d = WarningData::header(&w.data)?;
                        assert_eq!(
                            (d.index, d.level, w.parameter, d.speed),
                            (30362, 10, 2, 100)
                        );
                        assert_eq!(
                            d.position,
                            [
                                w.position[0] + if d.direction == 1 { -500 } else { 500 },
                                w.position[1],
                                400
                            ]
                        );
                        assert!(
                            guest.receive_monster_creation(
                                11, parent, w.identity, &msg, now, &p.objects
                            )?,
                            "{now} {:?}",
                            guest.monsters[1].state
                        );
                        assert!(!guest.receive_monster_creation(
                            11, parent, w.identity, &msg, now, &p.objects
                        )?);
                        counts[0] += 1;
                    } else if let Ok(WarningChild::Moving(c)) = WarningChild::decode(&msg.body) {
                        assert_eq!(c.index, 30362);
                        let packet = WarningChild::Moving(c);
                        assert!(guest.receive_monster_warning_child(11, &packet, now)?);
                        assert!(!guest.receive_monster_warning_child(11, &packet, now)?);
                        counts[1] += 1;
                    } else {
                        let packet = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                        assert_eq!(packet.index, 30363);
                        let world = &mut guest.monsters[1].objects;
                        assert_eq!(
                            world.receive_registered_child(&pvf, &packet, now)?,
                            Some(true)
                        );
                        assert_ne!(
                            world.receive_registered_child(&pvf, &packet, now)?,
                            Some(true)
                        );
                        counts[2] += 1;
                    }
                } else if matches!(msg.opcode, 4 | 5 | 0x0c | 0x17)
                    && let Some(q) =
                        ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| guest.motion(id))?
                    && (q.identity() == parent || msg.opcode == 0x17)
                {
                    guest.monsters[1].last = Some(now);
                    assert!(
                        guest.receive_object(11, q, &room.collision)?,
                        "{:?} at {now}",
                        msg.opcode
                    );
                }
            }
        }
        assert_eq!(counts, [if expire { 1 } else { 2 }; 3]);
    }
    Ok(())
}

/// 7F3E8F 将 ETC5 第四帧作为开关，主体达不到此帧号，15h 中保留浮点加成和无符号重置间隔。
#[test]
fn summoner_monsters_king_wave_replay() -> Result<()> {
    king_wave_replay([(false, false), (true, false), (true, true)], 0)
}

/// 首次更新之前连续收 05h 和 15h 使用工厂 S9。换装后区分实际等级变化与静态列的附加修正。
#[test]
fn phase11_king_wave_factory_and_refresh() -> Result<()> {
    king_wave_replay([(true, false), (true, true)], 1)
}

/// 取 30553 写给 15h 的附加区。首四字节是浮点加成，最后两个字节是命中重置间隔。
fn king_wave_data(m: &Monster) -> Vec<u8> {
    let template = m.data.summon_skill.as_ref().unwrap();
    template.shot_data(30553, m.summon.as_ref().unwrap().attack)
}

/// 主端从 ETC5 实际发射，观察端收到状态后不推进场景。修正量是测试注入，不归到 33955。
fn king_wave_replay(cases: impl IntoIterator<Item = (bool, bool)>, correction: i32) -> Result<()> {
    use crate::skill::{SkillDataSource, SkillModification};
    use dnf_protocol::peer::PassiveObjectPacket;
    let (pvf, room, _, party) = placement_fixture(7106, 0, 60)?;
    let maps = MapCatalog::load(&pvf)?;
    for (right, swap) in cases {
        let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
        let mut guest = Battle::load(&pvf, &maps, &room, false, 0)?;
        let mut p = super::summoner::actor(&pvf, &[[47, 10]], false)?;
        let remote = actor(&pvf, 22, [510, 230, 0])?;
        for (b, seat) in [(&mut host, 11), (&mut guest, 22)] {
            b.install_control(seat, Some(party.clone()), 0);
            b.monsters.clear();
            install(&pvf, &room, b, &p, 47)?;
            let m = &mut b.monsters[0];
            m.right = right;
            assert_eq!(m.info.monster_index, 904);
        }
        // docs/pvf-script/evidence/summoner.json 的 skills.47.dungeon.static[9]。
        let original = p.runtime.skills.skills[&47].static_data(9, None);
        assert_eq!(original, 500);
        let king = &mut host.monsters[0];
        king.switch(State::Attack(king.data.attack_slot(1).unwrap()), 0)?;
        let state = ObjectMessage::State(king.state_packet()).message()?;
        let command = SetStatePacket::decode_body(&state.body)?;
        assert!(guest.receive_object(11, ObjectMessage::State(command), &room.collision)?);
        let receiver = &mut guest.monsters[0];
        let clock = receiver.data.skills[receiver.data.attack_slot(1).unwrap()].cooltime;
        let first = king_wave_data(receiver);
        assert_eq!(first[4..], (original as u16).to_le_bytes());
        receiver.refresh_contract_attack(std::iter::once(&remote));
        assert!(receiver.summon.as_ref().unwrap().attack.is_none());
        assert_eq!(king_wave_data(receiver), first);
        let mut count = 0;
        if swap {
            super::summoner_contract::swap_staff(&pvf, &mut p, &[[47, 10]])?;
            assert_eq!(p.runtime.skills.skills[&47].level, 11);
            if correction != 0 {
                let chain = &mut p.skill_environment.modifier;
                chain.slots[9].appendage.push(SkillModification {
                    job: chain.job,
                    skill: 47,
                    source: SkillDataSource::StaticData,
                    index: 9,
                    operation: 0,
                    amount: correction,
                    mode: chain.mode,
                });
            }
            // 召唤人不在场时不能以控制席或同队其他角色重算。首次读取和已有快照分别保留。
            receiver.refresh_contract_attack(std::iter::empty());
            assert_eq!(king_wave_data(receiver), first);
            receiver.refresh_contract_attack([&remote, &p].into_iter());
            let refreshed = king_wave_data(receiver);
            assert_ne!(refreshed[..4], first[..4]);
            assert_eq!(refreshed[4..], ((original + correction) as u16).to_le_bytes());
            receiver.refresh_contract_attack(std::iter::empty());
            receiver.refresh_contract_attack(std::iter::once(&remote));
            assert_eq!(king_wave_data(receiver), refreshed);
            assert_eq!(receiver.data.skills[receiver.data.attack_slot(1).unwrap()].cooltime, clock);
        }
        for now in (0..2300).step_by(10) {
            p.runtime.resources.now_ms = now;
            host.update(&mut p, &room.collision, now, &[&remote])?;
            let mut msgs = Vec::new();
            host.collect_peer([0x111, 11], [0; 2], now, &mut msgs)?;
            for msg in msgs.into_iter().filter(|m| m.opcode == 0x15) {
                let mut packet = PassiveObjectPacket::decode_particle(&msg.body)?;
                assert_eq!(packet.index, 30553);
                assert_eq!(
                    packet.motion.position,
                    [if right { 421 } else { 221 }, 230, 60]
                );
                let skill = &p.runtime.skills.skills[&47];
                assert_eq!(
                    packet.data[..4],
                    ((skill.level_data(10, if swap { 11 } else { 10 }, None) - 100) as f32)
                        .to_le_bytes()
                );
                assert_eq!(
                    packet.data[4..],
                    ((original + if swap { correction } else { 0 }) as u16).to_le_bytes()
                );
                assert_eq!(packet.data, king_wave_data(&guest.monsters[0]));
                if !swap {
                    assert!(guest.monsters[0].summon.as_ref().unwrap().attack.is_none());
                }
                packet.data[4] ^= 1;
                assert!(!guest.receive_native_throw(11, &packet, &room.collision, now)?);
                packet.data[4] ^= 1;
                assert!(guest.receive_native_throw(11, &packet, &room.collision, now)?);
                assert!(!guest.receive_native_throw(11, &packet, &room.collision, now)?);
                count += 1;
            }
        }
        assert_eq!(count, 1);
        if swap && correction != 0 {
            p.skill_environment.modifier.slots[9].appendage.pop();
            let receiver = &mut guest.monsters[0];
            receiver.refresh_contract_attack(std::iter::once(&p));
            let restored = king_wave_data(receiver);
            assert_eq!(restored[4..], first[4..]);
            assert_ne!(restored[..4], first[..4]);
        }
    }
    Ok(())
}

/// 7F3940、7F47DD 和 826D44。精灵先登记，仍须先收精灵王 05，再接收另一只精灵的 22。
#[test]
fn summoner_monsters_king_absorb_replay() -> Result<()> {
    let (pvf, room, mut host, party) = placement_fixture(7106, 0, 60)?;
    let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    let mut p = super::summoner::actor(&pvf, &[[21, 10], [47, 10]], false)?;
    let remote = actor(&pvf, 22, [510, 230, 0])?;
    for (b, seat) in [(&mut host, 11), (&mut guest, 22)] {
        b.install_control(seat, Some(party.clone()), 0);
        b.monsters.clear();
        for skill in [21, 47] {
            install(&pvf, &room, b, &p, skill)?;
            let m = b.monsters.last_mut().unwrap();
            m.switch(State::Waiting, 0)?;
            m.next_attack = i32::MAX;
        }
        b.monsters[0].set_attack_position([261, 310, 0]);
    }
    let king = host.monsters[1].identity();
    let spirit = host.monsters[0].identity();
    let [arm, aura, eat] = [0, 3, 4].map(|slot| host.monsters[1].data.attack_slot(slot).unwrap());
    host.monsters[1].switch(State::Attack(arm), 0)?;
    host.update(&mut p, &room.collision, 0, &[&remote])?;
    assert!(host.monsters[1].equipment_value(0, 1000) > 1000);
    assert_eq!(host.monsters[1].changes.len(), 1);
    host.monsters[1].switch(State::Waiting, 1)?;
    host.monsters[1].hp = host.monsters[1].max_hp() / 10;
    let hp = host.monsters[1].hp;
    host.monsters[0].set_attack_position([261, 312, 0]);
    host.update(&mut p, &room.collision, 1, &[&remote])?;
    assert!(host.monsters[1].king_slot_enabled(4));
    host.monsters[1].switch(State::Attack(eat), 1)?;
    assert_eq!(host.monsters[1].state, State::Attack(aura));
    host.monsters[0].set_attack_position([261, 310, 0]);
    host.monsters[1].switch(State::Waiting, 2)?;
    host.update(&mut p, &room.collision, 2, &[&remote])?;
    host.monsters[1].switch(State::Attack(eat), 2)?;
    assert_eq!(host.monsters[1].state, State::Attack(eat));
    let mut ordered = Vec::new();
    for now in [2, 752, 1002, 1501, 1502] {
        p.runtime.resources.now_ms = now;
        host.update(&mut p, &room.collision, now, &[&remote])?;
        let mut msgs = Vec::new();
        host.collect_peer([0x111, 11], [0; 2], now, &mut msgs)?;
        for msg in msgs.into_iter().filter(|m| matches!(m.opcode, 5 | 0x17)) {
            let Some(q) = ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| guest.motion(id))?
            else {
                continue;
            };
            let id = q.identity();
            if let ObjectMessage::State(ref state) = q {
                if id == spirit && state.state == 22 {
                    assert_eq!(state.arguments, king.map(i32::from));
                    assert!(!guest.receive_object(
                        22,
                        ObjectMessage::State(state.clone()),
                        &room.collision
                    )?);
                }
                if state.state == 22 || state.state == 8 {
                    ordered.push(id);
                }
            }
            for m in &mut guest.monsters {
                m.last = Some(now);
            }
            assert!(
                guest.receive_object(11, q, &room.collision)?,
                "{now}: {id:?}"
            );
            if id == spirit && msg.opcode == 5 {
                let again =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| guest.motion(id))?
                        .unwrap();
                assert!(!guest.receive_object(11, again, &room.collision)?);
            }
        }
        if now == 2 {
            assert_eq!(ordered, [king, spirit]);
            let source=&host.monsters[1];
            let attached=host.monsters[0].attached.iter().find(|(a,_)|a.path==source.data.extra_motion(2).unwrap().body).unwrap();
            assert_eq!(attached.0.scale,source.motion_scale());
            assert_eq!(host.monsters[1].changes.len(), 1);
            assert_eq!(host.monsters[1].equipment_value(0, 1000), 1500);
            assert_eq!(host.monsters[1].sync.delayed.len(), 1);
            for b in [&host, &guest] {
                assert_eq!(b.monsters[0].position()[..2], [251, 230]);
                assert!(b.monsters[0].damage_protected());
                assert_eq!(
                    b.monsters[0].absorption_overlay(),
                    Some((5, [255, 255, 255, 0]))
                );
            }
        }
        if now == 752 {
            assert_eq!(
                host.monsters[0].absorption_overlay(),
                Some((5, [255, 255, 255, 127]))
            );
        }
        if now == 1002 {
            assert!(host.monsters[1].hp > hp);
        }
        assert_eq!(host.monsters[0].acknowledged, now == 1502);
        assert_eq!(guest.monsters[0].acknowledged, now == 1502);
    }
    Ok(())
}

/// 82A4A0 在普通发现和攻击间隔之前独立发动。实装 16h、两个席位、05h 与受体 HP 时钟。
#[test]
fn summoner_naias_recovery() -> Result<()> {
    let (pvf, room, mut battle, party) = placement_fixture(7106, 0, 60)?;
    battle.install_control(11, Some(party.clone()), 0);
    let mut p = super::summoner::actor(&pvf, &[[22, 1]], false)?;
    install(&pvf, &room, &mut battle, &p, 22)?;
    battle.monsters.remove(0);
    let m = &mut battle.monsters[0];
    assert_eq!(m.info.monster_index, 60006);
    m.switch(State::Waiting, 0)?;
    let max = p.runtime.attributes.integer("[hp max]")?;
    let base = max / 2;
    p.runtime.assign_hp(base, true);
    battle.update(&mut p, &room.collision, 0, &[])?;
    assert!(!matches!(battle.monsters[0].state, State::Attack(_)));
    battle.update(&mut p, &room.collision, 20, &[])?;
    let packet = battle.monsters[0].state_packet();
    assert_eq!((packet.state, &packet.arguments), (8, &vec![3]));
    assert!(p.runtime.damage.delayed.is_empty());
    // 05 仅重放治疗动作，不能在另一席重复挂入延时治疗。
    let mut peer = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    peer.install_control(22, Some(party), 0);
    install(&pvf, &room, &mut peer, &p, 22)?;
    peer.monsters.remove(0);
    assert!(peer.monsters[0].receive(&room.collision, ObjectMessage::State(packet))?);
    peer.update(&mut p, &room.collision, 40, &[])?;
    assert!(p.runtime.damage.delayed.is_empty());
    assert!(p.effects.recovery.is_empty());
    battle.update(&mut p, &room.collision, 40, &[])?;
    battle.update(&mut p, &room.collision, 60, &[])?;
    assert_eq!(p.effects.recovery.len(), 1);
    assert_eq!(p.runtime.damage.delayed.len(), 1);
    for now in [40, 540, 1040] {
        p.runtime.resources.now_ms = now;
        p.runtime
            .advance_hit_damage(&mut p.usage.mp, &mut p.skill_environment)?;
    }
    assert_eq!(
        p.runtime.hp.value,
        base + (max as f64 * f64::from(0.02f32)) as i32
    );
    assert!(p.runtime.damage.delayed.is_empty());
    let m = &mut battle.monsters[0];
    m.switch(State::Waiting, 1050)?;
    assert!(!m.request_naias_recovery(60040)?);
    assert!(m.request_naias_recovery(60041)?);
    p.runtime.assign_hp(max - 1, true);
    battle.update(&mut p, &room.collision, 60042, &[])?;
    assert_eq!(p.runtime.damage.delayed.len(), 1);
    assert_eq!(p.runtime.damage.delayed[0].hit_change(61042, true), 1);
    Ok(())
}
