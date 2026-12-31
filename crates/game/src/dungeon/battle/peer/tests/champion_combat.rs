//! 原 MAP、MOB、ATK、异常表和两席 NUDP 的精英属性结算。
use super::super::super::champion::PROPERTIES;
use super::*;
use crate::character::active_status::ActiveStatus;

/// 在真实摆放行指定属性，仍经原点数、互斥、等级和房间种子筛选。
fn spawn(
    pvf: &Archive,
    maps: &mut MapCatalog,
    room: &mut Room,
    options: &[usize],
) -> Result<Battle> {
    let MapInfo::Create(info) = &mut room.start.info else {
        unreachable!()
    };
    info.monsters[0].monster_type = 1;
    maps.maps
        .get_mut(&room.map_index)
        .unwrap()
        .map
        .dungeon
        .monsters[0]
        .monster_type
        .properties = options
        .iter()
        .map(|&i| PROPERTIES[i].0.to_owned())
        .collect();
    let battle = Battle::load(pvf, maps, room, false, 0)?;
    assert_eq!(
        battle.monsters[0].display().properties,
        options.iter().map(|&i| PROPERTIES[i].1).collect::<Vec<_>>()
    );
    Ok(battle)
}

/// 同一模板逐项检查，主动验证物理与魔法、光与暗、体力与装备防御没有对调。
#[test]
fn champion_combat_options() -> Result<()> {
    let (pvf, mut room, normal, _) = map_fixture(3, 60)?;
    let mut maps = MapCatalog::load(&pvf)?;
    let base = &normal.monsters[0];
    let player = actor(&pvf, 11, [180, 60, 0])?;
    for i in 0..28 {
        let mut battle = spawn(&pvf, &mut maps, &mut room, &[i])?;
        let m = &mut battle.monsters[0];
        let mut hit = AttackInfo::default();
        match i {
            0 | 1 | 4..=7 => {
                for t in [0, 1, 2] {
                    hit.attack_type = t;
                    hit.elemental_properties.clear();
                    assert_eq!(m.display().immune(&hit), matches!((i, t), (0, 1) | (1, 0)));
                }
                for e in 0..4 {
                    hit.elemental_properties = [e, 4].into_iter().collect();
                    assert_eq!(m.display().immune(&hit), i == [4, 5, 7, 6][e as usize]);
                }
            }
            2 | 3 => {
                let mut defense = base.defense_values().defense;
                defense[i - 2] = (defense[i - 2] as f64 * 2.5) as i32;
                assert_eq!(m.defense_values().defense, defense);
            }
            8 => {
                let kind = ActiveStatus::Stun;
                let slot = kind.parameters(&player.runtime.resources.statuses.table, 7, MONSTER);
                let src = crate::character::active_status::ActiveStatusSource::character(
                    &player.runtime,
                )?;
                let states = m.monster_statuses(&player.runtime.resources.statuses);
                assert!(!states.set_monster(kind, &slot, src, 0)?);
                assert!(!states.has(kind));
            }
            9..=12 => {
                hit.elemental_properties = [0, 4].into_iter().collect();
                hit.damage = 100.;
                let e = [0, 1, 3, 2][i - 9];
                assert_eq!(
                    m.display().enchanted(&hit, false).elemental_properties,
                    [0, e].into_iter().collect()
                );
                let passive = m.display().enchanted(&hit, true);
                assert_eq!(passive.damage, 100. * 1.05_f32);
                assert_eq!(passive.elemental_properties, [0, e].into_iter().collect());
                assert!(hit.elemental_properties.contains(&4));
            }
            13 => assert_eq!(m.data.movement_rate, base.data.movement_rate * 3 / 2),
            14 => assert_eq!(m.data.attack_speed, base.data.attack_speed * 2),
            15 => assert_eq!(
                m.reaction.runtime.recovery,
                base.reaction.runtime.recovery * 2
            ),
            16 => {
                let frames = &m.data.down.as_ref().unwrap().clip.frames;
                assert_eq!(frames.last().unwrap().delay_ms, 0);
                let original = &base.data.down.as_ref().unwrap().clip.frames;
                for j in 0..frames.len() - 1 {
                    assert_eq!(frames[j].delay_ms, original[j].delay_ms);
                }
            }
            17 => {
                m.refresh_target_regeneration();
                let hp = m.max_hp();
                let base = m.data.hp_regeneration;
                assert_eq!(
                    m.target_regeneration,
                    Some([
                        base,
                        (f64::from(base as f32) + f64::from(hp) * f64::from(0.3f32)) as i32
                    ])
                );
            }
            18 => {
                hit.damage_reaction = 2;
                hit.lift_up = 400;
                m.apply_damage(1, Some(11), &hit, facing(true), 0, 0)?;
                assert_eq!(m.state, State::Damage);
                assert_eq!(m.reaction.axes.unwrap()[2].velocity, 0.);
            }
            19 => assert!(m.data.resurrection_blast.is_some()),
            20..=26 => assert_eq!(
                m.display().attack_status().unwrap() as usize,
                [3, 11, 15, 0, 6, 2, 5][i - 20]
            ),
            27 => {
                for kind in ActiveStatus::ALL {
                    let b = base.resistance(kind);
                    let delta = if matches!(kind as usize, 0..=9 | 11 | 15) {
                        (100 - b) / 4
                    } else {
                        0
                    };
                    assert_eq!(m.resistance(kind), b + delta);
                }
            }
            _ => unreachable!(),
        }
    }
    Ok(())
}

/// 原控制端抽取、安装与 0E 传输。接收者是本机角色，不得再次广播或替错误控制席结算。
#[test]
fn champion_combat_status_peer() -> Result<()> {
    let (pvf, mut room, _, party) = map_fixture(3, 60)?;
    let mut maps = MapCatalog::load(&pvf)?;
    let mut host = actor(&pvf, 11, [180, 60, 0])?;
    for i in 20..=26 {
        let mut a = spawn(&pvf, &mut maps, &mut room, &[i])?;
        let mut b = spawn(&pvf, &mut maps, &mut room, &[i])?;
        a.install_control(11, Some(party.clone()), 0);
        b.install_control(22, Some(party.clone()), 0);
        let mut copy = actor(&pvf, 22, [180, 60, 0])?;
        copy.runtime.controlling = false;
        let mut local = actor(&pvf, 22, [180, 60, 0])?;
        let m = &a.monsters[0];
        let kind = m.display().attack_status().unwrap();
        for _ in 0..128 {
            m.champion_actor_hit(&mut host, &mut [], &[&copy], &mut a.summons, [0x111, 22])?;
            if !a.summons.created.is_empty() {
                break;
            }
        }
        a.apply_status_mirrors(std::iter::once(&mut copy))?;
        let wire = transfer(0, std::mem::take(&mut a.summons.created))?;
        assert_eq!(wire.len(), 1);
        let p = ActiveStatusPacket::decode_body(&wire[0].body)?;
        assert_eq!(
            (p.level, p.status, p.source),
            (7, kind as u8, Some(a.monsters[0].identity()))
        );
        assert_eq!(
            b.receive_champion_status(33, &p, std::iter::once(&mut local))?,
            None
        );
        let mut bad = p.clone();
        bad.duration += 1;
        assert_eq!(
            b.receive_champion_status(11, &bad, std::iter::once(&mut local))?,
            Some(false)
        );
        assert_eq!(
            b.receive_champion_status(11, &p, std::iter::once(&mut local))?,
            Some(true),
            "{kind:?}"
        );
        for r in [&local.runtime, &copy.runtime] {
            assert!(r.resources.statuses.outgoing.is_empty());
            let first = &r.resources.statuses.get(kind).instances[0];
            assert_eq!(
                (first.level, first.duration, first.source.identity),
                (7, p.duration.into(), p.source)
            );
        }
        b.monsters[0].set_master(Some(22), 100);
        assert_eq!(
            b.receive_champion_status(11, &p, std::iter::once(&mut local))?,
            None
        );
    }
    Ok(())
}

/// 复活发生在致死检查之前。消费通过真实 15 回放，满血致死即使没有 0C 差值也不可再复活。
#[test]
fn champion_combat_resurrection_peer() -> Result<()> {
    let (pvf, mut room, _, party) = map_fixture(3, 60)?;
    let mut maps = MapCatalog::load(&pvf)?;
    let mut a = spawn(&pvf, &mut maps, &mut room, &[19, 17])?;
    let mut b = spawn(&pvf, &mut maps, &mut room, &[19, 17])?;
    a.install_control(11, Some(party.clone()), 0);
    b.install_control(22, Some(party), 0);
    let mut host = actor(&pvf, 11, [180, 60, 0])?;
    let other = actor(&pvf, 22, [170, 60, 0])?;
    let m = &mut a.monsters[0];
    m.apply_damage(
        m.max_hp(),
        Some(22),
        &AttackInfo::default(),
        facing(true),
        0,
        0,
    )?;
    assert_eq!(m.hp, m.max_hp());
    assert!(m.death.is_none() && m.killer.is_none());
    assert_eq!(
        m.champion_properties().copied().collect::<Vec<_>>(),
        [0x40011]
    );
    a.update(&mut host, &room.collision, 0, &[&other])?;
    let mut out = vec![];
    a.collect_peer([0x111, 11], [0; 2], 0, &mut out)?;
    let mut received = 0;
    for msg in transfer(0, out)? {
        if let Ok(p) = StationaryObjectPacket::<0>::decode_body(&msg.body)
            && p.index == 48001
        {
            assert_eq!(p.parameter, 3);
            assert_eq!(b.receive_resurrection(22, &p, 0)?, Some(false));
            assert_eq!(b.receive_resurrection(11, &p, 0)?, Some(true));
            assert_eq!(b.receive_resurrection(11, &p, 0)?, Some(false));
            received += 1;
        }
    }
    assert_eq!(received, 1);
    for battle in [&mut a, &mut b] {
        let m = &mut battle.monsters[0];
        assert_eq!(m.objects.instances.len(), 1);
        assert_eq!(m.native_ai_mode.mode, 16);
        assert!(!m.objects.instances[0].attack_enabled);
        m.advance_native_notifications(1999)?;
        assert!(m.resurrection_protected);
        m.advance_native_notifications(2000)?;
        assert!(!m.resurrection_protected);
        assert_eq!(m.native_ai_mode.mode, 13);
        m.set_master(Some(22), 2000);
        m.apply_damage(
            m.hp,
            Some(11),
            &AttackInfo::default(),
            facing(true),
            0,
            2001,
        )?;
        assert_eq!(m.hp, 0);
        assert!(m.death.is_some());
    }
    Ok(())
}

/// 试探 ATK 即使不扣血，4BC2DD 仍须拒绝免疫该攻击的精英；未免疫的同模板可确认。
#[test]
fn fighter_suplex_champion_defense() -> Result<()> {
    use crate::{character::StateRequest, jobs::fighter::FighterState};
    let (pvf, mut room, _, party) = map_fixture(3, 60)?;
    let mut maps = MapCatalog::load(&pvf)?;
    for (property, immune) in [(1, true), (0, false)] {
        let mut b = spawn(&pvf, &mut maps, &mut room, &[property])?;
        b.install_control(11, Some(party.clone()), 0);
        let owner = [0x111, 11];
        let mut p = PlayerCharacter::load_job(&pvf, 1, [320., 100., 0.], 0, 0, 60, 0)?;
        p.runtime.network_identity = Some(owner);
        p.install_skills(&pvf, &[[9, 1]])?;
        p.update(0, &Default::default(), None)?;
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(FighterState::TryGrab),
            arguments: vec![9],
            priority: 1,
            sent: true,
        })?;
        let m = &mut b.monsters[0];
        m.animation.advance(0)?;
        assert!(m.eligible_for_grab());
        assert_eq!(m.monster_defense(&p.runtime.resources.motions.attack, false).damage_percent == 0, immune);
        let [x, y, z] = m.position();
        let packet = crate::global::network::SendHitObjectPacket(
            &mut p,
            owner,
            m.identity(),
            CollisionBox::from_bounds([x, y, z, 1, 1, 1]),
            false,
        );
        assert!(m.receive_attack(&mut p, &packet, true, &b.rules, &mut b.effects, None)?);
        p.apply_local_notifications()?;
        assert_eq!(p.grab_target().is_some(), !immune);
    }
    Ok(())
}

/// 实际 +314 预估与控制端提交必须都为零，0x14 标记防御响应 2。其它属性仍可扣血。
#[test]
fn champion_combat_immune_hit() -> Result<()> {
    let (pvf, mut room, _, party) = map_fixture(3, 60)?;
    let mut maps = MapCatalog::load(&pvf)?;
    let mut player = actor(&pvf, 11, [180, 60, 0])?;
    for (i, kind, element) in [
        (0, 1, 4),
        (1, 0, 4),
        (4, 1, 0),
        (5, 0, 1),
        (6, 0, 3),
        (7, 1, 2),
    ] {
        let mut b = spawn(&pvf, &mut maps, &mut room, &[i])?;
        b.install_control(11, Some(party.clone()), 0);
        let m = &mut b.monsters[0];
        let start = m.hp;
        for (preview, immune) in [(true, true), (false, true), (false, false)] {
            let mut attack = AttackInfo::default();
            attack.absolute_damage = 123;
            attack.attack_type = if immune { kind } else { 1 - kind };
            attack.elemental_properties = if immune {
                [element, 4].into_iter().collect()
            } else {
                Default::default()
            };
            let value = m
                .apply_hit(
                    &mut player,
                    &b.rules,
                    MonsterHit {
                        object: None,
                        immediate: None,
                        attacker: [0x111, 11],
                        attack,
                        now: 0,
                        controller: true,
                        seed: 0,
                        hit: Contact {
                            bounds: CollisionBox::from_bounds([180, 60, 0, 10, 10, 10]),
                            direction: facing(true),
                            facing: facing(true),
                            custom: None,
                        },
                    },
                    &mut b.effects,
                    preview,
                )?
                .unwrap();
            assert_eq!(value.damage == 0, immune);
            assert_eq!(m.hp == start, immune);
            let reports = m.take_damage_reports();
            if preview {
                assert!(reports.is_empty());
            } else {
                assert_eq!(reports.len(), 1);
                assert_eq!(
                    (reports[0].response, reports[0].hp),
                    (if immune { 2 } else { 0 }, m.hp)
                );
            }
        }
    }
    Ok(())
}

/// 角色与怪物分属不同席位。怪物目标只按发送者的原始精英编号接受自己的 0E，错参数无效。
#[test]
fn champion_combat_mob_status() -> Result<()> {
    let (pvf, mut room, _, party) = map_fixture(3, 60)?;
    let mut maps = MapCatalog::load(&pvf)?;
    let mut a = spawn(&pvf, &mut maps, &mut room, &[21])?;
    let mut b = spawn(&pvf, &mut maps, &mut room, &[21])?;
    for (battle, local) in [(&mut a, 11), (&mut b, 22)] {
        let mut t = spawn(&pvf, &mut maps, &mut room, &[27])?.monsters.remove(0);
        t.info.monster_unique_id += 1;
        t.team = 0;
        battle.monsters.push(t);
        battle.install_control(local, Some(party.clone()), 0);
        battle.monsters[1].set_master(Some(22), 0);
    }
    let mut player = actor(&pvf, 11, [180, 60, 0])?;
    let (left, right) = a.monsters.split_at_mut(1);
    let (m, t) = (&left[0], &mut right[0]);
    for _ in 0..128 {
        m.champion_monster_hit(t, &mut player, 0)?;
        if t.statuses.as_ref().is_some_and(|s| !s.outgoing.is_empty()) {
            break;
        }
    }
    let packet = t.statuses.as_mut().unwrap().outgoing.pop().unwrap();
    let mut forged = packet.clone();
    forged.parameters[0] += 1;
    let source = m.status_source();
    assert!(!b.receive_monster_status(&pvf, 33, &packet, source, 0)?);
    assert!(!b.receive_monster_status(&pvf, 11, &forged, source, 0)?);
    assert!(b.receive_monster_status(&pvf, 11, &packet, source, 0)?);
    let remote = b.monsters[1].statuses.as_ref().unwrap();
    assert!(remote.has(ActiveStatus::Bleeding) && remote.outgoing.is_empty());
    Ok(())
}

/// 用哥布林的实际攻击帧命中远端角色。同一帧重复推进不能再抽取，下一次出手才清除记录。
#[test]
fn champion_combat_contact_frame() -> Result<()> {
    let (pvf, mut room, _, party) = map_fixture(3, 60)?;
    let mut maps = MapCatalog::load(&pvf)?;
    let mut battle = spawn(&pvf, &mut maps, &mut room, &[21])?;
    battle.install_control(11, Some(party), 0);
    let [x, y, _] = battle.monsters[0].position();
    let mut host = actor(&pvf, 11, [x - 100, y, 0])?;
    let mut target = actor(&pvf, 22, [x + 35, y, 0])?;
    target.runtime.controlling = false;
    // Battle::update 接受已由角色更新推进至当前帧的队友快照。
    target.runtime.resources.motions.advance(0)?;
    assert!(target.runtime.can_receive_checked_hit());
    let id = [0x111, 22];
    let mut now = 0;
    for _ in 0..64 {
        let m = &mut battle.monsters[0];
        m.right = true;
        m.switch(State::Attack(m.data.attack_slot(0).unwrap()), now)?;
        assert!(m.champion_contacts.is_empty());
        for _ in 0..100 {
            host.runtime.resources.now_ms = now;
            target.runtime.resources.now_ms = now;
            battle.update(&mut host, &room.collision, now, &[&target])?;
            if battle.monsters[0].champion_contacts.contains(&id) {
                break;
            }
            now += 16;
        }
        let m = &battle.monsters[0];
        assert!(
            m.champion_contacts.contains(&id),
            "t={now} pos={:?} target={:?} right={} state={:?} frame={:?} master={:?} enemy={} consumed={}",
            m.position(),
            target.runtime.position(),
            m.right,
            m.state,
            m.animation.frame,
            m.master(),
            m.enemy_of_character(&target, 0),
            m.consumed
        );
        let count = battle.summons.status_mirrors.len();
        for _ in 0..16 {
            battle.update(&mut host, &room.collision, now, &[&target])?;
            assert_eq!(battle.summons.status_mirrors.len(), count);
        }
        if count != 0 {
            assert_eq!(count, 1);
            let packet = &battle.summons.status_mirrors[0].0;
            assert_eq!(
                (packet.target, packet.status),
                (id, ActiveStatus::Bleeding as u8)
            );
            let mut out = vec![];
            battle.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            let sent = transfer(0, out)?
                .into_iter()
                .filter(|msg| msg.opcode == dnf_protocol::peer::SET_ACTIVE_STATUS)
                .collect::<Vec<_>>();
            assert_eq!(sent.len(), 1);
            assert_eq!(ActiveStatusPacket::decode_body(&sent[0].body)?.target, id);
            return Ok(());
        }
        now += 16;
    }
    anyhow::bail!("哥布林连续攻击未触发出血")
}
