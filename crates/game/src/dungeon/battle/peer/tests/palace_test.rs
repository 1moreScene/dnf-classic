//! 城主宫殿的实图与控制权回放。
use super::*;
use dnf_protocol::peer::StationaryObjectPacket;

/// 从同一 MAP 登记行构造两个独立的战斗实例。
fn pair(map: u16, row: u8) -> Result<(Archive, Room, Battle, Battle)> {
    let (pvf, mut room, _, group) = placement_fixture(map, row, 30)?;
    let maps = MapCatalog::load(&pvf)?;
    room.monster_difficulty.basis = 28;
    room.monster_difficulty.dungeon_index = Some(15);
    if let MapInfo::Create(info) = &mut room.start.info
        && map == 2408
    {
        info.monsters[0].monster_type = 3;
    }
    let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
    let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    for b in [&mut host, &mut peer] {
        b.monsters[0].set_master(Some(11), 0);
    }
    Ok((pvf, room, host, peer))
}

/// 两个朝向各经过真实 Cast 帧。接收端拒绝错误段数和重复发射。
#[test]
fn palace_laser() -> Result<()> {
    for right in [true, false] {
        let (pvf, room, mut host, mut peer) = pair(2408, 4)?;
        let map = &room.collision;
        let mut a = actor(&pvf, 11, [250, 300, 0])?;
        let other = actor(&pvf, 22, [260, 300, 0])?;
        for b in [&mut host, &mut peer] {
            let m = &mut b.monsters[0];
            m.right = right;
            assert_eq!(m.info.monster_index, 3000);
            m.probe_attack(1, 0)?;
        }
        let mut packets = vec![];
        for now in (0..=1300).step_by(10) {
            host.update(&mut a, map, now, &[&other])?;
            // Cast 第 6 帧开始两层，LaserRing 持续 320 ms，LaserWind 持续 480 ms。
            if matches!(now, 790 | 800 | 1110 | 1250 | 1300) {
                let layers = host.monsters[0].attached.iter().map(|(a, _)| a.layer).collect::<Vec<_>>();
                let expected: &[i32] = match now {
                    800 | 1110 => &[100, 200],
                    1250 => &[100],
                    _ => &[],
                };
                assert_eq!(layers, expected, "Cast {now} ms");
            }
            for msg in std::mem::take(&mut host.summons.created) {
                if msg.opcode != dnf_protocol::peer::CREATE_PASSIVE_OBJECT {
                    continue;
                }
                let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                let mut bad = p.clone();
                bad.parameter += 1;
                assert!(!peer.receive_laser(11, &bad, map, now)?);
                assert!(peer.receive_laser(11, &p, map, now)?);
                assert!(!peer.receive_laser(11, &p, map, now)?);
                let o = peer.monsters[0].objects.instances.last().unwrap();
                assert_eq!(o.laser_segments().count(), p.parameter as usize);
                packets.push((now, p.index, host.monsters[0].animation.frame));
            }
        }
        assert_eq!(packets, [(200, 48029, Some(2)), (650, 46003, Some(5))]);
    }
    Ok(())
}

/// 8084D0 的模式、声音都在首拍前建立。808FAD 在 50EF20 之后固定倍率，观察端也按原延时推进。
#[test]
fn palace_lord_clocks() -> Result<()> {
    let (_, room, mut host, mut peer) = pair(2408, 4)?;
    let m = &mut host.monsters[0];
    let observer = &mut peer.monsters[0];
    for actor in [&mut *m, &mut *observer] {
        assert_eq!(actor.native_ai_mode.mode, 15);
        assert!(actor.has_native_ai_mode());
        assert_eq!(actor.object_audio().collect::<Vec<_>>(), [(0xb1fe, Some("ZIEG_FLOAT_LOOP"))]);
        assert_eq!(actor.attack_rate(), 800);
    }
    for (start, slot, at, frame) in [(0, 0, 760, 3), (2000, 2, 1000, 3), (4000, 1, 650, 5)] {
        m.probe_attack(slot, start)?;
        observer.last = Some(start);
        assert!(observer.receive(&room.collision, ObjectMessage::State(m.state_packet()))?);
        for actor in [&mut *m, &mut *observer] {
            assert_eq!(actor.animation.speed_percent, 100.);
            actor.advance_body(start + at - 1)?;
            assert_eq!(actor.animation.frame, Some(frame - 1));
            actor.advance_body(start + at)?;
            assert_eq!(actor.animation.frame, Some(frame));
            actor.last = Some(start + at);
            actor.object_audio().for_each(drop);
        }
    }
    for actor in [m, observer] {
        actor.confirm_death()?;
        // 城主停止三个动作组后，构造器登记的死亡语音走独立组。重复确认不得再次播放。
        assert_eq!(
            actor.object_audio().collect::<Vec<_>>(),
            [
                (0xb1fe, None),
                (0xb1ff, None),
                (0xb200, None),
                (-1, Some("ZIEG_DIE_VOICE")),
            ]
        );
        actor.confirm_death()?;
        assert!(actor.object_audio().next().is_none());
    }
    Ok(())
}

/// 8098D0 在基类处理 STUCK 之前创建跟随效果，控制席和观察席各一次，重复的 13 不再触发。
#[test]
fn palace_shield_contact() -> Result<()> {
    let (pvf, room, mut host, mut peer) = pair(2408, 4)?;
    for (battle, control) in [(&mut host, true), (&mut peer, false)] {
        let m = &mut battle.monsters[0];
        let pos = m.position();
        m.apply_condition([2, 2]);
        for (shield, stuck) in [(false, true), (true, true), (true, false)] {
            if shield && !m.lord_shield() {
                m.apply_condition([0, 2]);
            }
            let mut p = actor(&pvf, 11, pos)?;
            p.update(0, &Default::default(), Some(&room.collision))?;
            let attack = &mut p.runtime.resources.motions.attack;
            attack.attack_enemy = true;
            attack.weapon_damage_apply = false;
            attack.damage = 0.;
            attack.absolute_damage = 0;
            let packet = crate::global::network::SendHitObjectPacket(
                &mut p, [0x111, 11], m.identity(),
                crate::collision::CollisionBox { origin: pos.map(|v| v as f32), size: [1.; 3] },
                stuck,
            );
            let before = (m.objects.effects.len(), m.hp);
            for first in [true, false] {
                assert_eq!(m.receive_attack(&mut p, &packet, control, &battle.rules, &mut battle.effects, None)?, first);
                assert_eq!(m.objects.effects.len(), before.0 + usize::from(shield));
                assert_eq!(m.hp, before.1);
            }
        }
    }
    Ok(())
}

/// 809260 的两名敌人须同时在圆内。视野外的显式半径仍生效，伪装、非战斗队和死亡均排除。
#[test]
fn palace_nova_targets() -> Result<()> {
    let (pvf, _, mut b, _) = pair(2408, 4)?;
    let m = &b.monsters[0];
    let [x, y, _] = m.position();
    let ranges = m.data.attack_kinds[2].ranges;
    let radius = ((ranges[0][0] + ranges[2][0]) as f32 * 1.5) as i32;
    let local = actor(&pvf, 11, [x, y, 0])?;
    let mut other = actor(&pvf, 22, [x + radius, y, 0])?;
    let mut count_two = |p: &PlayerCharacter, r| {
        let party = PartyFrame {
            map_targets: &[], controller: true, others: &[p], before: &[], after: &[], seat: 0,
            winds: &mut b.winds, summons: &mut b.summons, monster_hit: None, player_object_count: 0,
            projectile_count: 0, target_hit: &mut b.target_hit, equipment_hits: &mut b.equipment_hits,
            hits: &mut b.hits, score: &mut b.score,
        };
        m.has_nearby_enemies(&local, &party, &[], 0x11, Some(r), 2)
    };
    assert!(count_two(&other, radius));
    assert!(!count_two(&other, radius - 1));
    other.effects.camouflaged = true;
    assert!(!count_two(&other, radius));
    other.effects.camouflaged = false;
    other.runtime.pvp_group = Some(200);
    assert!(!count_two(&other, radius));
    other.runtime.pvp_group = None;
    other.runtime.hp.dead = true;
    assert!(!count_two(&other, radius));
    Ok(())
}

/// 按真实时间步进十二帧。预警、后继雷击和回落各自检查。
#[test]
fn palace_rising() -> Result<()> {
    let (pvf, room, mut host, mut peer) = pair(2408, 4)?;
    let map = &room.collision;
    let mut a = actor(&pvf, 11, [250, 300, 0])?;
    let other = actor(&pvf, 22, [260, 300, 0])?;
    host.monsters[0].switch(State::Custom(0), 0)?;
    let state = host.monsters[0].state_packet();
    assert_eq!((state.state, state.arguments.as_slice()), (17, &[200][..]));
    assert!(peer.receive_object(11, ObjectMessage::State(state), map)?);
    let mut markers = 0;
    let mut strikes = 0;
    for now in (0..=4200).step_by(10) {
        host.update(&mut a, map, now, &[&other])?;
        host.resolve_zealots(&pvf, map, &mut a, now)?;
        for msg in std::mem::take(&mut host.summons.created) {
            if msg.opcode != dnf_protocol::peer::CREATE_PASSIVE_OBJECT {
                continue;
            }
            if let Ok(p) = StationaryObjectPacket::<24>::decode_body(&msg.body) {
                assert!(peer.receive_monster_warning(&pvf, 11, &p, map, now)?);
                assert!(!peer.receive_monster_warning(&pvf, 11, &p, map, now)?);
                markers += 1;
            } else {
                let p = dnf_protocol::peer::WarningChild::decode(&msg.body)?;
                assert!(peer.receive_monster_warning_child(11, &p, now)?);
                strikes += 1;
            }
        }
        if now == 1000 {
            assert_eq!(host.monsters[0].position()[2], 200);
        }
    }
    assert_eq!((markers, strikes), (10, 10));
    assert_eq!(host.monsters[0].position()[2], 20);
    Ok(())
}

/// 验证低血量、同伴档变化、近距离改招、换动作护盾保留。
#[test]
fn palace_nova() -> Result<()> {
    let (pvf, room, mut b, _) = pair(2408, 4)?;
    let m = &mut b.monsters[0];
    let base = m.movement_rate();
    assert!(!m.lord_shield());
    m.apply_condition([2, 2]);
    m.apply_condition([0, 2]);
    assert!(m.lord_shield());
    assert_eq!(m.monster_damage_percent(&AttackInfo::default(), false), 69);
    assert!(m.movement_rate() > base);
    m.apply_condition([0, 1]);
    let mut a = actor(&pvf, 11, [250, 300, 0])?;
    b.update(&mut a, &room.collision, 10, &[])?;
    let m = &mut b.monsters[0];
    m.lord_attack(1, m.position(), 20)?;
    assert_eq!(m.state_packet().arguments, [2]);
    assert_eq!(m.attached.len(), 4);
    m.switch(State::Waiting, 21)?;
    assert_eq!(m.attached.len(), 1);
    Ok(())
}

/// 50007 与 71 共用心脏攻击、牢笼和防御状态，不允许普通摆放行要求分身。
#[test]
fn palace_sius() -> Result<()> {
    let (_, room, mut b, mut peer) = pair(2409, 2)?;
    let m = &mut b.monsters[0];
    assert_eq!(m.info.monster_index, 50007);
    assert_eq!(m.data.skills.len(), 5);
    m.probe_attack(1, 0)?;
    assert!(m.dragon_heart());
    assert_eq!(m.attached.len(), 2);
    m.switch(State::Custom(0), 10)?;
    assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), &room.collision)?);
    Ok(())
}

/// 2412 同时含五种职业。接近和受击不重复推迟两秒时钟。
#[test]
fn palace_statues() -> Result<()> {
    for (row, id) in [(0, 80), (1, 84), (2, 82), (3, 81), (4, 83)] {
        let (pvf, _, mut b, _) = placement_fixture(2412, row, 28)?;
        let mut a = actor(&pvf, 11, [500, 300, 0])?;
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, id);
        assert!(m.soldier_sleeping());
        assert!(m.blocks_status_install());
        assert_eq!(m.attack_motion.extra, Some(0));
        assert_eq!(m.monster_damage_percent(&AttackInfo::default(), false), 0);
        m.soldier_hit(&mut a, false, 1);
        m.soldier_hit(&mut a, true, 1500);
        assert!(m.advance_knight_wake(2000)?);
        assert!(m.animation.IsPause());
        assert!(m.advance_knight_wake(2001)?);
        assert!(!m.animation.IsPause());
        let end = 2001 + m.animation.clip.duration_ms();
        assert!(!m.advance_knight_wake(end)?);
        assert!(!m.blocks_status_install());
        assert_eq!(m.monster_damage_percent(&AttackInfo::default(), false), 100);
        m.probe_attack(0, end + 10)?;
        assert_eq!(m.state_packet().arguments, [0]);
        if id == 84 {
            assert_eq!(m.attached.len(), 2);
        }
        if id == 81 {
            assert_eq!(m.data.skills[0].throws[0].object.definition.index, 30549);
        }
    }
    Ok(())
}

/// 7FD610 的双槽只解除一个，第二次接触才能再吸收。7FD480 既不跳过其他目标也不重复命中同一目标。
#[test]
fn palace_sius_absorb() -> Result<()> {
    use crate::character::active_status::ActiveStatus::{Bless, Haste};
    let (pvf, room, mut b, mut peer) = pair(2409, 2)?;
    let mut a = actor(&pvf, 11, [450, 300, 0])?;
    let m = &mut b.monsters[0];
    assert!(m.data.targeting.score.statuses.iter().all(|&s| s));
    for kind in [Haste, Bless] {
        assert!(a.runtime.set_active_status(
            kind,
            1,
            5000,
            &vec![1; kind.parameter_count()],
            Default::default()
        )?);
    }
    m.sius_contact(&mut a)?;
    assert!(!a.runtime.has_active_status(Haste));
    assert!(a.runtime.has_active_status(Bless));
    assert_eq!(m.native_multipliers[&0], 1.1);
    m.sius_contact(&mut a)?;
    assert!(!a.runtime.has_active_status(Bless));
    m.sius_contact(&mut a)?;
    assert_eq!(m.native_multipliers[&0], 1.2);
    let mut seq = [1, 0, 0, 49, 0, 25, 25].into_iter();
    m.sius_thunder(vec![([450, 300, 0], 7), ([510, 300, 0], 1)], || {
        seq.next().unwrap()
    });
    assert_eq!(m.native.markers, [[425, 324], [510, 300]]);
    b.resolve_zealots(&pvf, &room.collision, &mut a, 10)?;
    assert_eq!(b.summons.created.len(), 2);
    for msg in &b.summons.created {
        let p = StationaryObjectPacket::<24>::decode_body(&msg.body)?;
        assert_eq!(u16::from_le_bytes(p.data[..2].try_into()?), 30071);
        assert!(peer.receive_monster_warning(&pvf, 11, &p, &room.collision, 10)?);
        assert!(!peer.receive_monster_warning(&pvf, 11, &p, &room.collision, 10)?);
    }
    Ok(())
}

/// 7FD610 跨类型按挂接次序解除，缓存重施排到末尾。同帧的装备附魔不参与。
#[test]
fn palace_dispel_order() -> Result<()> {
    use crate::character::equipment_attack::CNEnchantWeapon;
    let (pvf, _, mut b, _) = pair(2409, 2)?;
    let sius = &mut b.monsters[0];
    let mut p = super::monster_audit::dispel_target(&pvf, 450, 300)?;
    let spell = || CNEnchantWeapon::spell(0, 20, 60, 1520, 0);
    p.runtime.enchant_weapon(0, 3000, 1520);
    p.runtime
        .common_skills
        .super_armor
        .attach(Some(20), 3, 1, true, 1520, 3000, vec![]);
    p.runtime.resources.enchantments.push(spell());
    sius.sius_contact(&mut p)?;
    assert!(!p.runtime.common_skills.active(38));
    assert!(p.runtime.common_skills.active(20));
    p.runtime
        .common_skills
        .super_armor
        .attach(Some(20), 3, 1, true, 1520, 3000, vec![]);
    sius.sius_contact(&mut p)?;
    assert_eq!(p.runtime.resources.enchantments.len(), 1);
    assert!(p.runtime.resources.enchantments[0].dispel_order.is_none());
    assert!(p.runtime.common_skills.active(20));
    sius.sius_contact(&mut p)?;
    assert!(!p.runtime.common_skills.active(20));
    assert!(p.runtime.common_skills.active(39));
    let (_, _, mut other, _) = pair(2411, 0)?;
    let target = &mut other.monsters[0];
    for spell_first in [true, false] {
        if spell_first {
            target.enchantments.push(spell());
        }
        target.attach_stat_group(
            vec![crate::global::status::CreateChangeStatus(6, true, 50.)],
            3000,
            1520,
            true,
            None,
        );
        if !spell_first {
            target.enchantments.push(spell());
        }
        sius.sius_monster(target, true, 1520)?;
        assert_eq!(target.enchantments.is_empty(), spell_first);
        assert_eq!(target.changes.is_empty(), !spell_first);
        sius.sius_monster(target, true, 1520)?;
        assert!(!target.has_dispellable());
    }
    Ok(())
}

/// 808532 的 1Dh、控制席转移、退场后的模式一冲击波和任务 20 两条路径。
#[test]
fn palace_lord_copy() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, MONSTER_MESSAGE, MonsterMessagePacket};
    for quest in [false, true] {
        let (pvf, room, mut host, mut peer) = pair(2408, 4)?;
        let mut a = actor(&pvf, 11, [400, 300, 0])?;
        let mut b = actor(&pvf, 22, [440, 300, 0])?;
        let map = &room.collision;
        let mut scene = death::DeathScene::load(&pvf)?;
        host.set_lord_quest(quest);
        peer.set_lord_quest(quest);
        host.update(&mut a, map, 1, &[&b])?;
        let msg = host
            .summons
            .created
            .iter()
            .find(|p| p.opcode == MONSTER_MESSAGE)
            .unwrap();
        assert_eq!(msg.body.len(), 10);
        let p = MonsterMessagePacket::decode_body(&msg.body)?;
        assert_eq!(p.command, 14);
        let id = [0, p.arguments[0] as u16];
        assert!(!peer.receive_monster_message(22, &p, map, &mut b, 1)?);
        assert!(peer.receive_monster_message(11, &p, map, &mut b, 1)?);
        assert!(!peer.receive_monster_message(11, &p, map, &mut b, 1)?);
        for (world, player) in [(&mut host, &mut a), (&mut peer, &mut b)] {
            let copy = &world.monsters[1];
            assert_eq!(copy.identity(), id);
            assert_eq!((copy.team(), copy.position()[0]), (0, -3000));
            assert!(
                !copy.visible() && !copy.active() && copy.damage_protected() && !copy.map_boss()
            );
            world.monsters[1].set_master(Some(22), 2);
            world.monsters[0].confirm_death()?;
            world.boss_checked(world.monsters[0].identity()[1], true)?;
            world.update(player, map, 400, &[])?;
            world.resolve_monster_summons(&pvf, map, player, &mut scene.scene, 400)?;
            world.resolve_monster_summons(&pvf, map, player, &mut scene.scene, 401)?;
            assert_eq!(world.monsters.len(), 2);
            assert!(world.open());
            let pos = world.monsters[0].position();
            let copy = &mut world.monsters[1];
            assert_eq!(copy.visible(), !quest);
            assert_eq!(
                copy.take_lord_balloon(),
                (!quest).then_some(("......", 10000))
            );
            assert!(copy.take_lord_balloon().is_none());
            if !quest {
                assert_eq!(copy.position(), [pos[0], pos[1], 20]);
            }
        }
        let shots = peer
            .summons
            .created
            .iter()
            .filter(|p| p.opcode == CREATE_PASSIVE_OBJECT)
            .collect::<Vec<_>>();
        assert_eq!(shots.len(), usize::from(!quest));
        if !quest {
            let p = StationaryObjectPacket::<0>::decode_body(&shots[0].body)?;
            assert_eq!((p.owner, p.index, p.parameter), (Some(id), 48001, 1));
            assert_eq!(host.monsters[1].master(), Some(22));
            assert_eq!(host.monsters[1].position(), p.position.map(i32::from));
            assert_eq!(host.monsters[1].right, p.direction.initial_right());
            assert_eq!(host.receive_lord_blast(22, &p, 401)?, Some(true));
            assert_eq!(host.receive_lord_blast(22, &p, 401)?, Some(false));
            for now in (410..=2600).step_by(20) {
                peer.update(&mut b, map, now, &[&a])?;
                if now == 410 {
                    let wave = &peer.monsters[1].objects.instances[0];
                    assert_eq!(wave.position()[2], 0);
                    assert_eq!(wave.attached.len(), 2);
                }
            }
            assert!(peer.monsters[1].objects.instances.iter().all(|o| o.dead));
        }
    }
    Ok(())
}

/// 四种控偶师仅提供距离、血量和真实目标，验证状态 17 的帧 6 和召唤后强化。
#[test]
fn palace_natural_casts() -> Result<()> {
    for (row, id, golem, modes) in [
        (0, 37, 31, &[0, 1, 4][..]),
        (1, 38, 32, &[0, 1, 2][..]),
        (2, 50006, 34, &[0, 1][..]),
        (5, 39, 33, &[0, 1, 5][..]),
    ] {
        let (pvf, room, mut battle, _) = placement_fixture(2413, row, 28)?;
        battle.install_control(11, None, 0);
        let mut scene = death::DeathScene::load(&pvf)?;
        let mut p = actor(&pvf, 11, [400, 300, 0])?;
        p.runtime.damage.clock = || 0;
        p.runtime.damage.random.borrow_mut().seed = 17;
        p.runtime.hit_enabled = false;
        p.runtime.attack_enabled = false;
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, id);
        m.hp = m.max_hp() / 4;
        let mut seen = std::collections::BTreeSet::new();
        for now in (0..=120000).step_by(20) {
            let m = &battle.monsters[0];
            let [x, y, _] = m.position();
            let dx = m.sight.unwrap() * (if seen.contains(&1) { 1 } else { 2 }) / 3;
            let x = if x + dx < room.collision.columns() as i32 * 16 {
                x + dx
            } else {
                x - dx
            };
            p.runtime.physics.axes[0].position = x as f32;
            p.runtime.physics.axes[1].position = y as f32;
            p.runtime.resources.now_ms = now;
            battle.update(&mut p, &room.collision, now, &[])?;
            battle.resolve_monster_summons(&pvf, &room.collision, &mut p, &mut scene.scene, now)?;
            let m = &battle.monsters[0];
            let d = m.doll_master.as_ref().unwrap();
            if m.state == State::Custom(0) && d.used {
                seen.insert(d.cast);
            }
            if modes.iter().all(|v| seen.contains(v)) {
                break;
            }
        }
        assert_eq!(seen, modes.iter().copied().collect(), "monster {id}");
        assert!(
            battle
                .monsters
                .iter()
                .any(|m| !m.is_map_monster() && m.info.monster_index == golem)
        );
    }
    Ok(())
}

/// 不关闭其它招式，连跑选敌、半血条件、浮空落雷和休斯对攻击中目标的格挡。
#[test]
fn palace_natural_reactions() -> Result<()> {
    use crate::character::{active_status::ActiveStatus, state::CharacterState};
    for (map, row, bolt) in [(2408, 4, 30072), (2409, 2, 30071)] {
        let (pvf, room, mut battle, _) = pair(map, row)?;
        battle.install_control(11, None, 0);
        let mut p = actor(&pvf, 11, [400, 300, 0])?;
        p.runtime.damage.clock = || 0;
        p.runtime.damage.random.borrow_mut().seed = 17;
        p.runtime.hit_enabled = false;
        p.runtime.attack_enabled = false;
        let lord = map == 2408;
        if !lord {
            p.runtime.action.state = CharacterState::NormalAttack;
            for kind in [ActiveStatus::Haste, ActiveStatus::Bless] {
                assert!(p.runtime.set_active_status(
                    kind,
                    1,
                    120000,
                    &vec![1; kind.parameter_count()],
                    Default::default()
                )?);
            }
        }
        let m = &mut battle.monsters[0];
        m.hp = m.max_hp() / 2;
        let mut reaction = false;
        let mut fired = false;
        for now in (0..=120000).step_by(20) {
            let m = &battle.monsters[0];
            let [x, y, _] = m.position();
            let dx = if lord { 160 } else { 60 };
            p.runtime.physics.axes[0].position = (x + if m.right { dx } else { -dx }) as f32;
            p.runtime.physics.axes[1].position = y as f32;
            p.runtime.resources.now_ms = now;
            battle.update(&mut p, &room.collision, now, &[])?;
            battle.resolve_zealots(&pvf, &room.collision, &mut p, now)?;
            let m = &battle.monsters[0];
            reaction |= m.state == State::Custom(0)
                && (!lord || (m.lord_shield() && m.position()[2] == 200));
            fired |= m
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == bolt);
            if reaction && fired {
                break;
            }
        }
        assert!(
            reaction && fired,
            "map={map} reaction={reaction} bolt={fired}"
        );
    }
    Ok(())
}

/// 8178CC 先发五个 WORD，起手结束才装直线 PTL，失效后只能产生一个 23016。
#[test]
fn palace_jol() -> Result<()> {
    use dnf_protocol::peer::{SET_PARTICLE, SetParticlePacket};
    for right in [false, true] {
        let (pvf, room, mut host, mut peer) = pair(2412, 2)?;
        let mut a = actor(&pvf, 11, [700, 300, 0])?;
        a.runtime.hit_enabled = false;
        let mut other = actor(&pvf, 22, [900, 300, 0])?;
        other.runtime.hit_enabled = false;
        for b in [&mut host, &mut peer] {
            let m = &mut b.monsters[0];
            m.trigger_soldier(0);
            m.advance_knight_wake(2000)?;
            assert!(!m.advance_knight_wake(2000 + m.animation.clip.duration_ms())?);
            m.position = [500., 300., 0.];
            m.right = right;
            m.probe_attack(0, 4000)?;
        }
        let mut seen = vec![];
        for now in (4000..=7400).step_by(10) {
            host.update(&mut a, &room.collision, now, &[&other])?;
            peer.update(&mut other, &room.collision, now, &[&a])?;
            for msg in std::mem::take(&mut host.summons.created) {
                if msg.opcode != dnf_protocol::peer::CREATE_PASSIVE_OBJECT {
                    continue;
                }
                if let Ok(p) = StationaryObjectPacket::<10>::decode_body(&msg.body) {
                    assert_eq!(p.index, 23008);
                    assert_eq!(p.position, [if right { 568 } else { 432 }, 300, 60]);
                    assert_eq!(
                        p.data,
                        [2000u16, 1000, 10, 1267, 1118]
                            .map(u16::to_le_bytes)
                            .concat()
                            .as_slice()
                    );
                    let mut bad = p.clone();
                    bad.data[6] ^= 1;
                    assert_eq!(
                        peer.receive_statue_jol(11, &bad.message().body, now)?,
                        Some(false)
                    );
                    seen.push(23008);
                } else {
                    let p = StationaryObjectPacket::<4>::decode_body(&msg.body)?;
                    assert_eq!((p.index, p.data), (23016, [67, 0, 10, 0]));
                    // 身份、方向与附加数据均正确，但位置在父弹轨迹之外。拒绝时不能消耗爆炸机会。
                    for position in [
                        [500, 300, 60],
                        [p.position[0], 100, 60],
                        [p.position[0], 300, 500],
                    ] {
                        let mut bad = p.clone();
                        bad.position = position;
                        assert_eq!(
                            peer.receive_statue_jol(11, &bad.message().body, now)?,
                            Some(false)
                        );
                    }
                    seen.push(23016);
                }
                assert_eq!(peer.receive_statue_jol(11, &msg.body, now)?, Some(true));
                assert_eq!(peer.receive_statue_jol(11, &msg.body, now)?, Some(false));
            }
            for msg in host.monsters[0]
                .objects
                .take_messages()
                .into_iter()
                .filter(|m| m.opcode == SET_PARTICLE)
            {
                let p = SetParticlePacket::decode_body(&msg.body)?;
                let world = &mut peer.monsters[0].objects;
                assert!(world.receive_monster_particle(&p, &room.collision, now)?);
                assert!(!world.receive_monster_particle(&p, &room.collision, now)?);
                assert_eq!(
                    world.instances[0].particle.as_ref().unwrap().life,
                    Some(1000)
                );
                assert!((world.instances[0].body_scale() - 1.267).abs() < 0.00001);
                seen.push(9);
            }
            if seen.len() == 3 {
                break;
            }
        }
        assert_eq!(
            seen,
            [23008, 9, 23016],
            "{:?}",
            host.monsters[0]
                .objects
                .instances
                .iter()
                .map(|o| (
                    o.position(),
                    o.definition.index,
                    o.particle.as_ref().and_then(|p| p.life),
                    o.motion.spawn.at
                ))
                .collect::<Vec<_>>()
        );
    }
    Ok(())
}

/// 十五秒前不升空。自然时钟到期后检查正式 04、05、状态十八和两端垂直位置。
#[test]
fn palace_rising_peer() -> Result<()> {
    use dnf_protocol::peer::{MOTION, SET_STATE};
    let (pvf, room, mut host, mut peer) = pair(2408, 4)?;
    let map = &room.collision;
    let [x, y, _] = host.monsters[0].position();
    let mut a = actor(&pvf, 11, [x - 200, y, 0])?;
    let mut other = actor(&pvf, 22, [x - 270, y, 0])?;
    a.runtime.hit_enabled = false;
    other.runtime.hit_enabled = false;
    let mut states = vec![];
    for now in [0, 15000].into_iter().chain((15010..=19000).step_by(10)) {
        if now <= 15000 {
            let m = &mut host.monsters[0];
            for t in &mut m.attack_timers {
                t.set_enabled(false);
            }
        }
        host.update(&mut a, map, now, &[&other])?;
        peer.update(&mut other, map, now, &[&a])?;
        let mut messages = Vec::new();
        host.collect_peer([0x111, 11], [0; 2], now, &mut messages)?;
        for msg in transfer(0, messages)? {
            if !matches!(msg.opcode, MOTION | SET_STATE) {
                continue;
            }
            let pkt =
                ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |key| peer.motion(key))?.unwrap();
            if let ObjectMessage::State(p) = &pkt {
                if p.state >= 17 {
                    states.push((now, p.state));
                }
            }
            assert!(
                peer.receive_object(11, pkt, map)?,
                "拒绝 {} 于 {now}",
                msg.opcode
            );
        }
        if states.len() >= 2 && host.monsters[0].position()[2] == 20 {
            assert_eq!(peer.monsters[0].position()[2], 20);
            break;
        }
    }
    assert_eq!(states.first(), Some(&(15010, 17)), "{states:?}");
    assert_eq!(states.get(1).map(|p| p.1), Some(18), "{states:?}");
    assert_eq!(peer.monsters[0].position()[2], 20);
    Ok(())
}

/// 69B030 的实际命中要在 PTL 到期前生成子物件，不能在失效时再发一份。
#[test]
fn palace_jol_contact() -> Result<()> {
    use dnf_protocol::peer::{SET_PARTICLE, SetParticlePacket};
    let (pvf, room, mut b, mut peer) = pair(2412, 2)?;
    let mut a = actor(&pvf, 11, [660, 300, 0])?;
    let other = actor(&pvf, 22, [950, 300, 0])?;
    for side in [&mut b, &mut peer] {
        let m = &mut side.monsters[0];
        m.trigger_soldier(0);
        m.advance_knight_wake(2000)?;
        assert!(!m.advance_knight_wake(2000 + m.animation.clip.duration_ms())?);
        m.position = [500., 300., 0.];
        m.right = true;
        m.probe_attack(0, 4000)?;
    }
    let mut explosions = vec![];
    let mut started = None;
    for now in (4000..=7100).step_by(10) {
        a.update(now, &Default::default(), Some(&room.collision))?;
        b.update(&mut a, &room.collision, now, &[&other])?;
        for o in &b.monsters[0].objects.instances {
            if o.definition.index == 23008 && o.particle.is_some() {
                started.get_or_insert(now);
            }
        }
        for msg in std::mem::take(&mut b.summons.created) {
            if msg.opcode != dnf_protocol::peer::CREATE_PASSIVE_OBJECT {
                continue;
            }
            // 观察席尚未推进本地飞行时钟也必须接受真实的接触中心。
            assert_eq!(peer.receive_statue_jol(11, &msg.body, now)?, Some(true));
            if let Ok(p) = StationaryObjectPacket::<4>::decode_body(&msg.body)
                && p.index == 23016
            {
                explosions.push((now, p.position));
            }
        }
        for msg in b.monsters[0]
            .objects
            .take_messages()
            .into_iter()
            .filter(|m| m.opcode == SET_PARTICLE)
        {
            let p = SetParticlePacket::decode_body(&msg.body)?;
            assert!(
                peer.monsters[0]
                    .objects
                    .receive_monster_particle(&p, &room.collision, now)?
            );
        }
    }
    assert_eq!(explosions.len(), 1);
    assert!(explosions[0].0 - started.unwrap() < 1000, "{explosions:?}");
    assert!((630..690).contains(&explosions[0].1[0]));
    Ok(())
}

/// 只让正面角色进入实弹主 ANI 的长框，导引和绘制段不应提前扣血。
#[test]
fn palace_laser_contact() -> Result<()> {
    for right in [true, false] {
        let (pvf, room, mut b, _) = pair(2408, 4)?;
        let m = &mut b.monsters[0];
        let [x, y, _] = m.position();
        let mut a = actor(&pvf, 11, [x + if right { 240 } else { -240 }, y, 0])?;
        let hp = a.runtime.hp.value;
        m.right = right;
        m.probe_attack(1, 0)?;
        let mut fired = false;
        for now in (0..=1600).step_by(10) {
            a.update(now, &Default::default(), Some(&room.collision))?;
            b.update(&mut a, &room.collision, now, &[])?;
            fired |= b.monsters[0]
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 46003);
            if !fired {
                assert_eq!(a.runtime.hp.value, hp);
            }
            if a.runtime.hp.value < hp {
                break;
            }
        }
        assert!(fired);
        assert!(a.runtime.hp.value < hp, "朝右 {right} 未命中");
    }
    Ok(())
}
