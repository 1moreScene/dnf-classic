//! 火焰精灵的来源临时装备使用原 LAY 的同帧命中和绘制。
use super::*;

/// 调用独立生成的原 CPU 证据，不复用 Rust 期望值生成器。
fn evidence() -> Result<serde_json::Value> {
    Ok(serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/noirpera-ador.json"
    ))?)?)
}

/// 80 组原派生分支及 960 组浮点生命边界，模式七与被冻结阶段不额外跳转。
#[test]
fn noirpera_ador_original_modes() -> Result<()> {
    use crate::dungeon::battle::ador::{low_health, transition};
    for row in evidence()?["original_ai"].as_array().unwrap() {
        let mode = row["mode"].as_i64().unwrap() as i32;
        assert_eq!(
            transition(
                mode,
                row["target"].as_bool().unwrap(),
                row["fury"].as_i64().unwrap() as i32
            )
            .unwrap_or(mode),
            row["after"].as_i64().unwrap() as i32,
            "{row}"
        );
    }
    for row in evidence()?["original_updates"].as_array().unwrap() {
        let hp = row["hp"].as_i64().unwrap() as i32;
        let maximum = row["maximum"].as_i64().unwrap() as i32;
        let request = row["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event == &serde_json::json!(["mode", 7]));
        assert_eq!(
            row["mode"] != 7 && low_health(hp, maximum),
            request,
            "{row}"
        );
    }
    Ok(())
}

/// 共享冷却只在计时完成时消费，不因原生模式来回关开攻击而提前就绪。
#[test]
fn noirpera_ador_attack_switch_keeps_cooldown() -> Result<()> {
    let mut timer = AttackTimer::Ready;
    timer.start(2000, 100);
    timer.set_enabled(false);
    assert!(!timer.ready(2000, 101));
    timer.set_enabled(true);
    assert!(!timer.ready(2000, 2100));
    assert!(timer.ready(2000, 2101));
    timer.start(2000, 2101);
    timer.set_enabled(false);
    assert!(timer.ready(2000, 4200));
    for row in evidence()?["original_cooldown"].as_array().unwrap() {
        let limit = row["limit"].as_i64().unwrap() as i32;
        let elapsed = row["elapsed"].as_i64().unwrap() as i32;
        let mut slot = if elapsed == 0 {
            AttackTimer::Disabled
        } else {
            AttackTimer::DisabledRunning(0)
        };
        assert_eq!(slot.ready(limit, elapsed), row["enabled"] == 1, "{row}");
        assert_eq!(
            matches!(slot, AttackTimer::DisabledRunning(_)),
            row["active"] == 1,
            "{row}"
        );
    }
    Ok(())
}

/// 完整原5009D0分清旧模式离开与新模式进入，实例开关与原安全整数两池写入一致。
#[test]
fn noirpera_ador_mode_attack_gates() -> Result<()> {
    let (pvf, room, battle, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let info = MapMonster {
        monster_index: 610,
        ..battle.monsters[0].info.clone()
    };
    let data = Arc::new(Template::load(
        &pvf,
        &Doc::paths(&pvf)?,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, 0),
    )?);
    for row in evidence()?["original_mode_attack_gates"]
        .as_array()
        .unwrap()
    {
        let mut m = Monster::spawn(data.clone(), info.clone(), [400, 250, 0], true, 0)?;
        m.native_ai_mode.mode = row["old"].as_i64().unwrap() as i32;
        for i in 0..2 {
            let slot = m.data.attack_slot(i).unwrap();
            m.attack_timers[slot] = AttackTimer::Ready;
            m.attack_timers[slot].set_enabled(row["initial"][i].as_bool().unwrap());
        }
        m.change_native_ai_mode(row["new"].as_i64().unwrap() as i32, 10)?;
        for i in 0..2 {
            let slot = m.data.attack_slot(i).unwrap();
            assert_eq!(
                m.attack_timers[slot].ready(0, 20),
                row["enabled"][i] == 1,
                "{row}"
            );
        }
    }
    Ok(())
}

/// 起终点相差十像素时整轴停用；经过目标后仍按当前点转向，不能替换为到点距离门。
#[test]
fn noirpera_ador_original_fixed_destination() -> Result<()> {
    use crate::dungeon::battle::ai_mode::destination_axes;
    for row in evidence()?["original_fixed_destination"]
        .as_array()
        .unwrap()
    {
        let point = |key: &str| std::array::from_fn(|i| row[key][i].as_i64().unwrap() as i32);
        let actual = destination_axes(point("origin"), point("goal"), point("here"));
        let raw: [i32; 2] = std::array::from_fn(|i| row["direction"][i].as_i64().unwrap() as i32);
        assert_eq!(
            actual,
            [
                match raw[0] {
                    0 => -1,
                    1 => 1,
                    _ => 0,
                },
                match raw[1] {
                    2 => -1,
                    3 => 1,
                    _ => 0,
                }
            ],
            "{row}"
        );
        assert_eq!(actual == [0; 2], row["mode"] == 13, "{row}");
    }
    Ok(())
}

/// 原0D立即捕获目标但不刷新500E20；0F保留原身份种类门、三攻击开关和基础倍率。
#[test]
fn noirpera_ador_original_notifications() -> Result<()> {
    let (pvf, room, battle, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let info = MapMonster {
        monster_index: 610,
        ..battle.monsters[0].info.clone()
    };
    let data = Arc::new(Template::load(
        &pvf,
        &Doc::paths(&pvf)?,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, 0),
    )?);
    for row in evidence()?["original_notifications"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["command"] != 14)
    {
        let mut m = Monster::spawn(data.clone(), info.clone(), [100, 200, 0], true, 0)?;
        m.info.monster_type = row["role"].as_u64().unwrap() as u8;
        m.native_ai_mode.mode = 4;
        m.ador.fury = row["fury"].as_i64().unwrap() as i32;
        m.ador.goal = [80, 90];
        m.sight = Some(350);
        m.control.target_time = 987;
        for i in 0..3 {
            let slot = m.data.attack_slot(i).unwrap();
            m.attack_timers[slot] = AttackTimer::Ready;
            m.attack_timers[slot].set_enabled(i == 0);
        }
        let mut target = m.instance_candidate();
        target.key = crate::action::Key::Character([0x111, 22]);
        target.position = [600, 400, 0];
        m.notify_ador(
            row["command"].as_i64().unwrap() as i32,
            row["target"].as_bool().unwrap().then_some(target),
            1234,
        )?;
        assert_eq!(
            m.ador.fury,
            row["after_fury"].as_i64().unwrap() as i32,
            "{row}"
        );
        assert_eq!(
            m.native_ai_mode.mode,
            row["mode"].as_i64().unwrap() as i32,
            "{row}"
        );
        assert_eq!(
            m.ador.goal,
            std::array::from_fn(|i| row["goal"][i].as_i64().unwrap() as i32),
            "{row}"
        );
        assert_eq!(
            m.control.target.is_some(),
            row["target_assigned"].as_bool().unwrap(),
            "{row}"
        );
        assert_eq!(m.control.target_time, 987, "直接写指针不调用公共选敌setter");
        assert!(m.sync.targets.is_empty());
        assert_eq!(
            m.sight.unwrap_or(0),
            row["sight"].as_i64().unwrap() as i32,
            "{row}"
        );
        assert_eq!(
            m.native_multipliers.get(&11).copied().unwrap_or(1.),
            row["multiplier"].as_f64().unwrap() as f32,
            "{row}"
        );
        for i in 0..3 {
            let slot = m.data.attack_slot(i).unwrap();
            assert_eq!(
                m.attack_timers[slot].ready(0, 1235),
                row["enabled"][i] == 1,
                "{row}"
            );
        }
    }
    Ok(())
}

/// 128组原接收链保留WORD读取、真正的CNAdor/IRDActiveObject转换及通知受体，控制者不符时不读正文。
#[test]
fn noirpera_ador_original_counter_receiver() -> Result<()> {
    for row in evidence()?["original_counter_receives"].as_array().unwrap() {
        let controller = row["has_controller"] == true && row["controller_word"] == 11;
        assert_eq!(row["read"], if controller { 6 } else { 1 }, "{row}");
        let valid = controller
            && row["command"] == 14
            && (0..2).all(|i| row["found"][i] == true && row["casts"][i] == true);
        assert_eq!(
            row["messages"],
            if valid {
                serde_json::json!([["0D", true, true, true, 0]])
            } else {
                serde_json::json!([])
            },
            "{row}"
        );
        assert_eq!(row["feedback"], i32::from(valid), "{row}");
        if controller && row["command"] == 14 {
            assert_eq!(
                row["types"],
                serde_json::json!(["0xfe71b0", "0xfc6874"]),
                "{row}"
            );
        }
    }
    Ok(())
}

/// 真实1Dh解码分派给正文首只Ador；500ms后只启动一次，位置在0D捕获，包头图形仍属于另一只Ador。
#[test]
fn noirpera_ador_counter_peer_and_timer() -> Result<()> {
    use dnf_protocol::peer::MonsterMessagePacket;
    let (pvf, room, mut battle, group) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let mut monsters = Vec::new();
    for (uid, position) in [(10000, [100, 200, 0]), (10001, [580, 400, 0])] {
        let info = MapMonster {
            monster_index: 610,
            monster_unique_id: uid,
            monster_type: 0,
            ..battle.monsters[0].info.clone()
        };
        let data = Arc::new(Template::load(
            &pvf,
            &Doc::paths(&pvf)?,
            &info,
            &maps.monster_tables,
            &maps.monster_resources,
            Origin::Map(room.monster_difficulty, 0),
        )?);
        let mut m = Monster::spawn(data, info, position, true, 0)?;
        m.set_master(Some(11), 0);
        monsters.push(m);
    }
    let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
    let other = &monsters[1];
    peer.monsters = vec![Monster::spawn(
        other.data.clone(),
        other.info.clone(),
        other.position(),
        true,
        0,
    )?];
    peer.install_control(11, Some(group.clone()), 0);
    peer.monsters[0].set_master(Some(22), 0);
    battle.monsters = monsters;
    battle.install_control(22, Some(group), 0);
    let mut player = actor(&pvf, 22, [600, 400, 0])?;
    let p = MonsterMessagePacket {
        object: battle.monsters[0].identity(),
        controller: 11,
        command: 0x0e,
        arguments: vec![0x211, 10001, 0x111, 22],
    };
    assert!(battle.receive_monster_message(11, &p, &room.collision, &mut player, 1000)?);
    assert_eq!(battle.monsters[0].native_ai_mode.mode, 13);
    assert_eq!(battle.monsters[1].native_ai_mode.mode, 20);
    assert!(
        battle.monsters[0].objects.effects[0]
            .path
            .ends_with("/command.ani")
    );
    assert!(
        battle.monsters[1].objects.effects[0]
            .path
            .ends_with("/commandreceive.ani")
    );
    let m = &mut battle.monsters[1];
    assert_eq!(
        m.control.target,
        Some(crate::action::Key::Character([0x111, 22]))
    );
    assert_eq!(m.ador.goal, [600, 400]);
    m.advance_native_notifications(1499)?;
    assert!(!m.attack_enabled(2));
    assert_eq!(m.ador.fury, 0);
    player.runtime.physics.axes[0].position = 900.;
    m.advance_native_notifications(1500)?;
    // 501050 转入模式 25 先离开 7，8278A0 重新开启首槽，第三槽保持开启。
    assert!(m.attack_enabled(0) && !m.attack_enabled(1) && m.attack_enabled(2));
    assert_eq!(m.ador.fury, 1);
    assert_eq!(m.native_ai_mode.mode, 25);
    assert_eq!(m.ador.goal, [600, 400]);
    assert_eq!(m.native_multipliers.get(&11), Some(&3.));
    m.advance_native_notifications(2000)?;
    assert_eq!(m.native_multipliers.get(&11), Some(&3.));
    let mut invalid = p.clone();
    invalid.arguments[2] = 0x21;
    assert!(!battle.receive_monster_message(11, &invalid, &room.collision, &mut player, 2001)?);
    invalid = p.clone();
    invalid.controller = 22;
    assert!(!battle.receive_monster_message(22, &invalid, &room.collision, &mut player, 2001)?);
    invalid = p.clone();
    invalid.arguments[1] = 65535;
    assert!(!battle.receive_monster_message(11, &invalid, &room.collision, &mut player, 2001)?);
    // 目的地是首次收到 0D 时的坐标。到达后移交控制，等 400ms 再生成原爆炸。
    battle.monsters[1].set_master(Some(22), 2002);
    battle.monsters[1].advance_ador(2002)?;
    assert_eq!(battle.monsters[1].ador.fury, 2);
    battle.dispatch_native_notifications(&mut player, true, 2401)?;
    assert!(battle.summons.created.is_empty());
    battle.dispatch_native_notifications(&mut player, true, 2402)?;
    assert_eq!(battle.summons.created.len(), 1);
    let mut shot = dnf_protocol::peer::StationaryObjectPacket::<0>::decode_body(
        &battle.summons.created[0].body,
    )?;
    assert_eq!(
        (shot.index, shot.parameter, shot.position[2]),
        (40008, 10, 50)
    );
    assert!(battle.monsters[1].act_destroyed);
    assert_eq!(peer.receive_ador_explosion(22, &shot, 2402)?, Some(true));
    shot.identity[1] += 1;
    assert_eq!(peer.receive_ador_explosion(22, &shot, 2403)?, Some(false));
    Ok(())
}

/// 36 组原接触回调与实际 +194 更新共用实例独立时钟，STUCK 同样启动，100ms 不清历史。
#[test]
fn noirpera_ador_original_contact_window() -> Result<()> {
    let (pvf, room, battle, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let info = MapMonster {
        monster_index: 610,
        ..battle.monsters[0].info.clone()
    };
    let data = Arc::new(Template::load(
        &pvf,
        &Doc::paths(&pvf)?,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, 0),
    )?);
    for row in evidence()?["original_contacts"].as_array().unwrap() {
        let mut m = Monster::spawn(data.clone(), info.clone(), [400, 250, 0], true, 0)?;
        let index = row["slot"].as_u64().unwrap() as usize;
        m.state = match row["state"].as_i64().unwrap() {
            8 => State::Attack(m.data.attack_slot(index).unwrap()),
            4 => State::Damage,
            _ => State::Waiting,
        };
        m.ador.hit_guard = row["guarded"].as_bool().unwrap();
        m.ador_contact(1000);
        let started = row["calls"]
            .as_array()
            .unwrap()
            .iter()
            .any(|call| call == "start");
        assert_eq!(m.ador.hit_since, started.then_some(1000), "{row}");
    }
    let mut m = Monster::spawn(data, info, [400, 250, 0], true, 0)?;
    for row in evidence()?["original_frenzy_drawing"].as_array().unwrap() {
        if row["layer"] != 0 || row["present"] != true {
            continue;
        }
        m.native_ai_mode.mode = row["mode"].as_i64().unwrap() as i32;
        m.last = Some(row["age"].as_i64().unwrap() as i32);
        let rgba = row["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v[0] == "color")
            .map(|v| {
                let mut rgb = (v[4].as_u64().unwrap() as u32).to_le_bytes();
                rgb[3] = (v[5].as_u64().unwrap() >> 24) as u8;
                rgb
            });
        assert_eq!(m.frenzy_color(), rgba, "{row}");
    }
    m.last = None;
    m.native_ai_mode.mode = 13;
    m.state = State::Attack(m.data.attack_slot(0).unwrap());
    m.ador_contact(0);
    m.consumed = true;
    m.advance_ador(100)?;
    assert!(m.consumed && !m.ador.hit_guard);
    m.advance_ador(101)?;
    assert!(!m.consumed && m.ador.hit_guard);
    assert_eq!(m.ador.hit_since, None);
    let sounds = m.object_audio().collect::<Vec<_>>();
    assert_eq!(
        sounds,
        [
            (16, Some("FIRESOUL_01_LOOP")),
            (-1, Some("FIRESOUL_CREATE"))
        ]
    );
    m.state = State::Waiting;
    m.advance_ador(102)?;
    assert!(!m.ador.hit_guard);
    assert!(m.object_audio().next().is_none());
    m.acknowledged = true;
    assert_eq!(m.object_audio().collect::<Vec<_>>(), [(16, None)]);
    assert!(m.object_audio().next().is_none());
    Ok(())
}

/// 原 82C2D0 不为地图出生挂 EQU；安装和再次安装、换招及空装备动作均不污染共享模板。
#[test]
fn noirpera_ador_temporary_equipment() -> Result<()> {
    let (pvf, room, battle, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    for index in [601, 610] {
        let info = MapMonster {
            monster_index: index,
            ..battle.monsters[0].info.clone()
        };
        let data = Arc::new(Template::load(
            &pvf,
            &Doc::paths(&pvf)?,
            &info,
            &maps.monster_tables,
            &maps.monster_resources,
            Origin::Map(room.monster_difficulty, 0),
        )?);
        let mut map = Monster::spawn(data.clone(), info.clone(), [400, 250, 0], true, 0)?;
        let mut summoned = Monster::spawn(data.clone(), info, [400, 250, 0], true, 0)?;
        summoned.activate_temporary_equipment(
            &pvf,
            "equipment/monster/spirit/magefireglow.equ",
            0,
        )?;
        summoned.activate_temporary_equipment(
            &pvf,
            "equipment/monster/spirit/magefireglow.equ",
            0,
        )?;
        assert_eq!(map.layers().len(), 1);
        assert_eq!(summoned.layers().len(), 2);
        assert!(summoned.layers()[1].ends_with("magefireglow/stay.ani"));
        let attack = map.data.attack_slot(0).context("ador first attack")?;
        for right in [false, true] {
            map.right = right;
            summoned.right = right;
            map.switch(State::Attack(attack), 0)?;
            summoned.switch(State::Attack(attack), 0)?;
            map.animation.seek_to_frame(1, 0)?;
            summoned.animation.seek_to_frame(1, 0)?;
            let plain = &map.animation.clip.frames[1].attack_boxes;
            let combined = &summoned.animation.clip.frames[1].attack_boxes;
            assert_eq!(plain, &vec![[0, -10, -20, 70, 20, 65]]);
            assert_eq!(combined, &vec![[0, -10, -20, 70, 20, 65]; 2]);
            assert_eq!(
                map.animation.clip.frames.len(),
                summoned.animation.clip.frames.len()
            );
            assert_eq!(summoned.layers().len(), 2);
            assert!(summoned.layers()[1].ends_with("magefireglow/attack1.ani"));
        }
        if let Some(attack) = map.data.attack_slot(2) {
            summoned.switch(State::Attack(attack), 1)?;
            assert_eq!(summoned.layers().len(), 1, "空 EQU 动作不沿用上一招附层");
        }
        summoned.switch(State::Moving, 2)?;
        assert_eq!(summoned.layers().len(), 2);
        assert!(summoned.layers()[1].ends_with("magefireglow/move.ani"));
        assert_eq!(data.idle.layers.len(), 1, "模板不能保存实例临时装备");
    }
    Ok(())
}

/// 对照原872060的目标登记、纵差和运动参数，包括同X、已选目标和队友。
#[test]
fn noirpera_braze_original_targets() -> Result<()> {
    use crate::action::{Key, Kind};
    let (_, _, battle, _) = placement_fixture(7106, 0, 58)?;
    let mut scene = Vec::new();
    for (i, (x, y, team)) in [(600, 260, 2), (500, 330, 1), (425, 235, 1), (625, 385, 1)]
        .into_iter()
        .enumerate()
    {
        let mut c = battle.monsters[0].instance_candidate();
        let id = [0x111, 11 + i as u16];
        c.kind = Kind::Character(0);
        c.key = Key::Character(id);
        c.network = Some(id);
        c.position = [x, y, 0];
        c.team = Some(team);
        scene.push(c);
    }
    for row in evidence()?["original_fireball_targets"].as_array().unwrap() {
        let mut previous = row["previous"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| [0x111, 11 + i.as_u64().unwrap() as u16])
            .collect::<Vec<_>>();
        let old = previous.len();
        let delta = crate::dungeon::battle::braze::fireball_delta(
            &scene[..row["count"].as_u64().unwrap() as usize],
            &mut previous,
            2,
            [500, 300, 0],
            row["right"].as_bool().unwrap(),
        );
        let calls = row["events"].as_array().unwrap();
        assert_eq!(previous.len() - old, calls.len() - 1, "{row}");
        if calls.len() == 2 {
            assert_eq!(previous[old], [0x111, calls[0][2].as_u64().unwrap() as u16]);
        }
        let shot = calls.last().unwrap();
        assert_eq!(shot[2], delta as u32, "{row}");
        assert_eq!(
            shot[3],
            serde_json::json!([1, (delta * 3) as u32, (delta * 3) as u32])
        );
    }
    Ok(())
}

/// 原攻击帧经普通战斗主循环发射，15h接收复算PTL，受击对象保留唯一计时并在到期回送1D。
#[test]
fn noirpera_braze_fireball_peer() -> Result<()> {
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, MONSTER_MESSAGE, MonsterMessagePacket, ParticleMovement,
        PassiveObjectPacket,
    };
    let (pvf, mut room, mut host, group) = placement_fixture(7106, 0, 58)?;
    let (_, _, mut peer, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    room.collision.passive_objects.clear();
    room.collision.virtual_movable_area = vec![[0, 0, 2000, 1000]];
    let mut monsters = Vec::new();
    for (uid, index, point) in [(10000, 1050, [500, 300, 0]), (10001, 610, [100, 300, 0])] {
        let info = MapMonster {
            monster_index: index,
            monster_unique_id: uid,
            monster_type: 0,
            ..host.monsters[0].info.clone()
        };
        let data = Arc::new(Template::load(
            &pvf,
            &Doc::paths(&pvf)?,
            &info,
            &maps.monster_tables,
            &maps.monster_resources,
            Origin::Map(room.monster_difficulty, 0),
        )?);
        monsters.push((data, info, point));
    }
    for (b, owner) in [(&mut host, 11), (&mut peer, 22)] {
        b.monsters = monsters
            .iter()
            .map(|(d, i, p)| Monster::spawn(d.clone(), i.clone(), *p, true, 0))
            .collect::<Result<_>>()?;
        b.install_control(owner, Some(group.clone()), 0);
        for m in &mut b.monsters {
            m.set_master(Some(11), 0);
            m.next_attack = i32::MAX;
        }
    }
    let mut player = actor(&pvf, 11, [670, 310, 0])?;
    let mut remote = actor(&pvf, 22, [1800, 800, 0])?;
    remote.runtime.controlling = false;
    player.update(0, &Default::default(), Some(&room.collision))?;
    remote.update(0, &Default::default(), Some(&room.collision))?;
    let m = &mut host.monsters[0];
    m.right = true;
    m.switch(
        State::Attack(m.data.attack_slot(3).context("braze fireball slot")?),
        0,
    )?;
    m.animation.seek_to_frame(2, 0)?;
    m.animation.advance(0)?;
    let mut shots = 0;
    let mut start = None;
    let mut command = None;
    for now in (0..=6900).step_by(10) {
        if now > 0 {
            player.update(now, &Default::default(), Some(&room.collision))?;
        }
        for m in &mut host.monsters {
            m.next_attack = i32::MAX;
        }
        host.update(&mut player, &room.collision, now, &[&remote])?;
        for (id, n) in host.take_counter_balloons() {
            assert_eq!(id, [0x111, 11]);
            let first = *start.get_or_insert(now);
            assert_eq!(n, (5000 - (now - first)).max(1) / 1000);
        }
        let mut packets = Vec::new();
        host.collect_peer([0x111, 11], [0; 2], now, &mut packets)?;
        for msg in packets {
            if msg.opcode == CREATE_PASSIVE_OBJECT
                && let Ok(p) = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)
                && p.index == 30502
            {
                shots += 1;
                if shots == 1 {
                    assert_eq!(p.motion.position, [560, 300, 110]);
                    assert_eq!(p.parameter, 10);
                    assert_eq!(p.motion.first[1], [30, 30]);
                    assert!(
                        host.monsters[0]
                            .objects
                            .effects
                            .iter()
                            .any(|e| e.path.ends_with("ef_fireballcasting.ani"))
                    );
                }
                let mut bad = p.clone();
                bad.motion.first[1][0] += 1;
                assert_eq!(peer.receive_braze_fireball(11, &bad, now)?, Some(false));
                assert_eq!(peer.receive_braze_fireball(11, &p, now)?, Some(true));
                assert_eq!(peer.receive_braze_fireball(11, &p, now)?, Some(false));
            } else if msg.opcode == MONSTER_MESSAGE {
                let p = MonsterMessagePacket::decode_body(&msg.body)?;
                if p.command == 0xe {
                    assert!(command.replace(now).is_none());
                    assert_eq!(p.arguments, vec![0x211, 10001, 0x111, 11]);
                    assert_eq!(host.monsters[1].master(), Some(11));
                    assert_eq!(host.monsters[1].native_ai_mode.mode, 20);
                }
            }
        }
        if command.is_some() {
            break;
        }
    }
    assert!(shots > 0);
    let first = start.context("fireball never hit player")?;
    assert_eq!(command, Some(first + 5000));
    Ok(())
}

/// 走实际预警、运动、落地、地火和八次 16；末次召唤后石块仍可受击，破坏另发一次爆炸。
#[test]
fn noirpera_braze_meteor_peer() -> Result<()> {
    use crate::action::Key;
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, SUMMON_MONSTER, StationaryObjectPacket, SummonPacket, WarningChild,
    };
    let (pvf, mut room, mut host, group) = placement_fixture(7106, 0, 58)?;
    let (_, _, mut peer, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    room.collision.passive_objects.clear();
    room.collision.virtual_movable_area = vec![[0, 0, 2000, 1000]];
    let info = MapMonster {
        monster_index: 1050,
        monster_type: 0,
        ..host.monsters[0].info.clone()
    };
    let data = Arc::new(Template::load(
        &pvf,
        &Doc::paths(&pvf)?,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, 0),
    )?);
    for (b, owner) in [(&mut host, 11), (&mut peer, 22)] {
        b.monsters = vec![Monster::spawn(
            data.clone(),
            info.clone(),
            [500, 300, 0],
            true,
            0,
        )?];
        b.install_control(owner, Some(group.clone()), 0);
        b.monsters[0].set_master(Some(11), 0);
    }
    let mut player = actor(&pvf, 11, [730, 310, 0])?;
    let remote = actor(&pvf, 22, [1800, 800, 0])?;
    player.runtime.hit_enabled = false;
    let m = &mut host.monsters[0];
    m.switch(
        State::Attack(m.data.attack_slot(2).context("missing meteor")?),
        0,
    )?;
    m.control.target = Some(Key::Character([0x111, 11]));
    m.animation.seek_to_frame(2, 0)?;
    m.animation.advance(0)?;
    let mut scene = crate::particle_scene::ParticleScene::default();
    let mut ids = Vec::new();
    let mut summons = Vec::new();
    let mut generator = None;
    let mut broken = false;
    for now in (0..=22500).step_by(20) {
        for m in &mut host.monsters {
            m.next_attack = i32::MAX;
        }
        host.update(&mut player, &room.collision, now, &[&remote])?;
        host.resolve_monster_summons(&pvf, &room.collision, &mut player, &mut scene, now)?;
        let mut packets = Vec::new();
        host.collect_peer([0x111, 11], [0; 2], now, &mut packets)?;
        for msg in packets {
            if msg.opcode == CREATE_PASSIVE_OBJECT {
                if let Ok(p) = StationaryObjectPacket::<127>::decode_body(&msg.body) {
                    assert_eq!(p.index, 48012);
                    assert!(peer.receive_monster_creation(
                        11,
                        p.owner.unwrap(),
                        p.identity,
                        &msg,
                        now,
                        &player.objects
                    )?);
                    ids.push(p.index);
                } else if let Ok(WarningChild::Moving(p)) = WarningChild::decode(&msg.body) {
                    assert_eq!(p.index, 30500);
                    ids.push(p.index);
                    assert!(peer.receive_monster_warning_child(
                        11,
                        &WarningChild::Moving(p),
                        now
                    )?);
                } else if let Ok(p) = StationaryObjectPacket::<0>::decode_body(&msg.body) {
                    assert!(
                        peer.receive_native_child(&pvf, 11, &p, now)?,
                        "{ids:?} {p:?}"
                    );
                    assert!(!peer.receive_native_child(&pvf, 11, &p, now)?);
                    ids.push(p.index);
                    if p.index == 30503 {
                        generator = Some(p.identity);
                    }
                } else {
                    anyhow::bail!("unexpected 15 after {ids:?} at {now}")
                }
            } else if msg.opcode == dnf_protocol::peer::DESTROY_OBJECT && msg.body.len() == 4 {
                let destroy =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |_| None)?.context("17")?;
                assert!(
                    peer.receive_object(11, destroy, &room.collision)?,
                    "{ids:?} {msg:?}"
                );
            } else if msg.opcode == SUMMON_MONSTER {
                let packet = SummonPacket::decode_body(&msg.body)?;
                assert_eq!(Some(packet.source), generator);
                assert_eq!(
                    (packet.monsters[0].index, packet.monsters[0].level),
                    (610, 20)
                );
                let mut wrong = packet.clone();
                wrong.monsters[0].position[0] += 1;
                assert!(!peer.receive_summon(&pvf, &room.collision, &player, wrong, now)?);
                assert!(peer.receive_summon(
                    &pvf,
                    &room.collision,
                    &player,
                    packet.clone(),
                    now
                )?);
                assert!(!peer.receive_summon(&pvf, &room.collision, &player, packet, now)?);
                summons.push(now);
            }
        }
        if !broken && summons.first().is_some_and(|first| now - first >= 16000) {
            let obj = host.monsters[0]
                .objects
                .instances
                .iter_mut()
                .find(|o| Some(o.local_identity()) == generator)
                .context("generator lost")?;
            assert_eq!(obj.hp, Some(3500));
            obj.damage_contact(
                Some(Key::Character([0x111, 11])),
                3500,
                true,
                obj.position(),
                false,
                now,
            )?;
            assert_eq!(obj.hp, Some(0));
            broken = true;
        }
        if ids.last() == Some(&30506) {
            break;
        }
    }
    assert_eq!(
        ids.get(0..3),
        Some([48012, 30500, 30501].as_slice()),
        "{ids:?}"
    );
    assert!(
        (2..=5).contains(&ids.iter().filter(|&&i| i == 40003).count()),
        "{ids:?}"
    );
    assert_eq!(ids.last(), Some(&30506), "{ids:?} {summons:?}");
    assert_eq!(summons.len(), 8);
    assert!(
        summons.windows(2).all(|w| w[1] - w[0] == 2000),
        "{summons:?}"
    );
    Ok(())
}

/// 946C70→6C1FD0 保留控制、登记、编号和严格大于一秒的门，原始比较不扩展到构造器别名。
#[test]
fn noirpera_braze_original_revenge() -> Result<()> {
    for row in evidence()?["original_revenge"].as_array().unwrap() {
        let mut a = crate::action::appendage::Appendages::default();
        let now = row["elapsed"].as_i64().unwrap() as i32;
        a.revenge.attach(0);
        if now >= 2000 {
            a.revenge
                .record(1000, true, [0x111, 11], [0x211, 99], 1, [0; 3], 0);
        }
        let fired = row["controller"] == 1
            && row["active"] == 1
            && a.revenge.eligible(
                now,
                row["index"].as_u64().unwrap() as u16,
                row["stuck"] == 1,
            );
        let events = row["events"].as_array().unwrap();
        assert_eq!(fired, events.iter().any(|e| e[0] == "stationary"), "{row}");
        if fired {
            a.revenge
                .record(now, true, [0x111, 11], [0x211, 99], 123, [371, 278, 14], 81);
            let p = a.take_revenge().unwrap();
            assert_eq!(p.contact, [371, 278, 54, 0, 0, 0]);
            assert_eq!(events.last().unwrap()[1], p.index);
            assert_eq!(events.last().unwrap()[2], p.parameter);
            assert!(!p.keep_damage_reaction);
            assert!(!a.revenge.eligible(now + 1000, 1050, false));
            assert!(a.revenge.eligible(now + 1001, 1050, false));
        }
        assert!(!a.revenge.eligible(15000, 1050, false));
    }
    Ok(())
}

/// 咆哮攻击真实判交后，角色回击沿六回调和+3E8，只有控制者产生一次无反应临时攻击。
#[test]
fn noirpera_braze_revenge_contact() -> Result<()> {
    let (pvf, mut room, mut host, party) = placement_fixture(7106, 0, 58)?;
    let (_, _, mut peer, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    room.collision.passive_objects.clear();
    room.collision.virtual_movable_area = vec![[0, 0, 2000, 1000]];
    let info = MapMonster {
        monster_index: 1050,
        monster_type: 0,
        ..host.monsters[0].info.clone()
    };
    let data = Arc::new(Template::load(
        &pvf,
        &Doc::paths(&pvf)?,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, 0),
    )?);
    peer.monsters = vec![Monster::spawn(
        data.clone(),
        info.clone(),
        [500, 300, 0],
        true,
        0,
    )?];
    peer.install_control(22, Some(party.clone()), 0);
    peer.monsters[0].set_master(Some(11), 0);
    peer.monsters[0].hp = 1000000;
    host.monsters = vec![Monster::spawn(data, info, [500, 300, 0], true, 0)?];
    host.install_control(11, Some(party), 0);
    let mut p = actor(&pvf, 11, [550, 300, 0])?;
    super::prepare_receiver(&mut p)?;
    p.runtime
        .attributes
        .set_base("[stuck resistance]", -100000)?;
    let m = &mut host.monsters[0];
    m.set_master(Some(11), 0);
    m.switch(
        State::Attack(m.data.attack_slot(4).context("missing shout")?),
        0,
    )?;
    let mut hit = None;
    for now in (0..=4000).step_by(10) {
        p.update(now, &Default::default(), Some(&room.collision))?;
        host.update(&mut p, &room.collision, now, &[])?;
        if p.runtime
            .appendages
            .revenge
            .eligible(now + 1001, 1050, false)
        {
            hit = Some(now);
            break;
        }
    }
    let start = hit.context("shout missed")?;
    assert!(p.runtime.resources.outputs.iter().any(|e|matches!(e,crate::character::runtime_resources::ActionOutput::SoundResource(tag) if tag=="BLAZE_HIT")));
    let now = start + 1001;
    p.runtime.resources.now_ms = now;
    let m = &mut host.monsters[0];
    m.hp = 1000000;
    let id = m.identity();
    let base = &mut p.runtime.resources.motions.attack;
    base.attack_enemy = true;
    base.attack_type = 2;
    base.damage = 123.;
    base.weapon_damage_apply = false;
    let packet = crate::dungeon::battle::hit::contact_packet(
        &mut p,
        [0x111, 11],
        id,
        CollisionBox {
            origin: [500., 300., 20.],
            size: [2.; 3],
        },
        false,
    );
    let mut remote = actor(&pvf, 11, p.runtime.position())?;
    remote.runtime.controlling = false;
    remote.runtime.resources.now_ms = now;
    remote.runtime.resources.motions.attack = p.runtime.resources.motions.attack.clone();
    assert!(peer.receive_hit(&mut remote, packet.clone())?);
    assert!(host.receive_hit(&mut p, packet)?);
    let shot = p.runtime.appendages.take_revenge().context("no revenge")?;
    assert_eq!(shot.owner, Some([0x111, 11]));
    assert_eq!((shot.target, shot.index), (id, 48042));
    assert!(shot.parameter > 0);
    let before = host.monsters[0].hp;
    let (object, secondary) = host
        .immediate_hit(&pvf, &mut p, shot, None, None)?
        .context("missing follow-up")?;
    assert_eq!(secondary.attacker, object.identity);
    assert!(!object.keep_damage_reaction);
    assert!(!secondary.stuck);
    assert!(host.monsters[0].hp < before);
    let mut bad = object.clone();
    bad.parameter += 1;
    assert!(!peer.accept_revenge(11, &mut remote, &bad));
    assert!(!peer.accept_revenge(22, &mut remote, &object));
    assert!(peer.accept_revenge(11, &mut remote, &object));
    assert!(!peer.accept_revenge(11, &mut remote, &object));
    assert!(
        peer.immediate_hit(&pvf, &mut remote, object, Some(secondary), None)?
            .is_some()
    );
    assert!(remote.runtime.appendages.take_revenge().is_none());
    assert!(p.runtime.appendages.take_revenge().is_none());
    Ok(())
}
