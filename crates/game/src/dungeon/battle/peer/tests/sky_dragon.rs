//! 龙人之塔原房间回归。
use super::*;

/// 对应 8170C0 和 817170 的原指令序列。连续接触、延迟检查和换招各自保留实例基准。
#[test]
fn sky_dragon_palace_statue_repeat() -> Result<()> {
    let (_, _, mut b, _) = placement_fixture(2412, 0, 28)?;
    let m = &mut b.monsters[0];
    assert_eq!(m.info.monster_index, 80);
    m.wake = None;
    m.probe_attack(0, 0)?;
    for (now, contact, due) in [
        (100, false, false),
        (290, true, false),
        (400, true, false),
        (1099, false, false),
        (1100, false, true),
        (2350, false, true),
        (2350, false, false),
        (4000, false, false),
        (4001, false, true),
    ] {
        match now {
            4000 => m.switch(State::Waiting, now)?,
            4001 => m.probe_attack(0, now)?,
            _ => {}
        }
        m.consumed = true;
        m.champion_contacts.insert([0x111, 11]);
        m.advance_statue_repeat(now);
        assert_eq!(!m.consumed, due, "{now}");
        assert_eq!(m.champion_contacts.is_empty(), due);
        if contact {
            m.statue_contact();
        }
    }
    Ok(())
}

/// 500D20 首次分派只初始化模式。已有目标的翼龙和龙人在下一次 +60C 分流。
#[test]
fn sky_dragon_palace_initial_mode() -> Result<()> {
    for (map, row, level, first, second) in [
        (1601, 0, 21, 13, 17),
        (1601, 3, 21, 13, 17),
        (1601, 4, 21, 13, 4),
        (1601, 7, 21, 13, 4),
        (1601, 15, 21, 15, 4),
        (2409, 2, 28, 13, 4),
    ] {
        let (_, _, mut b, _) = placement_fixture(map, row, level)?;
        let m = &mut b.monsters[0];
        if m.info.monster_index == 71 {
            m.info.monster_type = 3;
        }
        m.native_ai_mode.mode = 0;
        m.native_ai_mode.pattern = 0;
        m.dragon_mode(true, 334, || unreachable!())?;
        assert_eq!(m.native_ai_mode.mode, first, "{map}/{row}");
        m.dragon_mode(true, 668, || unreachable!())?;
        assert_eq!(m.native_ai_mode.mode, second, "{map}/{row}");
    }
    Ok(())
}

/// 休斯的原槽一经攻击者回调先写剩余 HP，再由受体处理 ATK。STUCK 不触发额外请求。
#[test]
fn sky_dragon_palace_heart() -> Result<()> {
    let (pvf, _, mut b, _) = placement_fixture(2409, 2, 28)?;
    let m = &mut b.monsters[0];
    let [x, y, _] = m.position();
    m.probe_attack(1, 0)?;
    let data = m.data.clone();
    let attack = data.skills[1].attack.as_ref().unwrap();
    let bounds = CollisionBox::from_bounds([x + 10, y - 4, 35, 20, 12, 19]);
    for (hp, stuck, control) in [
        (101, false, true),
        (101, true, true),
        (101, false, false),
        (2, false, true),
    ] {
        let mut player = actor(&pvf, 11, [x + 50, y, 0])?;
        player.runtime.hp.value = hp;
        let packet = crate::global::network::SendHitObjectPacket(
            &mut player,
            m.identity(),
            [0x111, 11],
            bounds,
            stuck,
        );
        let (actual, _) = Monster::strike_packet(
            (&data, MONSTER, 0.),
            &m.attack_values(),
            (m.identity(), m.identity()),
            m.position(),
            &mut vec![],
            &mut player,
            &b.rules,
            attack,
            1,
            Contact {
                bounds,
                direction: facing(true),
                facing: facing(true),
                custom: None,
            },
            &mut b.effects,
            Some(&packet),
            Some((m, control, &mut b.hits)),
        )?;
        assert_eq!(actual, stuck);
        let reports = &player.runtime.damage.reports;
        if stuck {
            assert!(reports.is_empty());
            assert_eq!(player.runtime.hp.value, hp);
        } else if control {
            assert_eq!(reports.len(), 2);
            let report = &reports[0];
            let delta = hp - hp / 3;
            assert_eq!(
                (report.damage, report.applied, report.hp),
                (delta, delta, hp / 3)
            );
            assert!(report.critical);
            assert_eq!(
                (report.attacker, report.target),
                (m.identity(), [0x111, 11])
            );
            assert_eq!(reports[1].applied, hp / 3 - player.runtime.hp.value);
        } else {
            assert_eq!(reports.len(), 1);
        }
    }
    let (_, _, mut other, _) = placement_fixture(1601, 4, 21)?;
    let target = &mut other.monsters[0];
    target.info.monster_unique_id += 1;
    target.hp = 101;
    m.heart_monster(target, bounds, 5)?;
    assert_eq!(target.hp, 33);
    assert_eq!(target.sync.reports[0].damage, 68);
    Ok(())
}

/// 受体 22 发送 13，休斯控制席 11 的 +40C 不得写远端角色，14 仍携带完整差额。
#[test]
fn sky_dragon_palace_heart_peer() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(2409, 2, 28)?;
    let (_, _, mut peer, _) = placement_fixture(2409, 2, 28)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    for b in [&mut host, &mut peer] {
        b.monsters[0].set_master(Some(11), 0);
        b.monsters[0].probe_attack(1, 0)?;
    }
    let m = &mut peer.monsters[0];
    let [x, y, _] = m.position();
    let data = m.data.clone();
    let attack = data.skills[1].attack.as_ref().unwrap();
    let mut player = actor(&pvf, 22, [x + 50, y, 0])?;
    let mut remote = actor(&pvf, 22, [x + 50, y, 0])?;
    remote.runtime.controlling = false;
    remote.runtime.hp.value = 101;
    let bounds = CollisionBox::from_bounds([x + 10, y - 4, 35, 20, 12, 19]);
    let packet = crate::global::network::SendHitObjectPacketWithNoStuck(
        &mut player,
        m.identity(),
        [0x111, 22],
        bounds,
    );
    Monster::strike_packet(
        (&data, MONSTER, 0.),
        &m.attack_values(),
        (m.identity(), m.identity()),
        m.position(),
        &mut vec![],
        &mut player,
        &peer.rules,
        attack,
        1,
        Contact {
            bounds,
            direction: facing(true),
            facing: facing(true),
            custom: None,
        },
        &mut peer.effects,
        Some(&packet),
        Some((m, false, &mut peer.hits)),
    )?;
    assert_eq!(peer.hits.len(), 1);
    let remaining = player.runtime.hp.value;
    let mut messages = Vec::new();
    peer.collect_peer([0x111, 22], [0; 2], 50, &mut messages)?;
    let payload = transfer(1, messages)?
        .into_iter()
        .find(|p| p.opcode == HIT)
        .unwrap();
    let hit = HitPacket::decode_body(&payload.body)?;
    let map = &room.collision;
    assert_eq!(
        host.receive_native_contact(11, &hit, &mut remote, map, 50)?,
        Some(false)
    );
    assert_eq!(
        host.receive_native_contact(22, &hit, &mut remote, map, 50)?,
        Some(true)
    );
    assert_eq!(
        host.receive_native_contact(22, &hit, &mut remote, map, 50)?,
        Some(false)
    );
    assert_eq!(remote.runtime.hp.value, 101);
    let reports = host.take_native_damage_reports();
    assert_eq!(reports.len(), 1);
    let mut messages = Vec::new();
    host.collect_peer([0x111, 11], [0; 2], 51, &mut messages)?;
    let payload = transfer(0, messages)?
        .into_iter()
        .find(|p| p.opcode == HP_DAMAGE)
        .unwrap();
    let p = HpDamagePacket::decode_body(&payload.body)?;
    assert_eq!(p, reports[0].0);
    assert_eq!((p.hp, p.damage, p.applied, p.critical), (101, 68, 68, true));
    let mut bad = p;
    bad.contact_remaining[1] += 1;
    assert_ne!(
        peer.receive_native_damage(11, &bad, &mut player, map)?,
        Some(true)
    );
    assert_eq!(
        peer.receive_native_damage(11, &p, &mut player, map)?,
        Some(true)
    );
    assert_ne!(
        peer.receive_native_damage(11, &p, &mut player, map)?,
        Some(true)
    );
    assert_eq!(player.runtime.hp.value, remaining);
    assert_eq!(player.runtime.damage.reports.len(), 1);
    Ok(())
}

/// 五种常驻模板保留攻击表的空洞、原始下标和实际 ANI。
#[test]
fn sky_dragon_slots() -> Result<()> {
    for (row, id, slots) in [
        (0, 51, &[0, 1][..]),
        (3, 50, &[0, 1]),
        (4, 70, &[0, 2]),
        (7, 72, &[0, 1, 2]),
        (15, 71, &[0, 1, 2, 3, 4]),
    ] {
        let (_, _, b, _) = placement_fixture(1601, row, 21)?;
        let m = &b.monsters[0];
        assert_eq!(m.info.monster_index, id);
        assert_eq!(
            m.data.skills.iter().map(|s| s.index).collect::<Vec<_>>(),
            slots
        );
        for s in &m.data.skills {
            assert_eq!(s.attack.is_some(), (id, s.index) != (51, 1));
        }
        if id == 51 {
            let mut b = b;
            let m = &mut b.monsters[0];
            assert!(m.attack_skill(&m.data.skills, 1).attack.is_none());
            m.probe_attack(0, 0)?;
            m.probe_attack(1, 1)?;
            assert_eq!(m.attack_skill(&m.data.skills, 1).index, 0);
            assert_eq!(m.state_packet().arguments, [1]);
        }
    }
    Ok(())
}

/// 将地图领主分别装入控制席和观察席，保留编号和房间通行。
fn pair() -> Result<(Archive, Room, Battle, Battle)> {
    let (pvf, mut room, _, group) = placement_fixture(1601, 15, 21)?;
    let maps = MapCatalog::load(&pvf)?;
    room.monster_difficulty.basis = 19;
    room.monster_difficulty.dungeon_index = Some(11);
    let MapInfo::Create(start) = &mut room.start.info else {
        unreachable!()
    };
    start.monsters[0].monster_type = 3;
    let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
    let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    for b in [&mut host, &mut peer] {
        b.monsters[0].set_master(Some(11), 0);
    }
    Ok((pvf, room, host, peer))
}

/// 起身、心脏攻击、感电、附层清除、格挡倍率、背后破防。
#[test]
fn sky_dragon_guard_and_spark() -> Result<()> {
    let (pvf, _, mut b, _) = pair()?;
    let m = &mut b.monsters[0];
    let [x, y, _] = m.position();
    let mut player = actor(&pvf, 11, [x + 50, y, 0])?;
    let hp = player.runtime.hp.value;
    let mut damage = crate::combat::damage::DamageCalculationResult {
        damage: 61,
        critical: false,
        recorded_additional_damage: 0,
    };
    m.lakius_critical(&mut damage);
    assert_eq!(damage.damage, 61);
    damage.critical = true;
    m.lakius_critical(&mut damage);
    assert_eq!(damage.damage, 122);
    m.probe_attack(1, 0)?;
    assert!(m.dragon_heart());
    assert_eq!(m.attached.len(), 2);
    let contact = CollisionBox::from_bounds([x + 10, y - 4, 35, 20, 12, 19]);
    m.heart_character(&mut player, contact)?;
    assert_eq!(player.runtime.hp.value, hp / 3);
    assert!(m.dragon_rise(100)?);
    assert_eq!(m.state_packet().arguments, vec![3]);
    assert_eq!(m.attached.len(), 1);
    assert_eq!(m.attached[0].0.layer, 200);
    let a = m.data.skills[3].attack.as_ref().unwrap();
    assert_eq!(a.active_status[0].duration, 10000);
    m.right = true;
    m.switch(State::Custom(0), 200)?;
    assert!(m.attached.is_empty());
    let mut atk = AttackInfo::default();
    atk.attack_type = 0;
    for (kind, expected) in [(0, 34), (1, 25), (2, 100)] {
        atk.hit_attack_type = kind;
        let mut response = m.monster_defense(&atk, false);
        m.dragon_guard(&atk, x + 40, contact, &mut response, true, 210)?;
        assert_eq!((response.kind, response.damage_percent), (2, expected));
        let effects = &m.objects.effects;
        assert_eq!(effects[effects.len() - 2].position, [x + 20, y, 44]);
    }
    let axis = m.attack_motion.axes.unwrap()[0];
    assert_eq!(
        (
            axis.velocity,
            axis.acceleration,
            axis.acceleration_remaining_ms
        ),
        (-300., 3000, 100)
    );
    atk.absolute_damage = 100;
    atk.hit_attack_type = 0;
    let before = m.hp;
    let hit = MonsterHit {
        object: None,
        immediate: None,
        attacker: [0x111, 11],
        attack: atk.clone(),
        hit: Contact {
            bounds: contact,
            direction: facing(false),
            facing: facing(false),
            custom: None,
        },
        now: 215,
        controller: true,
        seed: 0,
    };
    m.apply_hit(&mut player, &b.rules, hit, &mut b.effects, false)?;
    let report = m.sync.reports.last().unwrap();
    assert_eq!(report.response, 2);
    assert_eq!(report.applied, before - m.hp);
    assert!(report.applied > 0 && b.effects.is_empty());
    assert_eq!(m.state, State::Custom(0));
    let mut response = m.monster_defense(&atk, false);
    m.dragon_guard(&atk, x - 40, contact, &mut response, true, 220)?;
    assert_eq!((response.kind, response.damage_percent), (0, 100));
    assert_eq!(m.state, State::Waiting);
    Ok(())
}

/// 分身门限是严格小于一半，十八传送方向和 UID，十九恢复两端各自可攻击的实例。
#[test]
fn sky_dragon_split() -> Result<()> {
    let (pvf, room, mut b, mut peer) = pair()?;
    let map = &room.collision;
    let m = &mut b.monsters[0];
    let [x, y, _] = m.position();
    let mut a = actor(&pvf, 11, [x - 160, y, 0])?;
    let mut other = actor(&pvf, 22, [x - 190, y, 0])?;
    m.hp = (m.max_hp() + 1) / 2;
    b.update(&mut a, map, 334, &[&other])?;
    assert_eq!(b.monsters.len(), 1);
    let m = &mut b.monsters[0];
    m.switch(State::Waiting, 335)?;
    m.hp = m.max_hp() / 2 - 1;
    let start = m.position();
    // 不预先替观察席同步位置和生命，同帧 04、0C 和 05 必须足够恢复分身。
    assert_ne!(peer.monsters[0].hp, m.hp);
    b.update(&mut a, map, 668, &[&other])?;
    assert_eq!(b.monsters.len(), 2, "{:?}", start);
    let p = b.monsters[0].state_packet();
    assert_eq!(p.state, 18);
    // 观察席仍是满血，不能提前创建分身或消耗本次机会。
    assert!(!peer.receive_object(11, ObjectMessage::State(p.clone()), map)?);
    assert_eq!(peer.monsters.len(), 1);
    let mut messages = Vec::new();
    b.collect_peer([0x111, 11], [0; 2], 668, &mut messages)?;
    let mut division_received = false;
    let mut hp_updates = 0;
    for msg in transfer(0, messages)? {
        if !matches!(msg.opcode, MOTION | SET_STATE | SET_HP) {
            continue;
        }
        let pkt =
            ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |key| peer.motion(key))?.unwrap();
        if pkt.identity() == b.monsters[0].identity() && msg.opcode == SET_HP {
            hp_updates += 1;
        }
        if matches!(&pkt,ObjectMessage::State(state) if state==&p) {
            assert_eq!(hp_updates, 1);
            division_received = true;
        }
        if pkt.identity() == b.monsters[1].identity() {
            assert!(division_received);
        }
        assert!(peer.receive_object(11, pkt, map)?);
    }
    assert!(division_received);
    assert_eq!(hp_updates, 1);
    assert!(!peer.receive_object(11, ObjectMessage::State(p), map)?);
    for t in [&b, &peer] {
        assert_eq!(t.monsters.len(), 2);
        assert!(
            t.monsters
                .iter()
                .all(|m| m.damage_protected() && !m.visible())
        );
        assert!(!t.monsters[1].is_map_monster());
        assert_eq!(t.monsters[1].master(), None);
        assert_eq!(t.monsters[1].hp, b.monsters[0].hp);
        assert_eq!(t.monsters[0].hp, t.monsters[1].hp);
    }
    let mut end = None;
    for now in (688..=4000).step_by(20) {
        b.update(&mut a, map, now, &[&other])?;
        peer.update(&mut other, map, now, &[&a])?;
        let mut messages = Vec::new();
        b.collect_peer([0x111, 11], [0; 2], now, &mut messages)?;
        for msg in transfer(0, messages)? {
            if !matches!(msg.opcode, SET_MASTER | MOTION | SET_STATE | SET_HP) {
                continue;
            }
            let pkt =
                ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |key| peer.motion(key))?.unwrap();
            if let ObjectMessage::State(s) = &pkt
                && s.state == 19
            {
                end = Some(s.clone());
            }
            assert!(peer.receive_object(11, pkt, map)?);
        }
        if end.is_some() {
            break;
        }
    }
    let p = end.context("missing 19")?;
    assert_eq!(p.state, 19);
    assert!(!peer.receive_object(11, ObjectMessage::State(p), map)?);
    peer.finish_dragons(4000)?;
    for t in [&b, &peer] {
        assert!(
            t.monsters
                .iter()
                .all(|m| m.visible() && !m.damage_protected())
        );
        let mut xs = [t.monsters[0].position()[0], t.monsters[1].position()[0]];
        xs.sort();
        assert_eq!(xs, [start[0] - 80, start[0] + 80]);
    }
    let id = b.monsters[1].identity();
    assert_eq!(id, peer.monsters[1].identity());
    // 隐藏时 50FC30 使用场外坐标。22 更靠左，且 11 已经控制本体。
    for t in [&b, &peer] {
        assert_eq!(t.monsters[1].master(), Some(22));
        assert_eq!(t.monsters[0].master(), Some(11));
    }
    // 分身重新落位后依旧有独立的两秒门。06 必须先于接管者的首个 04、05。
    let pos = b.monsters[1].position();
    a.runtime.teleport(map, pos);
    other.runtime.teleport(map, [pos[0] + 300, pos[1], 0]);
    b.monsters[0].set_master(Some(11), 2687);
    b.monsters[1].switch(State::Waiting, 2687)?;
    b.distribute(&a, &[&other], 2687);
    assert_eq!(b.monsters[1].master(), Some(22));
    b.distribute(&a, &[&other], 2688);
    assert_eq!(b.monsters[1].master(), Some(11));
    let mut out = Vec::new();
    b.collect_peer([0x111, 11], [0; 2], 2688, &mut out)?;
    let mut seen = Vec::new();
    for msg in transfer(0, out)? {
        if !matches!(msg.opcode, SET_MASTER | MOTION | SET_STATE | SET_HP) {
            continue;
        }
        let pkt =
            ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |key| peer.motion(key))?.unwrap();
        if pkt.identity() != id {
            continue;
        }
        seen.push(msg.opcode);
        assert!(peer.receive_object(11, pkt, map)?);
    }
    assert_eq!(seen.first(), Some(&SET_MASTER));
    assert!(seen.contains(&MOTION) && seen.contains(&SET_STATE));
    assert_eq!(peer.monsters[1].master(), Some(11));
    assert!(!b.receive_master(22, id, 22));
    assert!(!peer.receive_master(11, id, 11));
    Ok(())
}

/// 05 之后接收原 PTL，落下时只能捕获一次。耐久耗尽后恢复原位。
#[test]
fn sky_dragon_cage() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, ParticleMovement, PassiveObjectPacket};
    let (pvf, room, mut host, mut peer) = pair()?;
    let map = &room.collision;
    let m = &mut host.monsters[0];
    let [x, y, _] = m.position();
    let mut local = actor(&pvf, 11, [x - 120, y, 0])?;
    let mut remote = actor(&pvf, 22, [x - 200, y, 0])?;
    local.runtime.resources.motions.advance(0)?;
    let origin = local.runtime.position();
    m.right = false;
    peer.monsters[0].right = false;
    m.control.target = Some(crate::action::Key::Character([0x111, 11]));
    m.probe_attack(4, 0)?;
    assert_eq!(m.state_packet().arguments, [4]);
    assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
    host.update(&mut local, map, 0, &[&remote])?;
    let msg = host
        .summons
        .created
        .iter()
        .find(|p| p.opcode == CREATE_PASSIVE_OBJECT)
        .context("missing cage")?;
    let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
    assert_eq!(p.index, 267);
    assert_eq!(p.motion.position, [origin[0], origin[1], 500]);
    let mut bad = p.clone();
    bad.motion.gravity += 1;
    assert!(!peer.receive_native_throw(11, &bad, map, 0)?);
    assert!(peer.receive_native_throw(11, &p, map, 0)?);
    assert!(!peer.receive_native_throw(11, &p, map, 0)?);
    let mut out = Vec::new();
    host.collect_peer([0x111, 11], [0; 2], 0, &mut out)?;
    let cast = out
        .iter()
        .position(|m| {
            m.opcode == SET_STATE
                && SetStatePacket::decode_body(&m.body)
                    .is_ok_and(|s| s.state == 8 && s.arguments == [4])
        })
        .context("missing slot 4")?;
    let created = out
        .iter()
        .position(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .context("missing 15h")?;
    assert!(cast < created);
    let mut caught = false;
    for now in (20..=1800).step_by(20) {
        local.runtime.resources.now_ms = now;
        host.update(&mut local, map, now, &[&remote])?;
        peer.update(&mut remote, map, now, &[&local])?;
        if let Some(o) = host.monsters[0]
            .objects
            .instances
            .iter()
            .find(|o| o.cage_target().is_some())
        {
            if !caught {
                let packet = host
                    .hits
                    .iter()
                    .find(|p| p.attacker == o.peer_id.unwrap())
                    .unwrap()
                    .clone();
                assert!(peer.receive_hit(&mut local, packet.clone())?);
                assert!(!peer.receive_hit(&mut local, packet)?);
                caught = true;
            }
            assert_eq!(o.hp, Some(934));
            assert_eq!(o.scene_effects.len(), 1);
            assert!(!o.attack_enabled && !o.damage_boxes().is_empty());
        }
    }
    assert!(caught);
    let o = host.monsters[0]
        .objects
        .instances
        .iter_mut()
        .find(|o| o.cage_target().is_some())
        .context("cage disappeared")?;
    assert_eq!(o.position()[2], 0);
    let cage = o.peer_id.unwrap();
    // 鬼剑士普攻框来自武器 C 层。攻击力设为足以一击破笼，碰撞使用原始武器帧。
    use crate::character::{
        action_entry::{ActionEntryEnvironment, ActionMotion},
        motion_player::AttackSelection,
        weapon::SwordmanWeapon,
    };
    let (_, doc) = dnf_pvf::character::Document::for_job(&pvf, 0)?;
    local.change_weapon(&pvf, &doc, SwordmanWeapon::Katana.index())?;
    let r = &mut local.runtime;
    r.resources.now_ms = 1810;
    r.attack_enabled = true;
    let handle = r.resources.load_attack(&pvf, AttackSelection::Normal(0))?;
    r.resources.install_attack_info(handle)?;
    let motions = &mut r.resources.motions;
    let body = motions
        .body_motion(ActionMotion::NormalAttack, 0)
        .context("missing normal attack")?;
    motions.setCurrentAnimation(Some(body))?;
    let ani = dnf_pvf::ani::Animation::parse_for_playback(
        &pvf.read("equipment/character/swordman/weapon/katana/katanac/attack1.ani")?,
    )?;
    let mut blade = crate::animation::AnimationClip::from_animation(&ani)?;
    for (f, timing) in blade
        .frames
        .iter_mut()
        .zip(&motions.getCurrentAnimation().unwrap().1.clip.frames)
    {
        f.delay_ms = timing.delay_ms;
    }
    motions.install_additional_bodies(body, vec![Arc::new(blade)])?;
    motions.attack.stuck = -100.;
    motions.attack.absolute_damage = 2000;
    for frame in 0..motions.getCurrentAnimation().unwrap().1.clip.frames.len() {
        let motions = &mut local.runtime.resources.motions;
        motions.seek_frame(frame.try_into()?, 1810)?;
        motions.advance(1810)?;
        host.attack_grabbing_legs(&mut local, true)?;
        if host.hits.iter().any(|p| p.target == cage) {
            break;
        }
    }
    assert!(host.hits.iter().any(|p| p.target == cage));
    assert!(
        host.monsters[0]
            .objects
            .instances
            .iter()
            .find(|o| o.peer_id == Some(cage))
            .unwrap()
            .dead
    );
    // 状态一携带控制端的绝对耐久，接收席的同编号物件必须同时解除。
    let mut damage = Vec::new();
    host.collect_peer([0x111, 11], [0; 2], 1810, &mut damage)?;
    let packet = damage
        .iter()
        .filter(|m| m.opcode == SET_STATE)
        .filter_map(|m| SetStatePacket::decode_body(&m.body).ok())
        .find(|p| [p.network_id, p.object_id] == cage && p.state == 1)
        .context("missing cage HP")?;
    assert!(packet.arguments[1] <= 0);
    assert!(peer.receive_object(11, ObjectMessage::State(packet), map)?);
    assert!(
        peer.monsters[0]
            .objects
            .instances
            .iter()
            .find(|o| o.peer_id == Some(cage))
            .unwrap()
            .dead
    );
    host.resolve_cages(&mut local, &[&remote], map, 2000)?;
    assert_eq!(local.runtime.position(), origin);
    let m = &mut host.monsters[0];
    m.control.target = Some(crate::action::Key::Character([0x111, 11]));
    m.probe_attack(4, 1999)?;
    assert_eq!(m.state_packet().arguments, [0]);
    m.probe_attack(4, 2000)?;
    assert_eq!(m.state_packet().arguments, [4]);
    Ok(())
}

/// 7FECC0 只通知蓝翼龙。确认 5000 毫秒边界、概率上界、零概率及 1D 的两个 WORD。
#[test]
fn sky_dragon_alert() -> Result<()> {
    use dnf_protocol::peer::MonsterMessagePacket;
    let (pvf, room, mut b, group) = placement_fixture(1601, 0, 21)?;
    for row in [3, 4, 7] {
        let (_, _, mut other, _) = placement_fixture(1601, row, 21)?;
        let mut m = other.monsters.remove(0);
        m.info.monster_unique_id += u16::from(row);
        b.monsters.push(m);
    }
    b.install_control(11, Some(group), 0);
    for m in &mut b.monsters {
        m.set_master(Some(11), 0);
    }
    let target = [0x111, 22];
    for (i, t, r, projectile) in [
        (2, 5000, 0, true), (2, 5001, 60, true), (3, 10001, 0, true),
        (2, 5001, 59, false), (2, 5001, 59, true),
    ] {
        b.monsters[i].dragon_alert(projectile, Some(target), t, || r);
        b.finish_dragons(t)?;
        assert_eq!(b.summons.created.len(), usize::from(r == 59 && projectile));
    }
    let msg = MonsterMessagePacket::decode_body(&b.summons.created[0].body)?;
    assert_eq!(msg.arguments, [22, 0x111]);
    assert_eq!(msg.command, 0x14);
    assert_eq!(msg.object, b.monsters[0].identity());
    assert_eq!(b.monsters[0].native_ai_mode.mode, 2);
    assert!(b.monsters[1].control.target.is_none());
    let mut p = actor(&pvf, 22, [150, 300, 0])?;
    b.install_control(22, Some(group), 0);
    for m in &mut b.monsters {
        m.set_master(Some(11), 0);
    }
    b.monsters[0].control.target = None;
    assert!(!b.receive_monster_message_with_party(22, &msg, &room.collision, &mut p, &[], 5010)?);
    b.monsters[0].set_master(Some(22), 5010);
    assert!(!b.receive_monster_message_with_party(11, &msg, &room.collision, &mut p, &[], 5010)?);
    b.monsters[0].set_master(Some(11), 5010);
    assert!(b.receive_monster_message_with_party(11, &msg, &room.collision, &mut p, &[], 5010)?);
    assert_eq!(
        b.monsters[0].control.target,
        Some(crate::action::Key::Character(target))
    );
    Ok(())
}

/// 翼龙的原槽一单测直接请求状态八，不替 AI 打开关闭的攻击槽。蓝翼龙另走 MOB 通用冲刺。
#[test]
fn sky_dragon_wings() -> Result<()> {
    let (_, room, mut b, _) = placement_fixture(1601, 3, 21)?;
    let m = &mut b.monsters[0];
    m.right = true;
    m.probe_attack(1, 0)?;
    assert_eq!(m.attached.len(), 1);
    let end = m.attached[0].0.clock.clip.duration_ms();
    m.serimalion_dash(&room.collision, end - 1, 1)?;
    assert!(m.attack_motion.axes.is_none());
    m.serimalion_dash(&room.collision, end, 1)?;
    let axis = m.attack_motion.axes.unwrap()[0];
    assert_eq!(
        (
            axis.velocity,
            axis.acceleration,
            axis.acceleration_remaining_ms
        ),
        (1400., -4000, 350)
    );
    assert!(m.wing_impact(end + 1)?);
    assert_eq!(m.state_packet().state, 4);
    assert_eq!(m.state_packet().arguments, [4, 0, 1, 200, 200]);
    m.switch(State::Waiting, end + 2)?;
    let mut attack = AttackInfo::default();
    attack.damage_reaction = 1;
    m.react(&attack, MovementDirection::Right, 0, false, true, end + 3)?;
    assert_eq!(m.state_packet().arguments.get(5), Some(&2));
    let (pvf, room, mut b, _) = placement_fixture(1601, 0, 21)?;
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    let [x, y, _] = m.position();
    let mut p = actor(&pvf, 11, [x - 60, y, 0])?;
    m.right = x < room.collision.columns() as i32 * 8;
    m.probe_attack(0, 0)?;
    assert!(
        m.attack_body()
            .body
            .to_ascii_lowercase()
            .ends_with("dashready.ani")
    );
    for t in (0..=1000).step_by(20) {
        b.update(&mut p, &room.collision, t, &[])?;
        if t < 1000 {
            assert!(b.monsters[0].attack_motion.axes.is_none());
        }
    }
    assert!(
        b.monsters[0]
            .attack_body()
            .body
            .to_ascii_lowercase()
            .ends_with("dash.ani")
    );
    assert!(b.monsters[0].attack_motion.axes.unwrap()[0].velocity.abs() >= 200.);
    Ok(())
}

/// 活动 36 与第二类事件不主动开启。核对 11 号 DGN 的声明、基准等级和通知 29 的实际装载。
#[test]
fn sky_dragon_events() -> Result<()> {
    let (pvf, mut room, _, _) = placement_fixture(1601, 0, 19)?;
    let maps = MapCatalog::load(&pvf)?;
    room.monster_difficulty.dungeon_index = Some(11);
    let MapInfo::Create(start) = &mut room.start.info else {
        unreachable!()
    };
    for (i, id) in [61726, 61459].into_iter().enumerate() {
        let mut row = start.monsters[0].clone();
        row.monster_unique_id += 1 + i as u16;
        row.monster_index = id;
        start.monsters.push(row);
    }
    let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
    b.install_control(11, None, 0);
    assert_eq!(b.monsters[1].data.attack_slot(0), Some(0));
    assert!(b.monsters[1].data.skills[0].attack.is_some());
    assert!(b.monsters[2].data.attack_slot(0).is_none());
    b.monsters[2].confirm_death()?;
    let mut player = actor(&pvf, 11, [410, 284, 0])?;
    let mut scene = death::DeathScene::load(&pvf)?;
    for now in (0..=1000).step_by(10) {
        player.runtime.resources.now_ms = now;
        b.update(&mut player, &room.collision, now, &[])?;
        b.resolve_monster_summons(&pvf, &room.collision, &mut player, &mut scene.scene, now)?;
        if b.monsters[2]
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 8889)
        {
            return Ok(());
        }
    }
    anyhow::bail!("missing event explosion")
}

/// 分别绑定 APC 与普通怪物域，控制端写回目标坐标，移除后恢复各自的出生点。
#[test]
fn sky_dragon_cage_active_targets() -> Result<()> {
    use crate::{
        ai_character::Scripts, character::equipment::EquipmentRules, dungeon::battle::apc::Apc,
    };
    use dnf_pvf::equipment::Catalog;
    let (pvf, room, mut battle, _) = pair()?;
    let map = &room.collision;
    let [x, y, _] = battle.monsters[0].position();
    let mut player = actor(&pvf, 11, [x - 60, y, 0])?;
    let (catalog, rules) = (Catalog::load_runtime(&pvf)?, EquipmentRules::load(&pvf)?);
    let values = dnf_pvf::monster::ai::OperatingValues::load(&pvf)?;
    let scripts = Arc::new(Scripts::load(
        &pvf,
        &values,
        "aicharacter/_weresist/magician/firewitch/body.aic",
        0,
    )?);
    let mut info = battle.monsters[0].info.clone();
    info.monster_unique_id += 1;
    info.monster_index = 15608;
    info.monster_type = 5;
    info.monster_level = 55;
    let original = [x + 60, y, 0];
    let mut apc = Apc::from_scripts(&pvf, &catalog, &rules, scripts, info, original, 0, 0)?;
    apc.setMaster(11, 11);
    let (_, _, mut other, _) = placement_fixture(1601, 3, 19)?;
    let mut target = other.monsters.remove(0);
    target.info.monster_unique_id += 2;
    target.set_master(Some(11), 0);
    target.set_attack_position(original);
    let ids = [apc.identity(), target.identity()];
    let (mut apc, mut target) = (Some(apc), Some(target));
    // 两次分别用同一张图里的原 PTL 创建，目标在生成后入场，隔离取位与回收回调。
    for (i, id) in ids.into_iter().enumerate() {
        let now = i as i32 * 2100;
        let m = &mut battle.monsters[0];
        m.right = false;
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        m.probe_attack(4, now)?;
        battle.update(&mut player, map, now, &[])?;
        if i == 0 {
            battle.apcs.push(apc.take().unwrap());
        } else {
            battle.monsters.push(target.take().unwrap());
        }
        let o = battle.monsters[0]
            .objects
            .instances
            .iter_mut()
            .find(|o| o.definition.index == 267 && !o.dead)
            .context("missing cage")?;
        let [cx, cy, _] = o.position();
        assert!(o.bind_cage(id, original, now)?);
        battle.resolve_cages(&mut player, &[], map, now)?;
        let pos = |b: &Battle| {
            if i == 0 {
                b.apcs[0].player.runtime.position()
            } else {
                b.monsters[1].position()
            }
        };
        assert_eq!(pos(&battle), [cx, cy - 1, 0]);
        battle.monsters[0]
            .objects
            .instances
            .iter_mut()
            .find(|o| o.cage_target() == Some(id))
            .unwrap()
            .destroy()?;
        battle.resolve_cages(&mut player, &[], map, now)?;
        assert_eq!(pos(&battle), original);
        if i == 0 {
            battle.apcs.pop();
        } else {
            battle.monsters.pop();
        }
    }
    Ok(())
}

/// 两名玩家站在同一落点。各自的 13 先在本机生效，后到的另一席不能改绑。
#[test]
fn sky_dragon_cage_simultaneous() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, ParticleMovement, PassiveObjectPacket};
    let (pvf, room, mut host, mut peer) = pair()?;
    let map = &room.collision;
    let [x, y, _] = host.monsters[0].position();
    let at = [x - 120, y, 0];
    let mut a = actor(&pvf, 11, at)?;
    let mut b = actor(&pvf, 22, at)?;
    a.runtime.resources.motions.advance(0)?;
    b.runtime.resources.motions.advance(0)?;
    let m = &mut host.monsters[0];
    m.right = false;
    peer.monsters[0].right = false;
    m.control.target = Some(crate::action::Key::Character([0x111, 11]));
    m.probe_attack(4, 0)?;
    assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
    host.update(&mut a, map, 0, &[&b])?;
    let msg = host
        .summons
        .created
        .iter()
        .find(|p| p.opcode == CREATE_PASSIVE_OBJECT)
        .context("missing 15")?;
    let shot = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
    assert!(peer.receive_native_throw(11, &shot, map, 0)?);
    for now in (20..=1600).step_by(20) {
        a.runtime.resources.now_ms = now;
        b.runtime.resources.now_ms = now;
        host.update(&mut a, map, now, &[&b])?;
        peer.update(&mut b, map, now, &[&a])?;
    }
    let hit = |battle: &Battle| {
        battle
            .hits
            .iter()
            .find(|p| p.attacker == shot.identity)
            .cloned()
    };
    let first = hit(&host).context("host contact")?;
    let second = hit(&peer).context("peer contact")?;
    assert_eq!(first.target, [0x111, 11]);
    assert_eq!(second.target, [0x111, 22]);
    assert!(!peer.receive_hit(&mut a, first.clone())?);
    assert!(!host.receive_hit(&mut b, second.clone())?);
    for (battle, expected) in [(&host, first.target), (&peer, second.target)] {
        let cage = battle.monsters[0]
            .objects
            .instances
            .iter()
            .find(|o| o.peer_id == Some(shot.identity))
            .unwrap();
        assert_eq!(cage.cage_target(), Some(expected));
        assert_eq!(battle.cage_origins.len(), 1);
        assert!(!cage.attack_enabled);
    }
    Ok(())
}

/// 8027C0 只收对应控制者的无参 12h。它不能把准备位从零变一或产生 50806。
#[test]
fn sky_dragon_blue_message() -> Result<()> {
    use dnf_protocol::peer::MonsterMessagePacket;
    let (pvf, room, mut b, group) = placement_fixture(1601, 0, 21)?;
    b.install_control(22, Some(group), 0);
    let m = &mut b.monsters[0];
    m.set_master(Some(11), 0);
    let [x, y, _] = m.position();
    let mut p = actor(&pvf, 22, [x + 250, y, 0])?;
    let mut msg = MonsterMessagePacket {
        object: m.identity(),
        controller: 11,
        command: 0x12,
        arguments: vec![],
    };
    let map = &room.collision;
    assert!(b.receive_monster_message_with_party(11, &msg, map, &mut p, &[], 10000)?);
    b.update(&mut p, map, 10001, &[])?;
    assert!(b.monsters[0].attached.is_empty());
    assert!(b.monsters[0].objects.instances.is_empty());
    msg.arguments.push(50806);
    assert!(msg.message().is_err());
    assert!(!b.receive_monster_message_with_party(11, &msg, map, &mut p, &[], 10002)?);
    msg.arguments.clear();
    b.monsters[0].set_master(Some(22), 10003);
    assert!(!b.receive_monster_message_with_party(11, &msg, map, &mut p, &[], 10004)?);
    Ok(())
}

/// 本体和分身分别捕获两名玩家。销毁一只只释放它的目标，不清空另一只的登记。
#[test]
fn sky_dragon_cage_two_objects() -> Result<()> {
    let (pvf, room, mut b, _) = pair()?;
    let map = &room.collision;
    let [x, y, _] = b.monsters[0].position();
    let mut a = actor(&pvf, 11, [x - 60, y, 0])?;
    let other = actor(&pvf, 22, [x + 60, y, 0])?;
    let ids = [[0x111, 11], [0x111, 22]];
    let origins = [a.runtime.position(), other.runtime.position()];
    let m = &mut b.monsters[0];
    let mut p = m.state_packet();
    p.state = 18;
    p.arguments = vec![0, 600];
    m.hp = m.max_hp() / 2 - 1;
    let origin = m.position();
    m.set_attack_position([0, y, 0]);
    assert!(!m.receive_dragon_state(&p, map, 0)?);
    m.set_attack_position(origin);
    assert!(m.receive_dragon_state(&p, map, 0)?);
    b.install_dragon_copies()?;
    p.state = 19;
    p.arguments.clear();
    assert!(b.monsters[0].receive_dragon_state(&p, map, 1)?);
    b.finish_dragons(1)?;
    for (i, m) in b.monsters.iter_mut().enumerate() {
        m.set_master(Some(11), 1);
        m.right = i == 1;
        m.control.target = Some(crate::action::Key::Character(ids[i]));
        m.probe_attack(4, 2)?;
    }
    b.update(&mut a, map, 2, &[&other])?;
    for (i, m) in b.monsters.iter_mut().enumerate() {
        let o = m
            .objects
            .instances
            .iter_mut()
            .find(|o| o.definition.index == 267)
            .context("missing 267")?;
        assert!(o.bind_cage(ids[i], origins[i], 3)?);
    }
    b.resolve_cages(&mut a, &[&other], map, 3)?;
    assert_eq!(b.cage_origins.len(), 2);
    assert_ne!(a.runtime.position(), origins[0]);
    b.monsters[0]
        .objects
        .instances
        .iter_mut()
        .find(|o| o.cage_target() == Some(ids[0]))
        .unwrap()
        .destroy()?;
    b.resolve_cages(&mut a, &[&other], map, 4)?;
    assert_eq!(a.runtime.position(), origins[0]);
    assert_eq!(b.cage_origins.len(), 1);
    assert!(
        b.monsters[1]
            .objects
            .instances
            .iter()
            .any(|o| o.cage_target() == Some(ids[1]))
    );
    Ok(())
}

/// 15 的发射者是 11，敌对召唤物由 22 控制。13 只允许由 22 提交，不随鲁卡斯换主。
#[test]
fn sky_dragon_cage_summon_contact() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, ParticleMovement, PassiveObjectPacket};
    let (pvf, room, mut host, mut peer) = pair()?;
    let map = &room.collision;
    let [x, y, _] = host.monsters[0].position();
    let pos = [x + 90, y, 0];
    let mut a = actor(&pvf, 11, [x - 80, y, 0])?;
    let mut b = actor(&pvf, 22, [x + 210, y, 0])?;
    let mut packet = native_summon()?;
    let row = &mut packet.monsters[0];
    row.action = 0;
    row.position = pos.map(|v| v as i16);
    row.parameters.as_mut().unwrap().lifetime = 0;
    let target = host.summon(&pvf, map, &mut a, packet.clone(), 0)?[0];
    let msg = host
        .summons
        .created
        .iter()
        .find(|p| p.opcode == SUMMON_MONSTER)
        .context("missing 16")?;
    assert!(peer.receive_summon(&pvf, map, &a, SummonPacket::decode_body(&msg.body)?, 0)?);
    for battle in [&mut host, &mut peer] {
        battle.monsters[1].set_master(Some(22), 0);
        battle.monsters[1].set_attack_position(pos);
        battle.monsters[0].right = true;
        assert!(battle.monsters[0].opposes(&battle.monsters[1]));
    }
    let m = &mut host.monsters[0];
    m.control.target = Some(crate::action::Key::Monster(target));
    m.probe_attack(4, 0)?;
    assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
    host.update(&mut a, map, 0, &[&b])?;
    let msg = host
        .summons
        .created
        .iter()
        .find(|p| p.opcode == CREATE_PASSIVE_OBJECT)
        .context("missing 15")?;
    let shot = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
    assert!(peer.receive_native_throw(11, &shot, map, 0)?);
    for now in (20..=1600).step_by(20) {
        a.runtime.resources.now_ms = now;
        b.runtime.resources.now_ms = now;
        for battle in [&mut host, &mut peer] {
            battle.monsters[1].set_attack_position(pos);
        }
        host.update(&mut a, map, now, &[&b])?;
        peer.update(&mut b, map, now, &[&a])?;
        assert!(!host.hits.iter().any(|p| p.attacker == shot.identity));
        if let Some(p) = peer
            .hits
            .iter()
            .find(|p| p.attacker == shot.identity)
            .cloned()
        {
            assert_eq!(p.target, target);
            assert!(!host.monster_hit(&mut a, 11, &p, now)?);
            assert!(host.receive_hit(&mut b, p.clone())?);
            assert!(!host.receive_hit(&mut b, p)?);
            for battle in [&host, &peer] {
                assert!(
                    battle.monsters[0]
                        .objects
                        .instances
                        .iter()
                        .any(|o| o.cage_target() == Some(target))
                );
            }
            return Ok(());
        }
    }
    anyhow::bail!("missing summon cage contact")
}
