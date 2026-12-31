//! Citris-60 原脚本与隔离 x86 开始，覆盖真实职业入口、装备链、物件发布和受体更新。
use super::*;
use crate::{
    character::{StateRequest, equipment::EquipmentRules, input::LogicalKey},
    input::BindingInputContext,
    jobs::{player::PlayerCharacter, priest::CNPriest},
    skill::{SkillDataSource, SkillModification},
};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, ObjectMessage, SET_STATE,
    SetStatePacket,
};
use dnf_pvf::{character::Document, equipment::Catalog, parameter::EtcParameterDocument};
const OWNER: [u16; 2] = [0x111, 11];

/// 对照内容只由 tests/test_priest_awakening.py 读取本地 PE32 与 PVF 产生。
fn evidence() -> Result<serde_json::Value> {
    Ok(serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/priest-awakening.json"
    )))?)
}

/// 与运行时相同的归档。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 装备选择、技能栏和物件注册均使用真实角色入口。
fn actor(a: &Archive, local: bool, weapon: usize, skills: &[[u8; 2]]) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 4, [400., 230., 0.], weapon, 0, 60, 1)?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = local;
    p.runtime.physics.locally_controlled = local;
    p.objects.install_scene(OWNER, !local, [].into());
    p.install_skills(a, skills)?;
    p.runtime.resources.facing = MovementDirection::Right;
    if p.runtime.skills.skills.contains_key(&SKILL) {
        p.runtime.skill_input.entries[0] = Some(SKILL);
    }
    let native = evidence()?;
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 73,
            id: native["items"][0].as_i64().unwrap() as _,
            additional: native["items"][1].as_i64().unwrap() as _,
            ..Default::default()
        });
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 读取指定技能进入阶段一时的原始 15h 参数。
fn packet(p: &mut PlayerCharacter) -> Result<StationaryObjectPacket<26>> {
    p.crusader_awakening
        .as_ref()
        .unwrap()
        .cast
        .as_ref()
        .unwrap()
        .packet(&p.runtime, &mut p.skill_environment.modifier)
}

/// 校验技能等级两端、EQU、附加状态、换装、插地离手和默认武器，固定攻击值经过实际决斗场换算。
#[test]
fn priest_awakening_effective_tables() -> Result<()> {
    let a = archive()?;
    let data = evidence()?;
    let (_, doc) = Document::for_job(&a, 4)?;
    let empty = EquipmentRules::load(&a)?.collect(&a, &Catalog::load_runtime(&a)?, 4, &[])?;
    let mut p = actor(&a, true, 0, &[[84, 4], [86, 2]])?;
    let table = Arc::new(
        EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?.pvp_equalization()?,
    );
    for pvp in [false, true] {
        if pvp {
            p.install_pvp_skills(&a, &table, &[])?;
        }
        let s = &p.runtime.skills.skills[&SKILL];
        if pvp {
            assert_eq!(s.start_cool_time_ms(-1), data["start"][0]);
        }
        for (rank, row) in data[if pvp { "pvp" } else { "dungeon" }]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            for i in 0..8 {
                assert_eq!(s.level_data(i as i32, rank as i32 + 1, None), row[i]);
            }
        }
        for (i, val) in data["static"].as_array().unwrap().iter().enumerate() {
            assert_eq!(s.static_data(i as i32, None), *val);
        }
        for kind in (0..5).chain([empty.weapon_index()?]) {
            p.change_weapon(&a, &doc, kind)?;
            for placed in [false, true] {
                p.runtime.resources.motions.setCarryWeapon(!placed);
                p.runtime.refresh_availability(&CNPriest)?;
                assert!(p.runtime.skills.skills[&SKILL].enabled_for_state);
                let wire = packet(&mut p)?;
                let s = &p.runtime.skills.skills[&SKILL];
                // 原 84 没有 [weapon effect type]。切换子类会换 CHR 的四列，技能本身不选择任一列。
                assert_eq!(
                    s.data.weapon_effect_type,
                    crate::skill::WeaponEffectType::None
                );
                let mut values = p.skill_environment.owner();
                values.skill_mp_multiplier = 1.;
                values.cool_time_multiplier = 1.;
                assert_eq!(s.mp_cost(-1, Some(&mut values))?, s.mp_cost(-1, None)?);
                assert_eq!(s.cool_time(-1, Some(&mut values))?, s.cool_time(-1, None)?);
                let m = &mut p.skill_environment.modifier;
                assert_eq!(s.casting_time(m), data["cast"][0]);
                assert_eq!(wire.parameter, s.fixed_damage(6, Some(m)));
                assert_eq!(wire.data[22..], s.fixed_damage(7, Some(m)).to_le_bytes());
                for i in 0..11 {
                    let raw = u16::from_le_bytes(wire.data[i * 2..i * 2 + 2].try_into()?) as i32;
                    let j = i as i32;
                    let value = if j < 5 {
                        s.static_data(j + 1, Some(m))
                    } else {
                        let base = s.level_data(j - 5, s.level, Some(m));
                        if j < 9 {
                            blessing::scale(
                                &p.runtime,
                                base,
                                2 + (j - 5) % 2,
                                s.static_data(j + 1, Some(m)),
                            )?
                        } else {
                            base
                        }
                    };
                    assert_eq!(raw, value);
                }
            }
        }
    }
    let old = packet(&mut p)?;
    let m = &mut p.skill_environment.modifier;
    let modify = |index, amount, source| SkillModification {
        job: 4,
        skill: SKILL,
        index,
        amount,
        operation: 0,
        source,
        mode: 14,
    };
    m.slots[9]
        .equipment
        .push(modify(1, 60, SkillDataSource::StaticData));
    m.slots[9]
        .appendage
        .push(modify(3, 200, SkillDataSource::LevelInfo));
    let new = packet(&mut p)?;
    assert_ne!(new.data[..2], old.data[..2]);
    assert_ne!(new.data[16..18], old.data[16..18]);
    assert_eq!(new.parameter, old.parameter);
    Ok(())
}

/// 原 5DC080…5DC2F1 对全部等级与不同 HP 的结果，包含 449F70 舍入。
#[test]
fn priest_awakening_faith_native() -> Result<()> {
    let a = archive()?;
    let p = actor(&a, true, 0, &[[86, 1]])?;
    let data = evidence()?;
    let s = &p.runtime.skills.skills[&FAITH];
    assert_eq!(s.static_data(0, None), data["faith_static"][0]);
    for sample in data["samples"].as_array().unwrap() {
        let [rank, hp, a, b, c, d]: [i32; 6] = serde_json::from_value(sample.clone())?;
        let ends = std::array::from_fn(|i| s.level_data(i as i32, rank, None) as f32);
        let rows = faith_rows(ends, hp, 100, OWNER, &AuraChanges::default(), true);
        assert_eq!(rows.map(|row| row.value as i32), [a, b, c, d]);
    }
    Ok(())
}

/// 扫描所有实际来源后同步受体画面，每帧同时核对投影与下栏行。
fn scan(
    scene: &mut AuraChanges,
    now: i32,
    points: &[AuraActor],
    players: &mut [&mut PlayerCharacter],
) -> Result<Vec<([u16; 2], ChangeStatus)>> {
    scene.begin(points);
    for p in players.iter() {
        scene.character(p.runtime.network_identity.unwrap(), &p.runtime);
    }
    for p in players.iter_mut() {
        let point = *points
            .iter()
            .find(|a| Some(a.identity) == p.runtime.network_identity)
            .unwrap();
        scene.source(&p.runtime, p.skill_environment.modifier.mode);
        p.advance_skill_auras(now, point, points, scene);
        p.objects.scan_object_auras(now, point.team, points, scene);
    }
    let mut rows = Vec::new();
    scene.append_to(&mut rows);
    let templates = players
        .iter()
        .find_map(|p| p.crusader_awakening.as_ref()?.templates.clone());
    for p in players {
        p.sync_awakening_auras(scene, now, templates.as_ref());
        p.advance_awakening_auras(now)?;
        let id = p.runtime.network_identity;
        assert_eq!(
            scene.status_changes(id, now).count(),
            rows.iter().filter(|r| Some(r.0) == id).count()
        );
    }
    Ok(rows)
}

/// 同队、敌队、范围边界、相同技能强弱竞争、HP 时钟、来源死亡和跨房清理。
#[test]
fn priest_awakening_faith_members() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, true, 0, &[[86, 1]])?;
    let mut strong = actor(&a, false, 4, &[[86, 2]])?;
    let mut friend = actor(&a, false, 1, &[])?;
    let mut enemy = actor(&a, false, 2, &[])?;
    let mut points = [11, 12, 13, 14].map(|id| AuraActor {
        identity: [0x111, id],
        position: p.runtime.position(),
        team: u16::from(id == 14),
        excluded: false,
    });
    for (actor, point) in [&mut p, &mut strong, &mut friend, &mut enemy]
        .into_iter()
        .zip(&points)
    {
        actor.runtime.network_identity = Some(point.identity);
        actor.runtime.hp.value = actor.runtime.attributes.integer("[hp max]")?;
    }
    let mut scene = AuraChanges::default();
    let radius = p.runtime.skills.skills[&FAITH].static_data(0, None) / 2;
    points[2].position[0] += radius;
    let rows = scan(
        &mut scene,
        0,
        &points,
        &mut [&mut p, &mut strong, &mut friend, &mut enemy],
    )?;
    assert_eq!(rows.len(), 12);
    assert_eq!(strong.awakening_visuals(false).count(), 1);
    assert_eq!(strong.awakening_visuals(true).count(), 0);
    assert_eq!(friend.awakening_visuals(false).count(), 1);
    assert_eq!(friend.awakening_visuals(true).count(), 1);
    assert_eq!(enemy.awakening_visuals(false).count(), 0);
    assert_eq!(
        scene
            .installed_source(points[2].identity, FAITH_GROUP)
            .unwrap()
            .actor,
        points[1].identity
    );
    let best = rows[0].1.value;
    strong.runtime.hp.value = 1;
    for (t, outside, count) in [(249, 1, 12), (250, 1, 8), (500, 0, 12), (750, 0, 12)] {
        points[2].position[0] = points[0].position[0] + radius + outside;
        let rows = scan(
            &mut scene,
            t,
            &points,
            &mut [&mut p, &mut strong, &mut friend, &mut enemy],
        )?;
        assert_eq!(rows.len(), count, "t={t}");
        if t < 500 {
            assert_eq!(rows[0].1.value, best);
        }
        if t == 500 {
            assert!(rows[0].1.value < best);
        }
        if t == 750 {
            assert_eq!(
                scene
                    .installed_source(points[2].identity, FAITH_GROUP)
                    .unwrap()
                    .actor,
                OWNER
            );
        }
    }
    p.runtime.hp.dead = true;
    strong.runtime.hp.dead = true;
    assert!(
        scan(
            &mut scene,
            1000,
            &points,
            &mut [&mut p, &mut strong, &mut friend, &mut enemy]
        )?
        .is_empty()
    );
    assert_eq!(friend.awakening_visuals(true).count(), 0);
    friend.leave_room_objects(1000)?;
    assert!(friend.awakening_recipient.is_none());
    Ok(())
}

/// 快捷栏按住和方向指令走相同的公共输入设备。每步只消费一次本地通知。
fn step(
    p: &mut PlayerCharacter,
    input: &mut BindingInputContext,
    t: i32,
    key: Option<i32>,
) -> Result<()> {
    let b = &mut p.skill_environment.bindings;
    for k in b
        .keys
        .values()
        .map(|v| v.key)
        .chain(b.shortcuts.iter().copied())
    {
        input.primary.set_key(k, Some(k) == key);
    }
    let held = b.sample(input, &mut p.runtime, true);
    p.update(t, &held, None)
}

/// 本机输入、角色 19/05、单份 15、物件 05/17 经过两套状态机。观察席篡改与重播不额外产生对象。
#[test]
fn priest_awakening_peer_sequence() -> Result<()> {
    let a = archive()?;
    let map = crate::world::CNRDMap {
        tiles: vec![],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    for weapon in 0..5 {
        let mut p = actor(&a, true, weapon, &[[84, 1]])?;
        let mut q = actor(&a, false, weapon, &[[84, 1]])?;
        // 先前的角色移动通知允许滞后，观察端不能把旧站位当成物件发布点。
        q.runtime.physics.axes[0].position += 23.;
        let right = weapon % 2 == 0;
        for v in [&mut p, &mut q] {
            v.runtime.resources.facing = if right {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            v.particles.quality = weapon % 3;
        }
        let mut friend = actor(&a, false, 1, &[])?;
        friend.runtime.network_identity = Some([0x111, 12]);
        let mut scene = AuraChanges::default();
        let mut input = BindingInputContext::default();
        let b = &p.skill_environment.bindings;
        let key = |k: LogicalKey| b.keys[&(k as i32)].key;
        let shortcut = b.shortcuts[0];
        let command = [
            key(LogicalKey::Up),
            key(LogicalKey::Up),
            key(LogicalKey::Down),
            key(LogicalKey::Down),
            key(LogicalKey::Skill),
        ];
        let mut phases = Vec::new();
        let mut changes = vec![];
        let (mut used, mut created, mut destroyed) = (0, 0, 0);
        let mut hits = vec![];
        let mut finisher = false;
        let mut tail = false;
        let mut held = false;
        let mut buff = false;
        let mut change_checked = false;
        let start_mp = p.usage.mp.value;
        let raw = packet(&mut p)?;
        let range = p.runtime.skills.skills[&SKILL].static_data(1, None) / 2;
        for now in (10..24000).step_by(10) {
            let press = if weapon == 1 && now % 40 == 10 {
                command.get((now / 40) as usize).copied()
            } else if weapon != 1 && (now == 10 || weapon == 2 && now < 2300) {
                Some(shortcut)
            } else {
                None
            };
            step(&mut p, &mut input, now, press)?;
            q.update(now, &Default::default(), None)?;
            let mut wire = vec![];
            p.apply_notifications(Some(&mut wire))?;
            for m in wire {
                let msg = ObjectMessage::decode(&m, [0; 2], OWNER, |_| None)?
                    .context("undecoded Apocalypse character notification")?;
                match &msg {
                    ObjectMessage::State(s) if s.state == 47 => phases.push(s.arguments.clone()),
                    ObjectMessage::UseSkill(s) => {
                        assert_eq!(i32::from(s.skill), SKILL);
                        used += 1;
                    }
                    _ => {}
                }
                assert!(q.receive_object(msg, 0, &map, &mut None)?);
            }
            if p.runtime.action.state == state() && p.runtime.action.first_state_argument == Some(0)
            {
                held |= p.runtime.common_skills.gauge_ms.is_some()
                    && p.effects.animations.iter().any(|e| e.path == CAST1);
            }
            let mut events = vec![];
            p.objects.publish_creations(0, &mut events)?;
            events.extend(p.objects.take_messages());
            p.objects.publish_removals(&mut events)?;
            for event in events {
                match event.opcode {
                    CREATE_PASSIVE_OBJECT => {
                        created += 1;
                        let pkt = StationaryObjectPacket::<26>::decode_body(&event.body)?;
                        assert_eq!(pkt.index, OBJECT);
                        assert_eq!(pkt.owner, Some(OWNER));
                        assert_eq!(pkt.parameter, raw.parameter);
                        assert_eq!(pkt.data, raw.data);
                        assert_eq!(pkt.direction, raw.direction);
                        assert!(!q.receive_skill_object(pkt.clone(), 1, now)?);
                        let mut bad = pkt.clone();
                        bad.data[22] ^= 1;
                        assert!(!q.receive_skill_object(bad, 0, now)?);
                        assert!(q.receive_skill_object(pkt.clone(), 0, now)?);
                        assert!(!q.receive_skill_object(pkt.clone(), 0, now)?);
                        let mut replay = pkt;
                        replay.identity[1] += 1;
                        assert!(!q.receive_skill_object(replay, 0, now)?);
                    }
                    SET_STATE => {
                        let request = SetStatePacket::decode_body(&event.body)?;
                        changes.push(request.state);
                        q.objects.receive_object_state(&request, now)?;
                    }
                    DESTROY_OBJECT => {
                        let id = DestroyObjectPacket::decode_body(&event.body)?.0;
                        q.objects.receive_destroy(id)?;
                        assert!(q.objects.instances.iter().all(|o| o.dead));
                        q.update(now + 1, &Default::default(), None)?;
                        assert!(q.objects.instances.is_empty());
                        destroyed += 1;
                    }
                    id => anyhow::bail!("unexpected Apocalypse event {id}"),
                }
            }
            let mut echoed = vec![];
            q.objects.publish_creations(0, &mut echoed)?;
            echoed.extend(q.objects.take_messages());
            q.objects.publish_removals(&mut echoed)?;
            assert!(echoed.is_empty());
            if destroyed > 0 {
                break;
            }
            let Some(o) = p.objects.instances.first_mut() else {
                continue;
            };
            let remote = &q.objects.instances[0];
            assert_eq!(o.received_state, remote.received_state);
            assert_eq!(o.peer_id, remote.peer_id);
            assert_eq!(o.position(), remote.position());
            assert_eq!(o.attack_enabled, remote.attack_enabled);
            let phase = o.received_state.unwrap();
            if phase == 4 && !change_checked {
                // 6A1707、6A171E 只改变 Change1 的后两帧，最后的零时长帧也要独立检查。
                for obj in [&*o, remote] {
                    let mut change = obj
                        .attached
                        .iter()
                        .find(|a| a.path.ends_with("apocalypse/change1.ani"))
                        .context("缺少天启之珠转暗动画")?
                        .clock
                        .clone();
                    for n in 0..4 {
                        change.setCurrentFrame(n)?;
                        assert_eq!(change.current_flip_type(), (n >= 2).then_some(3));
                    }
                }
                change_checked = true;
            }
            if phase >= 5 {
                assert_eq!(o.attack_boxes().len(), 3);
                assert_eq!(o.attack_boxes(), remote.attack_boxes());
                let damage = o.attack.as_ref().unwrap().damage;
                assert_eq!(damage, remote.attack.as_ref().unwrap().damage);
                if phase == 5 {
                    if o.history.objects.insert(123) {
                        hits.push(now);
                    }
                    assert_eq!(damage, raw.parameter as f32);
                    let mut lasers = 0;
                    for front in [false, true] {
                        o.draw_apocalypse_beams(false, front, |_, _, _, _, edge| {
                            lasers += usize::from(edge.is_some());
                            Ok(())
                        })?;
                    }
                    assert_eq!(lasers, 8);
                    o.draw_apocalypse_tails(now, |_, _| {
                        tail = true;
                        Ok(())
                    })?;
                } else {
                    if !finisher {
                        assert!(o.history.objects.is_empty());
                    }
                    finisher = true;
                    assert_eq!(
                        damage,
                        u32::from_le_bytes(raw.data[22..].try_into()?) as f32
                    );
                }
            } else {
                assert!(!o.attack_enabled);
                assert!(o.attack_boxes().is_empty());
            }
            if phase == 3 && !buff {
                assert!(
                    o.attached
                        .iter()
                        .any(|a| a.ground && a.clock.flip_type == Some(3))
                );
                let mut points = [11, 12, 13].map(|id| AuraActor {
                    identity: [0x111, id],
                    position: o.position(),
                    team: u16::from(id == 13),
                    excluded: false,
                });
                points[1].position[0] += range;
                let rows = scan(&mut scene, now, &points, &mut [&mut p, &mut friend])?;
                assert_eq!(rows.len(), 12);
                assert_eq!(
                    rows.iter().take(6).map(|(_, r)| r.kind).collect::<Vec<_>>(),
                    [0, 1, 5, 32, 10, 11]
                );
                assert_eq!(friend.awakening_visuals(true).count(), 1);
                assert_eq!(friend.awakening_visuals(false).count(), 4);
                buff = true;
            }
        }
        assert_eq!(phases, [vec![0], vec![1]], "weapon={weapon}");
        assert_eq!(changes, [3, 4, 5, 6]);
        assert_eq!((used, created, destroyed), (1, 1, 1));
        assert!(held && buff && change_checked && finisher && tail);
        assert!(hits.len() >= 2);
        let interval = p.runtime.skills.skills[&SKILL].static_data(5, None);
        assert!(
            hits.windows(2)
                .all(|pair| (pair[1] - pair[0] - interval).abs() <= 10)
        );
        assert!(p.usage.mp.value < start_mp);
        assert!(p.runtime.skills.skills[&SKILL].isInCoolTime(24000));
        assert!(p.runtime.common_skills.gauge_ms.is_none());
        q.leave_room_objects(24000)?;
        q.place_in_scene(1, 24000, [300, 300])?;
        assert!(q.objects.instances.is_empty());
    }
    Ok(())
}

/// DF389C+57C 的两个登记模式与 4BAD20 的最终像素宽度，分别覆盖施法加速、常速和减速。
#[test]
fn priest_awakening_gauge() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, true, 0, &[[84, 1]])?;
    p.receive_state(&StateRequest {
        state: state(),
        arguments: vec![0],
        priority: 1,
        sent: true,
    })?;
    let r = &mut p.runtime;
    for row in evidence()?["gauge"].as_array().unwrap() {
        let [by_rate, speed, duration, _total, elapsed, width]: [i32; 6] =
            serde_json::from_value(row.clone())?;
        r.movement.animation_rate = speed;
        r.set_skill_gauge(Some(duration), by_rate != 0);
        r.resources.now_ms = r.resources.state_started_ms + elapsed;
        assert_eq!(r.casting_gauge_width(), Some(width));
        r.set_skill_gauge(None, false);
        assert!(r.casting_gauge_width().is_none());
    }
    Ok(())
}

/// 准备段换房需解除读条和所有 Cast 层，不允许用残留阶段参数跨房补发天启之珠。
#[test]
fn priest_awakening_interrupt_and_room() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, true, 0, &[[84, 1]])?;
    let enter = |p: &mut PlayerCharacter, phase| {
        p.receive_state(&StateRequest {
            state: state(),
            arguments: vec![phase],
            priority: 1,
            sent: true,
        })
    };
    let duration = p.runtime.skills.skills[&SKILL].casting_time(&mut p.skill_environment.modifier);
    let expected = duration * 1000 / p.runtime.resources.attributes.cast_speed;
    enter(&mut p, 0)?;
    assert_eq!(p.runtime.common_skills.gauge_ms, Some(expected));
    assert!(p.runtime.common_skills.fixed_gauge);
    assert!(enter(&mut p, 0).is_err());
    assert!(enter(&mut p, 2).is_err());
    assert!(p.runtime.common_skills.gauge_ms.is_some());
    p.leave_room_objects(50)?;
    assert!(p.runtime.common_skills.gauge_ms.is_none());
    assert!(
        p.effects
            .animations
            .iter()
            .all(|e| e.path != CAST1 && e.path != CAST2)
    );
    assert!(enter(&mut p, 1).is_err());
    assert!(p.objects.instances.is_empty());
    Ok(())
}

/// 两个同等级物件争夺整组。装备改动只在交付那次读取，换房退出的来源把下一轮留给另一份。
#[test]
fn priest_awakening_overlapping_objects() -> Result<()> {
    let a = archive()?;
    let (_, doc) = Document::for_job(&a, 4)?;
    let mut p = actor(&a, true, 0, &[[84, 1]])?;
    let mut q = actor(&a, true, 1, &[[84, 1]])?;
    let mut friend = actor(&a, false, 2, &[])?;
    let mut points = [11, 12, 13].map(|id| AuraActor {
        identity: [0x111, id],
        position: p.runtime.position(),
        team: 0,
        excluded: false,
    });
    for (i, actor) in [&mut p, &mut q].into_iter().enumerate() {
        actor.runtime.network_identity = Some(points[i].identity);
        actor
            .objects
            .install_scene(points[i].identity, false, [].into());
        let request = |phase| StateRequest {
            state: state(),
            arguments: vec![phase],
            priority: 1,
            sent: true,
        };
        actor.receive_state(&request(0))?;
        actor.change_weapon(&a, &doc, i + 3)?;
        if i == 1 {
            actor.skill_environment.modifier.slots[9]
                .equipment
                .push(SkillModification {
                    job: 4,
                    skill: SKILL,
                    index: 0,
                    amount: 70,
                    operation: 0,
                    source: SkillDataSource::LevelInfo,
                    mode: 14,
                });
        }
        let expected = packet(actor)?;
        actor.receive_state(&request(1))?;
        actor.change_weapon(&a, &doc, i)?;
        actor.skill_environment.modifier.slots[9].equipment.clear();
        let mut out = Vec::new();
        actor.objects.publish_creations(i as u8, &mut out)?;
        let actual = StationaryObjectPacket::<26>::decode_body(&out[0].body)?;
        assert_eq!(actual.data, expected.data);
        assert_eq!(actual.data == packet(actor)?.data, i == 0);
        for now in (10..5000).step_by(10) {
            actor.update(now, &Default::default(), None)?;
            actor.apply_local_notifications()?;
            if actor.objects.instances[0].received_state == Some(3) {
                break;
            }
        }
        assert_eq!(actor.objects.instances[0].received_state, Some(3));
    }
    friend.runtime.network_identity = Some(points[2].identity);
    points[2].position = p.objects.instances[0].position();
    let mut scene = AuraChanges::default();
    let rows = scan(
        &mut scene,
        5000,
        &points,
        &mut [&mut p, &mut q, &mut friend],
    )?;
    assert_eq!(rows.iter().filter(|v| v.0 == points[2].identity).count(), 6);
    assert_eq!(
        scene
            .installed_source(points[2].identity, 0x49)
            .unwrap()
            .actor,
        points[1].identity
    );
    q.leave_room_objects(5050)?;
    q.place_in_scene(1, 5050, [300, 300])?;
    assert!(q.objects.instances.is_empty());
    let next = scan(
        &mut scene,
        5250,
        &points,
        &mut [&mut p, &mut q, &mut friend],
    )?;
    assert_eq!(
        scene
            .installed_source(points[2].identity, 0x49)
            .unwrap()
            .actor,
        OWNER
    );
    let first = |v: &[([u16; 2], ChangeStatus)]| {
        v.iter()
            .find(|(id, s)| *id == points[2].identity && s.kind == 0)
            .unwrap()
            .1
            .value
    };
    assert!(first(&next) < first(&rows));
    p.leave_room_objects(5300)?;
    p.place_in_scene(1, 5300, [300, 300])?;
    assert!(
        scan(
            &mut scene,
            5500,
            &points,
            &mut [&mut p, &mut q, &mut friend]
        )?
        .is_empty()
    );
    assert!(friend.awakening_recipient.is_none());
    Ok(())
}
