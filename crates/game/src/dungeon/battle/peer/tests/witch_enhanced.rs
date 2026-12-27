//! 23043 由玩家本人生产，经两名怪物之间的 05 与直接 13 对照各跳实伤。
use super::*;
use crate::character::{StateRequest, movement::MovementDirection};
use dnf_protocol::peer::{SET_STATE, SetStatePacket, StationaryObjectPacket};

/// APC 在怪物更新后才投递原生接触。同帧超过等待间隔时，13 必须排在下一份 05 前面。
#[test]
fn witch_enhanced_mami_contact_order() -> Result<()> {
    use crate::{ai_character::Scripts, character::equipment::EquipmentRules};
    use dnf_protocol::peer::{DESTROY_OBJECT, DestroyObjectPacket, HIT};
    let (a, mut room, _, party) = placement_fixture(7101, 0, 60)?;
    let MapInfo::Create(info) = &mut room.start.info else {
        unreachable!()
    };
    let mut second = info.monsters[0].clone();
    second.monster_unique_id += 1;
    info.monsters.push(second);
    let maps = MapCatalog::load(&a)?;
    let mut b = Battle::load(&a, &maps, &room, false, 0)?;
    let mut observer = Battle::load(&a, &maps, &room, false, 0)?;
    let scripts = Arc::new(Scripts::load(
        &a,
        &dnf_pvf::monster::ai::OperatingValues::load(&a)?,
        "aicharacter/_weresist/magician/mami/body.aic",
        0,
    )?);
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    for (b, seat) in [(&mut b, 11), (&mut observer, 22)] {
        b.apcs.clear();
        b.apcs.push(Apc::from_scripts(
            &a,
            &catalog,
            &rules,
            scripts.clone(),
            MapMonster {
                prefix: 0,
                list_index: 0,
                monster_unique_id: 30000,
                monster_index: 15605,
                monster_level: scripts.character.profile.identity.level,
                monster_type: 5,
                is_box_monster: 0,
                box_index: 0,
            },
            [420, 230, 0],
            0,
            0,
        )?);
        b.install_control(seat, Some(party), 0);
        for (i, m) in b.monsters.iter_mut().enumerate() {
            m.team = 100;
            m.position = [560. + i as f32 * 110., 230., 0.];
            m.animation.advance(0)?;
            m.set_master(Some(11), 0);
            m.hp = 1000000;
        }
    }
    let mut local = actor(&a, 11, [120, 230, 0])?;
    let mut peer = actor(&a, 22, [180, 230, 0])?;
    b.install_native_targets(&mut local, &[&peer])?;
    observer.install_native_targets(&mut peer, &[&local])?;
    let p = &mut b.apcs[0].player;
    p.runtime.resources.facing = MovementDirection::Right;
    p.runtime.damage.clock = || 0;
    for arguments in [vec![0, 0, 100, 400, 600, 0, 4, 4], vec![1]] {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    let mut sequence = vec![];
    let mut id = None;
    let mut jumps = 0;
    for now in (0..=4000).step_by(220) {
        b.apcs[0].player.update(now, &Default::default(), None)?;
        observer.apcs[0]
            .player
            .update(now, &Default::default(), None)?;
        b.resolve_apc_native_monster_contacts(&mut local, &[&peer], now)?;
        b.create_apc_objects(&a, &room.collision, &mut local, &[&peer], now)?;
        let mut messages = vec![];
        b.collect_peer([0x111, 11], [0; 2], now, &mut messages)?;
        for msg in messages {
            match msg.opcode {
                CREATE_PASSIVE_OBJECT => {
                    let header = dnf_protocol::peer::PassiveObjectHeader::decode(&msg.body)?;
                    if header.index == 23043 {
                        id = Some(header.identity);
                        let (_, data) =
                            StationaryObjectPacket::<0>::decode_stationary_data(&msg.body)?;
                        jumps = data[6] as usize;
                        assert!(!observer.receive_apc_mage_stationary(22, &msg.body, now)?);
                        assert!(observer.receive_apc_mage_stationary(11, &msg.body, now)?);
                    }
                }
                SET_STATE => {
                    let state = SetStatePacket::decode_body(&msg.body)?;
                    if Some([state.network_id, state.object_id]) == id {
                        assert!(observer.receive_object(
                            11,
                            ObjectMessage::State(state),
                            &room.collision
                        )?);
                        sequence.push(SET_STATE);
                    }
                }
                HIT if Some(HitPacket::decode_body(&msg.body)?.attacker) == id => {
                    let hit = HitPacket::decode_body(&msg.body)?;
                    assert!(
                        observer.receive_hit(&mut local, hit.clone())?,
                        "replay {now} {hit:?}"
                    );
                    assert!(!observer.receive_hit(&mut local, hit)?);
                    sequence.push(HIT)
                }
                DESTROY_OBJECT if Some(DestroyObjectPacket::decode_body(&msg.body)?.0) == id => {
                    assert!(observer.receive_object(
                        11,
                        ObjectMessage::Destroy(id.unwrap()),
                        &room.collision
                    )?);
                    sequence.push(DESTROY_OBJECT);
                }
                _ => {}
            }
        }
    }
    assert!(jumps > 1);
    let mut expected = [SET_STATE, HIT].repeat(jumps);
    expected.push(DESTROY_OBJECT);
    assert_eq!(sequence, expected);
    assert!(
        observer.apcs[0]
            .player
            .objects
            .instances
            .iter()
            .all(|o| o.dead)
    );
    Ok(())
}

/// 15603 原 AIC 声明 90 为第四个快捷键。手动触发该槽，仅验证控制席和观察席，不替换 AI 判断。
#[test]
fn witch_powder_ghoul_shortcut() -> Result<()> {
    use crate::{ai_character::Scripts, character::equipment::EquipmentRules};
    let (a, room, _, party) = placement_fixture(7101, 0, 60)?;
    let scripts = Arc::new(Scripts::load(
        &a,
        &dnf_pvf::monster::ai::OperatingValues::load(&a)?,
        "aicharacter/_weresist/magician/ghoul/body.aic",
        0,
    )?);
    let equipment = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let mut apcs = Vec::new();
    for local in [11, 22] {
        let mut apc = Apc::from_scripts(
            &a,
            &equipment,
            &rules,
            scripts.clone(),
            MapMonster {
                prefix: 0,
                list_index: 0,
                monster_unique_id: 30000,
                monster_index: 15603,
                monster_level: scripts.character.profile.identity.level,
                monster_type: 5,
                is_box_monster: 0,
                box_index: 0,
            },
            [420, 230, 0],
            100,
            0,
        )?;
        apc.control(party.members[0].unwrap(), local);
        assert_eq!(apc.player.runtime.skill_input.entries[3], Some(90));
        assert_eq!(apc.player.runtime.skills.skills[&90].level, 15);
        apc.player
            .update(0, &Default::default(), Some(&room.collision))?;
        apcs.push(apc);
    }
    let [local, remote] = apcs.as_mut_slice() else {
        unreachable!()
    };
    let (p, q) = (&mut local.player, &mut remote.player);
    let mut input = crate::input::BindingInputContext::default();
    let key = p.skill_environment.bindings.shortcuts[3];
    for now in (10..=1600).step_by(10) {
        input.primary.set_key(key, now <= 50);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut input, &mut p.runtime, true);
        p.update(now, &held, Some(&room.collision))?;
        q.update(now, &Default::default(), Some(&room.collision))?;
        if let Some(req) = p.runtime.pending_request().cloned() {
            q.receive_state(&req)?;
        }
        p.apply_local_notifications()?;
    }
    for who in [&mut *p, &mut *q] {
        assert!(
            who.runtime
                .resources
                .weapon_colors
                .iter()
                .any(|c| c.skill == 90)
        );
        who.receive_state(&StateRequest {
            state: CharacterState::NormalAttack,
            arguments: vec![0],
            priority: 1,
            sent: true,
        })?;
        assert!(
            who.runtime
                .resources
                .motions
                .attack
                .active_status
                .iter()
                .any(|s| s.status == 2)
        );
    }
    assert_eq!(
        serde_json::to_value(&p.runtime.resources.motions.attack)?,
        serde_json::to_value(&q.runtime.resources.motions.attack)?
    );
    Ok(())
}

/// 从真实快捷键进入粉末，按下时消耗 MP，正常离开 14 后改变两端普攻。中断同一准备不挂接。
#[test]
fn witch_powder_player_peer() -> Result<()> {
    let (a, _, _, _) = placement_fixture(7101, 0, 60)?;
    for id in [89u8, 90] {
        for (weapon, interrupted) in (0..5).map(|w| (w, false)).chain([(4, true)]) {
            let mut players = Vec::new();
            for remote in [false, true] {
                let mut p = PlayerCharacter::load_job(&a, 3, [420., 230., 0.], weapon, 0, 60, 4)?;
                p.runtime.network_identity = Some([0x111, 22]);
                p.skill_environment.network_identity = p.runtime.network_identity;
                p.runtime.controlling = !remote;
                p.objects.install_scene([0x111, 22], remote, [].into());
                p.install_skills(&a, &[[id, 5], [85, 1], [87, 1], [91, 1]])?;
                let input = &mut p.runtime.skill_input;
                let n = input
                    .entries
                    .iter()
                    .position(|v| *v == Some(i32::from(id)))
                    .context("missing powder")?;
                input.entries.swap(0, n);
                p.update(0, &Default::default(), None)?;
                players.push(p);
            }
            let [p, q] = players.as_mut_slice() else {
                unreachable!()
            };
            let before = p.usage.mp.value;
            let mut input = crate::input::BindingInputContext::default();
            for t in (10..=1600).step_by(10) {
                input
                    .primary
                    .set_key(p.skill_environment.bindings.shortcuts[0], t == 10);
                let held = p
                    .skill_environment
                    .bindings
                    .sample(&mut input, &mut p.runtime, true);
                p.update(t, &held, None)?;
                q.update(t, &Default::default(), None)?;
                if let Some(req) = p.runtime.pending_request().cloned() {
                    q.receive_state(&req)?;
                }
                p.apply_local_notifications()?;
                if t == 10 {
                    assert_eq!(p.runtime.action.state, CharacterState::Buff);
                    assert!(p.usage.mp.value < before);
                    assert!(p.runtime.resources.weapon_colors.is_empty());
                    if interrupted {
                        for who in [&mut *p, &mut *q] {
                            who.receive_state(&StateRequest {
                                state: CharacterState::NormalAttack,
                                arguments: vec![0],
                                priority: 1,
                                sent: true,
                            })?;
                        }
                        break;
                    }
                }
            }
            for who in [&mut *p, &mut *q] {
                if !interrupted {
                    who.receive_state(&StateRequest {
                        state: CharacterState::NormalAttack,
                        arguments: vec![0],
                        priority: 1,
                        sent: true,
                    })?;
                }
                let r = &who.runtime;
                let a = &r.resources.motions.attack;
                let kind = i32::from(id) - 88;
                assert_eq!(
                    r.resources
                        .weapon_colors
                        .iter()
                        .any(|c| c.skill == i32::from(id)),
                    !interrupted
                );
                assert_eq!(
                    a.active_status.iter().any(|s| s.status == kind),
                    !interrupted && weapon == 4
                );
                if !interrupted && weapon == 4 {
                    assert!(a.elemental_properties.contains(&kind));
                    assert_eq!(a.attack_type, 1);
                }
            }
            assert_eq!(
                serde_json::to_value(&p.runtime.resources.motions.attack)?,
                serde_json::to_value(&q.runtime.resources.motions.attack)?
            );
        }
    }
    Ok(())
}

/// 矛到扫把都通过真实绑定准备 100，验证第一次扣 MP、冷却和释放的 23043 载荷。
#[test]
fn witch_enhanced_keyboard() -> Result<()> {
    let (a, _, _, _) = placement_fixture(7101, 0, 60)?;
    for weapon in 0..5 {
        let mut p = PlayerCharacter::load_job(&a, 3, [420., 230., 0.], weapon, 0, 60, 4)?;
        p.runtime.network_identity = Some([0x111, 22]);
        p.skill_environment.network_identity = p.runtime.network_identity;
        p.objects.install_scene([0x111, 22], false, [].into());
        p.install_skills(&a, &[[11, 5], [86, 1], [100, 1]])?;
        let slots = &mut p.runtime.skill_input.entries;
        let i = slots
            .iter()
            .position(|v| *v == Some(100))
            .context("missing missile")?;
        slots.swap(0, i);
        p.update(0, &Default::default(), None)?;
        let mut input = crate::input::BindingInputContext::default();
        let before = p.usage.mp.value;
        let cost =
            p.runtime.skills.skills[&100].mp_cost(-1, Some(&mut p.skill_environment.owner()))?;
        let mut published = vec![];
        for now in (10..=1400).step_by(10) {
            input
                .primary
                .set_key(p.skill_environment.bindings.shortcuts[0], now == 10);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut input, &mut p.runtime, true);
            p.update(now, &held, None)?;
            p.apply_local_notifications()?;
            if now == 10 {
                assert_eq!(p.runtime.casting.context("missile cast")?.skill, 100);
                assert_eq!(before - p.usage.mp.value, cost);
            }
            p.objects.publish_creations(1, &mut published)?;
        }
        assert!(p.runtime.skills.skills[&100].is_in_cool_time(1400));
        assert_eq!(published.len(), 1);
        let (obj, data) = StationaryObjectPacket::<0>::decode_stationary_data(&published[0].body)?;
        assert_eq!(obj.index, 23043);
        assert_eq!(data.len(), if obj.parameter == 2 { 52 } else { 39 });
    }
    Ok(())
}

/// 只给定界内的原 92B830 抽签种子，其余通过 100 号原入口、技能等级和友好度计算。
fn missile_mage(a: &Archive, remote: bool, right: bool, grade: i32) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 3, [420., 230., 0.], 4, 0, 60, 4)?;
    let owner = [0x111, 22];
    p.runtime.network_identity = Some(owner);
    p.skill_environment.network_identity = Some(owner);
    p.runtime.controlling = !remote;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.objects.install_scene(owner, remote, [].into());
    p.install_skills(a, &[[11, 5], [86, 1], [100, 1]])?;
    p.runtime.damage.clock = || 0;
    p.runtime.attributes.weapon_attack[1].base = 100;
    p.refresh_attributes()?;
    for arguments in [vec![0, 0, 100, 400, 600, 0, 4, 4], vec![1]] {
        p.runtime.damage.random.borrow_mut().seed = (0..)
            .find(|&seed| {
                crate::random::room_random(seed, 0, 1000) == [990, 500, 50][grade as usize]
            })
            .unwrap();
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(p)
}

/// 68D840 在直接接触入队后移除最后一个目标。不能等待一个已经没有接收者的 13。
#[test]
fn witch_enhanced_departure() -> Result<()> {
    let (a, _, mut b, _) = placement_fixture(7101, 0, 60)?;
    let mut p = missile_mage(&a, false, true, 1)?;
    let m = &mut b.monsters[0];
    m.position = [560., 230., 0.];
    m.animation.advance(0)?;
    b.install_native_targets(&mut p, &[])?;
    let mut queued = false;
    for now in (10..=3000).step_by(220) {
        p.update(now, &Default::default(), None)?;
        if p.objects
            .instances
            .first()
            .is_some_and(|o| o.native_contact_targets().next().is_some())
        {
            b.monsters.clear();
            b.install_native_targets(&mut p, &[])?;
            queued = true;
        }
    }
    assert!(queued);
    assert!(p.objects.instances.iter().all(|o| o.dead));
    Ok(())
}

/// 第二席释放。第一席以实际 05 验收 13 并结算，然后第二席回放 14。两目标每跳轮换并独立重置命中历史。
#[test]
fn witch_enhanced_player_chain() -> Result<()> {
    let (a, mut room, _, party) = placement_fixture(7101, 0, 60)?;
    let MapInfo::Create(info) = &mut room.start.info else {
        unreachable!()
    };
    let mut second = info.monsters[0].clone();
    second.monster_unique_id += 1;
    info.monsters.push(second);
    let maps = MapCatalog::load(&a)?;
    let observer = actor(&a, 11, [100, 230, 0])?;
    for grade in 0..=2 {
        for (right, step) in [(false, 10), (true, 10), (true, 220)] {
            let mut owner = Battle::load(&a, &maps, &room, false, 0)?;
            let mut remote = Battle::load(&a, &maps, &room, false, 0)?;
            let mut p = missile_mage(&a, false, right, grade)?;
            let mut q = missile_mage(&a, true, right, grade)?;
            for (b, who, actor) in [(&mut owner, &mut p, 22), (&mut remote, &mut q, 11)] {
                b.install_control(actor, Some(party), 0);
                b.apcs.clear();
                for (i, m) in b.monsters.iter_mut().enumerate() {
                    m.position = [
                        420. + if right { 1. } else { -1. } * (140. + i as f32 * 110.),
                        230.,
                        0.,
                    ];
                    m.set_master(Some(11), 0);
                    m.animation.advance(0)?;
                    m.next_think = i32::MAX;
                }
                b.install_native_targets(who, &[])?;
            }
            let mut messages = vec![];
            p.objects.publish_creations(1, &mut messages)?;
            let body = &messages[0].body;
            let (packet, data) = StationaryObjectPacket::<0>::decode_stationary_data(body)?;
            assert_eq!((packet.index, packet.parameter), (23043, grade));
            let count = [4, 7, 10][grade as usize];
            assert_eq!(data[6] as usize, count);
            assert_eq!(data.len(), if grade == 2 { 52 } else { 39 });
            let word = |i: usize| i32::from(u16::from_le_bytes(data[i..i + 2].try_into().unwrap()));
            assert_eq!(word(13), 330);
            let fixed = i32::from_le_bytes(data[2..6].try_into()?);
            assert!(q.receive_mage_stationary_body(body, 1, 0)?);
            let mut states = vec![];
            let mut hits = vec![];
            let mut damage = vec![];
            for now in (10..=8500).step_by(step) {
                for who in [&mut p, &mut q] {
                    who.update(now, &Default::default(), None)?;
                }
                for msg in p.objects.take_messages() {
                    if msg.opcode != SET_STATE {
                        continue;
                    }
                    let state = SetStatePacket::decode_body(&msg.body)?;
                    assert_eq!(state.state, 3);
                    assert_eq!(state.arguments.len(), 4);
                    let id = owner.monsters[states.len() % 2].identity();
                    assert_eq!(
                        state.arguments[3] as u32,
                        u32::from(id[0]) << 16 | u32::from(id[1])
                    );
                    assert!(!q.receive_object(
                        ObjectMessage::State(state.clone()),
                        0,
                        &room.collision,
                        &mut None
                    )?);
                    assert!(q.receive_object(
                        ObjectMessage::State(state),
                        1,
                        &room.collision,
                        &mut None
                    )?);
                    let rate = word(19 + states.len() * 2);
                    let percent = word(0) * rate / 100;
                    for player in [&p, &q] {
                        let atk = player.objects.instances[0].attack.as_ref().unwrap();
                        assert_eq!(
                            (atk.damage_bonus, atk.damage),
                            (percent - 100, (fixed * rate / percent) as f32)
                        );
                    }
                    states.push(id);
                }
                for m in &mut owner.monsters {
                    let mut frame = PartyFrame {
                        map_targets: &[],
                        controller: false,
                        others: &[&observer],
                        before: &[],
                        after: &[],
                        seat: 1,
                        winds: &mut owner.winds,
                        summons: &mut owner.summons,
                        monster_hit: None,
                        player_object_count: 1,
                        projectile_count: 0,
                        target_hit: &mut owner.target_hit,
                        equipment_hits: &mut owner.equipment_hits,
                        hits: &mut owner.hits,
                        score: &mut owner.score,
                    };
                    m.attacked_by(
                        &mut p,
                        &owner.rules,
                        now,
                        &mut owner.effects,
                        &mut frame,
                        Some(0),
                    )?;
                }
                for hit in std::mem::take(&mut owner.hits) {
                    let hit = HitPacket::decode_body(&hit.encode_body())?;
                    assert_eq!(hit.attacker, packet.identity);
                    assert_eq!(hit.target, states[hits.len()]);
                    assert!(remote.receive_hit(&mut q, hit.clone())?);
                    assert!(!remote.receive_hit(&mut q, hit.clone())?);
                    hits.push(hit.target);
                    let index = (hits.len() - 1) % 2;
                    for report in remote.monsters[index].take_damage_reports() {
                        let report = HpDamagePacket::decode_body(&report.message().body)?;
                        assert!(owner.receive_damage(11, report, &room.collision)?);
                        assert_eq!(owner.monsters[index].hp, remote.monsters[index].hp);
                        damage.push(report.applied);
                    }
                }
                let mut removed = vec![];
                p.objects.publish_removals(&mut removed)?;
                if let Some(msg) = removed.first() {
                    assert_eq!(msg.opcode, DESTROY_OBJECT);
                    q.objects
                        .receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?;
                    break;
                }
            }
            assert_eq!(
                states.len(),
                count,
                "grade {grade} {states:?} {hits:?} {damage:?}"
            );
            assert_eq!(hits, states);
            assert!(
                damage.len() >= 2 && damage.iter().all(|&v| v > 0),
                "{damage:?}"
            );
            assert!(q.objects.instances.iter().all(|o| o.dead));
        }
    }
    Ok(())
}
