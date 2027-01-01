/// 用真实登记、04 与 05 消费验证暗黑雷鸣废墟的飞扑、抓住、松口与被打断。
#[test]
fn monster_attack_sync() -> Result<()> {
    for (map_index, row, id, attack) in
        [(2801, 0, 210, 1), (2812, 0, 50000, 3), (3003, 0, 250, 0)]
    {
        let (pvf, room, mut host, group) = placement_fixture(map_index, row, 18)?;
        let (_, _, mut peer, _) = placement_fixture(map_index, row, 18)?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let mut local = actor(&pvf, 11, [180, 60, 0])?;
        let mut remote = actor(&pvf, 22, [170, 60, 0])?;
        let map = &room.collision;
        let m = &mut host.monsters[0];
        assert_eq!(m.info.monster_index, id);
        let slot = m.data.attack_slot(attack).unwrap();
        m.switch(State::Attack(slot), 0)?;
        let mut packets = Vec::new();
        let mut airborne = false;
        let mut counts = 0;
        let mut previous = None;
        for now in (0..=20000).step_by(16) {
            if now == 0 && id == 210 || now == 1600 && id != 210 {
                let m = &mut host.monsters[0];
                m.switch(State::Attack(slot), now)?;
                assert!(m.try_bite(map, &mut local, now)?, "MOB {id}");
            }
            host.update(&mut local, map, now, &[&remote])?;
            if matches!(id,210|250|50000) {
                let hold=host.monster_hold([0x111,11]);
                if local.runtime.update_body_hold(hold,map,hold.is_some(),false,None) {
                    local.apply_notifications(None)?;
                }
            }
            peer.update(&mut remote, map, now, &[&local])?;
            let mut out = Vec::new();
            host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            for msg in transfer(0, out)? {
                if !matches!(msg.opcode, MOTION | SET_STATE | SET_HP) {
                    continue;
                }
                let packet =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |key| peer.motion(key))?
                        .unwrap();
                if let ObjectMessage::State(p) = &packet {
                    packets.push(p.state);
                }
                assert!(peer.receive_object(11, packet, map)?);
            }
            let (a, b) = (&host.monsters[0], &peer.monsters[0]);
            airborne |= b.position()[2] > 0;
            assert_eq!(
                a.biting([0x111, 11]),
                b.biting([0x111, 11]),
                "MOB {id} {now}"
            );
            if a.biting([0x111, 11]) {
                assert_eq!(a.layers(), b.layers());
                if previous.is_some_and(|f| f > a.animation.frame) {
                    counts += 1;
                }
                previous = Some(a.animation.frame);
            }
            if packets.contains(&18) && !matches!(a.state, State::Attack(_)) {
                break;
            }
        }
        let m = &mut host.monsters[0];
        assert_eq!(counts, if id == 250 { 5 } else { 1 }, "MOB {id}");
        assert!(matches!(m.state, State::Waiting | State::Moving));
        assert!(
            packets.contains(&17) && packets.contains(&18),
            "MOB {id} {packets:?}"
        );
        assert!(id == 210 || airborne);
        assert_eq!(m.position()[2], 0);
        m.switch(State::Attack(slot), 21000)?;
        assert!(m.receive_bite(17, &[0x111, 11], 21000)?);
        m.switch(State::Knockback(0), 21016)?;
        assert!(!m.biting([0x111, 11]));
        assert!(!m.receive_bite(18, &[], 21032)?);
    }
    Ok(())
}

/// 通过地图普通更新验证投石、投眼球和同帧去重。
#[test]
fn monster_attack_throws() -> Result<()> {
    for (map, row, id, index, frame) in [(2804, 1, 211, 2, 6), (2805, 3, 50004, 0, 3)] {
        for right in [false, true] {
            let (pvf, room, mut battle, group) = placement_fixture(map, row, 18)?;
            battle.install_control(11, Some(group), 0);
            let mut player = actor(&pvf, 11, [180, 60, 0])?;
            let m = &mut battle.monsters[0];
            assert_eq!(m.info.monster_index, id);
            m.right = right;
            m.switch(State::Attack(m.data.attack_slot(index).unwrap()), 0)?;
            let mut fired = false;
            for now in (0..=3000).step_by(16) {
                battle.update(&mut player, &room.collision, now, &[])?;
                let m = &battle.monsters[0];
                if m.objects.instances.is_empty() {
                    continue;
                }
                assert_eq!(m.objects.instances.len(), 1);
                if fired {
                    break;
                }
                assert_eq!(m.animation.frame, Some(frame));
                let dx = if id == 211 {
                    if right { 40 } else { -30 }
                } else if right {
                    20
                } else {
                    -20
                };
                assert_eq!(m.objects.instances[0].position()[0] - m.position()[0], dx);
                fired = true;
            }
            assert!(fired, "MOB {id}");
        }
    }
    Ok(())
}

/// 用原版带霸体的 ANI 验证怪物受击门和主体描边读取同一帧。
#[test]
fn monster_armor_outline() -> Result<()> {
    let (pvf, _, mut battle, _) = fixture()?;
    let m = &mut battle.monsters[0];
    let ani = Animation::parse(&pvf.read("monster/lotus/lotusani/leg2attacklongdummy.ani")?)?;
    m.animation = CreateAnimation(Arc::new(AnimationClip::from_animation(&ani)?), 0)?;
    m.animation.advance(0)?;
    m.update_armor(1);
    assert!(m.super_armor());
    assert!(m.armor.unwrap().scale_delta > 0.);
    m.update_armor(750);
    let frame = m.armor.unwrap();
    assert_eq!(frame.scale_delta, 0.);
    assert_eq!(frame.color, [255, 200, 0]);
    assert_eq!(m.layers()[m.body_layer()], m.data.motion(m.state).body);
    m.animation = CreateAnimation(m.data.idle.clip.clone(), 751)?;
    m.animation.advance(751)?;
    m.update_armor(751);
    assert!(m.armor.is_none());
    Ok(())
}

/// 洛兰投掷哥布林的第 2 帧仍在后摆。检查出手边界、同毫秒更新和长帧。
#[test]
fn mob_throw_frame_boundary() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut info = battle.monsters[0].info.clone();
    info.monster_index = 2;
    info.monster_level = 2;
    let data = Arc::new(Template::load(
        &pvf,
        &Doc::paths(&pvf)?,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, room.start.map_random_seed),
    )?);
    let mut player = actor(&pvf, 11, [500, 180, 0])?;
    for steps in [
        &[(0, 0), (532, 2), (797, 2), (798, 3), (798, 3), (1064, 4)][..],
        &[(0, 0), (1100, 4), (1100, 4)],
    ] {
        battle.monsters[0] =
            Monster::spawn(data.clone(), info.clone(), [250, 180, 0], true, 0)?;
        battle.install_control(11, None, 0);
        battle.monsters[0].switch(State::Attack(0), 0)?;
        for &(now, frame) in steps {
            battle.update(&mut player, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            assert_eq!(m.animation.frame, Some(frame), "time={now}");
            assert_eq!(
                m.objects.instances.len(),
                usize::from(now >= 798),
                "time={now}"
            );
            if matches!(now, 798 | 1100) {
                let stone = &m.objects.instances[0];
                let x = if m.right { 270 } else { 230 };
                assert_eq!(stone.position(), [x, 180, 60]);
                assert_eq!(stone.animation.as_ref().unwrap().frame, Some(0));
            }
        }
    }
    Ok(())
}

/// 一次投掷使用三份 PTL，验证实际装载的对象没有被折叠到第一项。
#[test]
fn mob_multiple_projectiles() -> Result<()> {
    let pvf = crate::test_archive()?;
    let path = "monster/thief/myojin.mob";
    let doc = Doc::parse(&pvf.read(path)?)?;
    let rows = doc.throws()?;
    let shots = Throw::load(&pvf, path, &rows, 3)?;
    assert_eq!(shots.len(), 3);
    assert!(
        shots
            .iter()
            .all(|s| s.after_frame == 2 && s.offset == [20, 0, 60])
    );
    let mut objects = ObjectWorld::default();
    for shot in shots {
        shot.object
            .fire(&mut objects, 0, shot.offset, true, shot.life, [0; 2])?;
    }
    assert_eq!(objects.instances.len(), 3);
    Ok(())
}

/// 哈穆林两种飞蛾和鼠塔从 MOB 的真实 PTL 发射，检查首帧交给绘制器的全部附层。
#[test]
fn hameln_projectile_layers() -> Result<()> {
    let pvf = crate::test_archive()?;
    let owner = "monster/peterthepiper/peterthepiper.mob";
    let doc = Doc::parse(&pvf.read(owner)?)?;
    let rows = doc.throws()?;
    for (attack, id, frame, count) in [(4, 30530, 0, 1), (5, 30531, 3, 1), (8, 30534, 6, 2)] {
        let shots = Throw::load(&pvf, owner, &rows, attack)?;
        let [shot] = shots.as_slice() else {
            anyhow::bail!("attack {attack} expected one projectile");
        };
        assert_eq!(shot.object.definition.index, id);
        assert_eq!(shot.after_frame, frame);
        let mut world = ObjectWorld::default();
        let obj = shot.object.fire(&mut world, 0, shot.offset, true, shot.life, [0; 2])?;
        assert_eq!(obj.object_layers().len(), count);
        assert!(obj.object_layers().iter().all(|a| a.clock.frame == Some(0)));
    }
    Ok(())
}

/// 用同版附件检查零帧、重复进入、权重、切换清除和带坐标声明。
#[test]
fn mob_act_presentation() -> Result<()> {
    use crate::action::Motion as Presentation;
    use crate::passive_object::AttachedClip;
    let (pvf, _, mut battle, _) = fixture()?;
    let owner = "monster/act8/masaccio/action/backattack.act";
    let doc = crate::action::playback_document(&pvf.read(owner)?)?;
    let view = Presentation::playback(&doc)?;
    let clip = AttachedClip::for_motion(&pvf, owner, &view.sub[0])?.context("missing attachment")?;
    let m = &mut battle.monsters[0];
    let idle = &mut Arc::get_mut(&mut m.data).unwrap().idle;
    idle.attached.push(motion_scale::Layer::action(clip, view.sub[0].offset));
    idle.sounds = view.into_sounds();
    let mut rng = crate::random::SeededRandom { seed: 0 };
    assert_eq!(idle.sounds.as_ref().unwrap().choose(0, &mut rng), Some("MASA_SKILL_01"));
    m.enter_triggers(&[0, 1, 0], 10, false)?;
    assert_eq!(m.attached.len(), 1);
    assert_eq!(m.attached[0].0.layer, 10);
    assert_eq!(m.sound_frames.len(), 3);
    m.switch(State::Attack(0), 20)?;
    assert!(m.attached.is_empty());
    let xy = "monster/newmonsters/dragon/scasa/action/shout_2_loop.act";
    let doc = crate::action::playback_document(&pvf.read(xy)?)?;
    let view = Presentation::playback(&doc)?;
    assert_eq!(view.sub.iter().filter(|sub| sub.offset == [390, -160]).count(), 4);
    let broken = "monster/act8/congcong/action/bubble.act";
    let doc = crate::action::playback_document(&pvf.read(broken)?)?;
    assert!(Presentation::parse(&doc).is_err());
    assert!(Presentation::playback(&doc).is_ok());
    Ok(())
}

/// 从真实 ACT 获取指定帧的攻击资料，同时保证条件行为不会被静态化。
#[test]
fn mob_frame_attack() -> Result<()> {
    use crate::action::Program;
    let pvf = crate::test_archive()?;
    let owner = "monster/act8/wooden_doll/action/swordman_attack1.act";
    let doc = crate::action::playback_document(&pvf.read(owner)?)?;
    let changes = Program::frame_attacks(&doc)?.files;
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[&5], "../AttackInfo/Upper_down.atk");
    AttackInfo::from_script(&pvf.read(&relative(owner, &changes[&5])?)?)?;
    let doc = crate::action::playback_document(
        b"[TRIGGER] [FRAME] 1 1 [LIMIT] 1 [DO BEHAVIOR] [ME] 0 [/TRIGGER]
        [BEHAVIOR] [CHANGE ATTACKINFO] `test.atk` [/BEHAVIOR]",
    )?;
    assert!(Program::frame_attacks(&doc)?.files.is_empty());
    let owner = "monster/newmonsters/heaven/mechanicgiselle/mechanicgiselle/action/attack2.act";
    let doc = crate::action::playback_document(&pvf.read(owner)?)?;
    let changes = Program::frame_attacks(&doc)?;
    assert!(changes.resets.contains(&1) && changes.resets.contains(&2));
    Ok(())
}

/// 装入投掷哥布林的真实指令。对等端只接受对应实例的控制角色号与活动命令。
#[test]
fn mob_message_dispatch() -> Result<()> {
    use dnf_protocol::peer::{SummonCommand, SummonCommandPacket};
    let (pvf, _, mut battle, party) = fixture()?;
    battle.install_control(11, Some(party), 0);
    let mut player = actor(&pvf, 11, [100, 100, 0])?;
    let doc = crate::action::playback_document(
        &pvf.read("monster/newmonsters/goblin/throwgoblin/action/bomb.act")?,
    )?;
    let m = &mut battle.monsters[0];
    Arc::get_mut(&mut m.data).unwrap().idle.messages =
        crate::action::Program::monster_messages(&doc);
    assert_eq!(m.team(), 100);
    m.control.target = Some(crate::action::Key::Character([0x111, 11]));
    m.start_commands(0);
    assert!(m.commands.is_some());
    m.command_frames(&[0, 1]);
    battle.dispatch_commands(&mut player, 0);
    assert!(battle.monsters[0].order.is_none());
    battle.monsters[0].command_frames(&[2]);
    battle.dispatch_commands(&mut player, 100);
    let raw = battle.summons.created.last().context("missing command")?;
    let packet = SummonCommandPacket::decode(&raw.body)?;
    assert_eq!(
        packet.command,
        SummonCommand::Etc {
            command: 1,
            duration: 50000,
            focus: Some([0x111, 11])
        }
    );
    assert_eq!(battle.monsters[0].command_focus(50099), Some([0x111, 11]));
    assert_eq!(battle.monsters[0].command_focus(50100), None);
    assert!(battle.monsters[0].order.is_none());
    battle.monsters[0].set_master(Some(22), 50100);
    assert!(!battle.receive_ai_command(22, packet, 50100));
    assert!(battle.receive_ai_command(
        22,
        SummonCommandPacket {
            controller: 22,
            ..packet
        },
        50100
    ));
    Ok(())
}

/// 控制端使用真实 AI 的返回槽位，未到思考间隔时不抽取随机数。
#[test]
fn mob_ai_control() -> Result<()> {
    let (pvf, _, mut battle, _) = fixture()?;
    let path = "monster/newmonsters/aganzo/pubman/gang3.mob";
    let doc = Doc::parse(&pvf.read(path)?)?;
    let m = &mut battle.monsters[0];
    let template = Arc::get_mut(&mut m.data).unwrap();
    template.action = ai::Action::load(&pvf, &doc, path, 0, &battle.tables.operating)?;
    template.skills[0].cooltime = 2000;
    let target = m.position();
    let now = m.created.wrapping_add(2000);
    assert_eq!(
        m.decide_attack(target, 0, now, || 50, |_, _| panic!()),
        None
    );
    assert_eq!(
        m.decide_attack(target, 0, now + 499, || panic!(), |_, _| panic!()),
        None
    );
    assert_eq!(
        m.decide_attack(target, 0, now + 500, || 49, |_, _| panic!()),
        Some(0)
    );
    m.switch(State::Attack(0), now + 500)?;
    // 隔离调用思考入口时显式推进公共更新。500 毫秒后的下一次思考才能使用已恢复的槽。
    m.switch(State::Waiting, now + 501)?;
    m.advance_script_cooltimes(now + 2500);
    assert_eq!(
        m.decide_attack(target, 0, now + 2500, || 0, |_, _| panic!()),
        None
    );
    m.advance_script_cooltimes(now + 2501);
    assert_eq!(
        m.decide_attack(target, 0, now + 3000, || 0, |_, _| panic!()),
        Some(0)
    );
    Ok(())
}

/// 547660 的两种距离、同 X 分支以及独立的落点定时器。
#[test]
fn mob_destination() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture()?;
    let path = "monster/newmonsters/aradman/grim_neuer/grim_neuer.mob";
    let doc = Doc::parse(&pvf.read(path)?)?;
    let m = &mut battle.monsters[0];
    let template = Arc::get_mut(&mut m.data).unwrap();
    template.action = ai::Action::load(&pvf, &doc, path, 0, &battle.tables.operating)?;
    let now = m.created;
    m.position[0] = 200.;
    let target = [400, 93, 0];
    m.decide_attack(target, 0, now, || 0, |_, _| 0);
    assert_eq!(m.destination_mode, Some(1));
    assert_eq!(
        m.destination(Some((target, 45, true)), &room.collision, now, || 0),
        [110, 93, 0]
    );
    m.position[0] = 400.;
    assert_eq!(
        m.destination(Some((target, 45, true)), &room.collision, now + 499, || 0),
        [110, 93, 0]
    );
    assert_eq!(
        m.destination(Some((target, 45, true)), &room.collision, now + 500, || 0),
        [690, 93, 0]
    );
    m.destination_mode = Some(0);
    assert_eq!(
        m.destination(Some((target, 45, true)), &room.collision, now + 1000, || 0),
        [422, 93, 0]
    );
    m.position[0] = 200.;
    assert_eq!(
        m.destination(Some((target, 45, true)), &room.collision, now + 1500, || 0),
        [378, 93, 0]
    );
    Ok(())
}

/// 505950 和 505A67 独立抽取。初始全局种子在六次间隔内均未通过原哥布林的 15% 和 1%。
#[test]
fn mob_attack_probability() -> Result<()> {
    use super::super::events::AttackTarget;
    use crate::random::{INITIAL_GLOBAL_RANDOM_SEED, SeededRandom};
    let (_, _, battle, _) = fixture()?;
    let m = &battle.monsters[0];
    let skill = &m.data.skills[0];
    let kind = &m.data.attack_kinds[skill.index];
    assert_eq!(kind.parameters, [15., 1., 1.]);
    assert_eq!(kind.ranges, [[54, 0], [0, 0], [10, 0], [10, 0]]);
    let target = AttackTarget {
        position: m.position(),
        size: [0; 2],
        team: 0,
        flags: 0x111,
    };
    let mut rng = SeededRandom {
        seed: INITIAL_GLOBAL_RANDOM_SEED,
    };
    for _ in 0..6 {
        rng.next_value();
        assert!(!m.attack_kind(skill, kind, [&target].into_iter(), || rng.next_value()));
    }
    let trap = AttackTarget {
        flags: 0x221,
        ..target
    };
    let mut draws = [1500, 99].into_iter();
    assert!(
        m.attack_kind(skill, kind, [&target, &trap].into_iter(), || draws
            .next()
            .unwrap())
    );
    assert!(draws.next().is_none());
    assert!(!m.attack_kind(skill, kind, std::iter::empty(), || 100));
    assert!(m.attack_kind(skill, kind, std::iter::empty(), || 99));
    Ok(())
}

/// 54786C 在错行时仍保持自身 Y。固定护卫的退避模式，仅改变目标 X 及地图左右通行边界。
#[test]
fn mob_destination_evade() -> Result<()> {
    let (_, _, mut battle, _) = map_fixture(11100, 55)?;
    let m = &mut battle.monsters[0];
    assert_eq!(m.info.monster_index, 61300);
    m.position = [500., 240., 0.];
    m.destination_mode = Some(2);
    let mut map = crate::world::CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![vec![[0; 14]; 40]; 5],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    // 与 test_ai_act.py 的连续输入一致，退避方向应跨越超出 400 的等待和下一次计算。
    for (dx, left, right, expected) in [
        (401, 0, 1120, 500),
        (-401, 0, 1120, 500),
        (400, 0, 1120, 100),
        (-400, 0, 1120, 900),
        (0, 0, 1120, 900),
        (200, 481, 1120, 500),
        (199, 481, 1120, 900),
        (401, 0, 1120, 500),
        (200, 101, 1120, 900),
        (200, 100, 1120, 900),
        (200, 0, 1120, 100),
        (-200, 0, 520, 500),
        (-199, 0, 520, 100),
        (-200, 0, 900, 100),
        (-200, 0, 901, 100),
        (-200, 0, 1120, 900),
        (199, 481, 520, 900),
    ] {
        map.virtual_movable_area = vec![[left, 0, right - left, 480]];
        let target = Some(([500 + dx, 315, 0], 45, false));
        let point = m.destination(target, &map, m.next_destination, || 0);
        assert!(m.route.has_destination());
        assert_eq!(point, [expected, 240, 0], "dx={dx}, [{left}, {right})");
    }
    m.destination(None, &map, m.next_destination, || 0);
    assert!(!m.route.has_destination());
    Ok(())
}

/// 547660 各模式都经过共用目的地计算，召唤来源缺失时不得改跟随机房主。
#[test]
fn mob_destination_modes() -> Result<()> {
    use super::super::apc::movement::Route;
    use dnf_pvf::monster::ai::Operation;
    let (_, room, battle, _) = fixture()?;
    let mut foot = battle.monsters[0].footprint();
    foot.position = [400, 180, 0];
    let actor = ai::Actor {
        position: [600, 180, 0],
        width: 40,
        team: foot.team,
        index: 5,
        kind: 1,
        alive: true,
        right: true,
    };
    let scene = [
        (Some([0x111, 11]), actor),
        (None, ai::Actor { kind: 2, ..actor }),
        (None, ai::Actor { kind: 3, ..actor }),
    ];
    let target = Some((actor.position, actor.width, true));
    for mode in 0..=13 {
        let mut r = Route::new(0);
        r.parameter(Operation::SetFriendCharacter(5));
        r.parameter(Operation::SetFriendObject(5));
        r.parameter(Operation::SetFriendMonster(5));
        r.parameter(Operation::SetTargetMonster(5, 1));
        let range = Some([80, 10, 0, 0]);
        r.select(mode, || 0, range);
        let mut run = false;
        let mut calculate = |confused, source| {
            r.calculate(
                mode,
                foot,
                true,
                target,
                source,
                &scene,
                &room.collision,
                0,
                100,
                range,
                0,
                confused,
                &mut run,
                || 0,
            );
            r.destination(foot.position)
        };
        let point = calculate(false, Some([0x111, 11]));
        match mode {
            0 | 5 | 6 | 12 | 13 => assert_eq!(point, [580, 180, 0], "mode {mode}"),
            1 => assert_eq!(point, [500, 180, 0]),
            2 => assert_ne!(point, foot.position),
            10 => assert_eq!(point[0], 600),
            11 => assert_eq!(point, [520, 190, 0]),
            _ => assert!(point[0] >= 0 && point[1] >= 0),
        }
        if mode == 12 {
            assert_eq!(calculate(false, None), foot.position);
        }
        if mode == 1 {
            assert_eq!(calculate(true, None), [300, 180, 0]);
        }
    }
    Ok(())
}

/// 原档兔女郎的事件要求正数无色消耗且属于二次转职，狄瑞吉的受击窗口只消费一次。
#[test]
fn mob_cube_and_damage_events() -> Result<()> {
    use ai::Event;
    let (pvf, _, mut battle, _) = fixture()?;
    let m = &mut battle.monsters[0];
    let path = "monster/newmonsters/bantu/_rabbitmedusa/rabbitmedusa.mob";
    let doc = Doc::parse(&pvf.read(path)?)?;
    let data = Arc::get_mut(&mut m.data).unwrap();
    data.action = ai::Action::load(&pvf, &doc, path, 0, &battle.tables.operating)?;
    // 整体移动测试槽，避免与洛兰样本的第二个原槽重号而破坏二分查找。
    for skill in &mut data.skills { skill.index += 6; }
    let target = m.position();
    let now = m.created;
    assert!(!m.hit_event(target, 0, Event::Cube(1, false), now, || 0, |_| false)?);
    assert!(m.hit_event(target, 0, Event::Cube(1, true), now, || 0, |_| false)?);
    assert!(!m.hit_event(target, 0, Event::Cube(1, false), now, || 0, |_| false)?);
    let path = "monster/newmonsters/direzie/direzie.mob";
    let doc = Doc::parse(&pvf.read(path)?)?;
    let data = Arc::get_mut(&mut m.data).unwrap();
    data.action = ai::Action::load(&pvf, &doc, path, 0, &battle.tables.operating)?;
    data.skills[0].index = 4;
    m.ai_events.window.start(1000, now);
    m.ai_events.window.add_damage(39999, now);
    assert!(!m.hit_event(target, 0, Event::Hit(true), now, || 0, |_| false)?);
    m.ai_events.window.add_damage(1, now);
    assert!(m.hit_event(target, 0, Event::Hit(true), now, || 0, |_| false)?);
    assert!(!m.hit_event(target, 0, Event::Hit(true), now, || 0, |_| false)?);
    Ok(())
}

/// 红哥布林的真实事件在命中时返回原下标 1。入场限制只影响出招，不改变事件结果。
#[test]
fn mob_hit_event() -> Result<()> {
    let (pvf, _, mut battle, _) = fixture()?;
    let path = "monster/newmonsters/goblinkingdom/redgoblin/redgoblin.mob";
    let doc = Doc::parse(&pvf.read(path)?)?;
    let m = &mut battle.monsters[0];
    let template = Arc::get_mut(&mut m.data).unwrap();
    template.action = ai::Action::load(&pvf, &doc, path, 0, &battle.tables.operating)?;
    // 整体移动测试槽，避免与洛兰样本的第二个原槽重号而破坏二分查找。
    for skill in &mut template.skills { skill.index += 1; }
    let now = m.created.wrapping_add(2000);
    let target = m.position();
    assert!(!m.hit_event(target, 0, ai::Event::Hit(true), now, || 0, |_| panic!())?);
    assert!(m.hit_event(target, 0, ai::Event::Hit(false), now - 1, || 0, |_| panic!())?);
    assert!(!matches!(m.state, State::Attack(_)));
    assert!(m.hit_event(target, 0, ai::Event::Hit(false), now, || 0, |_| panic!())?);
    assert!(matches!(m.state, State::Attack(0)));
    Ok(())
}

/// 同一槽不重复启动，严格超过冷却才开放，跨有符号时钟边界不丢时间。
#[test]
fn mob_cooltime() {
    let mut timer = AttackTimer::Ready;
    let now = i32::MAX - 2;
    timer.start(5, now);
    timer.start(5, now.wrapping_add(2));
    assert!(!timer.ready(5, now.wrapping_add(5)));
    assert!(timer.ready(5, now.wrapping_add(6)));
    let mut disabled = AttackTimer::Disabled;
    assert!(!disabled.ready(0, 1));
    assert!(disabled.ready(-1, 2));
}

/// 入场视野取占用席位，重复安装不叠加。攻击包携带原脚本号，跳过的空槽不能映射到后一个技能。
#[test]
fn mob_sight_and_attack_index() -> Result<()> {
    let (_, room, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    battle.install_control(11, Some(group), 0);
    let m = &mut battle.monsters[0];
    assert_eq!(m.sight, Some(350));
    assert_eq!(m.warlike, m.data.targeting.warlike + 7);
    let template = Arc::get_mut(&mut m.data).context("fixture shares monster template")?;
    // 整体移动测试槽，避免与洛兰样本的第二个原槽重号而破坏二分查找。
    for skill in &mut template.skills { skill.index += 1; }
    m.switch(State::Attack(0), 1)?;
    let mut packet = m.state_packet();
    assert_eq!(packet.arguments, [1]);
    m.switch(State::Waiting, 2)?;
    m.receive(&room.collision, ObjectMessage::State(packet.clone()))?;
    assert_eq!(m.state, State::Attack(0));
    packet.arguments[0] = 0;
    assert!(
        m.receive(&room.collision, ObjectMessage::State(packet))
            .is_err()
    );
    Ok(())
}

/// 通过完整的 13 接收回调安装效果。独立的 drain 开关不应改变 hit info 选择的资源。
#[test]
fn monster_mp_attack() -> Result<()> {
    // 4C1D5B 的延时分支越过即时 14h，先用相同的 13h 种子取得普通命中的实际结算量。
    let mut direct = None;
    for (kind, hp_drain, mp_drain, mana) in [
        ("[blow]", 1, 100, false),
        ("[mana burn]", 0, 0, true),
        ("[mana burn]", 1, 100, true),
    ] {
        let (pvf, _, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let mut player = actor(&pvf, 11, [180, 60, 0])?;
        player.runtime.controlling = true;
        let raw = format!(
            "[absolute damage] 9 [weapon damage apply] 0 [damage reaction] `[none]` \
             [HP drain] {hp_drain} [MP drain] {mp_drain} [hit info] `{kind}` `[no blood]` 0 1"
        );
        let attack = AttackInfo::from_script(raw.as_bytes())?;
        player.runtime.resources.install_attack(Some(&attack));
        let m = &mut battle.monsters[0];
        let before = (m.hp, m.mp());
        let id = player.runtime.network_identity.unwrap();
        let packet = crate::global::network::SendHitObjectPacket(
            &mut player,
            id,
            m.identity(),
            CollisionBox {
                origin: [0.; 3],
                size: [1.; 3],
            },
            false,
        );
        assert!(m.receive_attack(
            &mut player,
            &packet,
            true,
            &battle.rules,
            &mut battle.effects,
            None
        )?);
        let reports = m.take_damage_reports();
        assert_eq!(reports.len(), usize::from(!mana));
        if !mana {
            direct = Some((packet.random_seed, reports[0]));
        }
        let (seed, report) = direct.expect("先核对普通命中的即时报告");
        assert_eq!(packet.random_seed, seed);
        assert!(report.damage > 0);
        assert_eq!(m.sync.delayed.len(), usize::from(mana));
        if mana {
            let (row, owner) = &m.sync.delayed[0];
            assert!(!row.hp);
            assert_eq!(*owner, Some(id[1]));
            assert_eq!((m.hp, m.mp()), before);
        }
        m.advance_equipment(1000, true)?;
        assert!(m.sync.delayed.is_empty());
        assert!(m.take_damage_reports().is_empty());
        if mana {
            assert_eq!((m.hp, m.mp()), (before.0, (before.1 - report.damage).max(0)));
        } else {
            assert_eq!((m.hp, m.mp()), ((before.0 - report.damage).max(0), before.1));
        }
    }
    Ok(())
}

/// 两次半点进位，非控制时仍扣余额。满血和死亡不能把恢复额度攒到下一次。
#[test]
fn mob_hp_regeneration() -> Result<()> {
    let (_, _, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let m = &mut battle.monsters[0];
    let doc = Doc::parse(b"[level] 30 50 [HP regen speed] 100 300")?;
    let rate = mp::Parameters::hp_regeneration(&doc, 1000, 40)?;
    assert_eq!(rate, 200);
    Arc::get_mut(&mut m.data).unwrap().hp_regeneration = rate;
    let max = m.max_hp();
    m.hp = max - 2;
    for (elapsed, controlled, missing) in [
        (250, true, 2),
        (500, false, 2),
        (750, true, 2),
        (1000, true, 1),
        (1000, true, 1),
        (1500, true, 0),
        (2500, true, 0),
    ] {
        m.advance_resources(m.created.wrapping_add(elapsed), controlled)?;
        assert_eq!(m.hp, max - missing);
    }
    m.hp = 0;
    m.advance_resources(m.created.wrapping_add(4000), true)?;
    assert_eq!(m.hp, 0);
    Ok(())
}

/// 恢复时钟从实例生成时开始，小数留到下一帧，已满或没有控制权也会消费整数余额。
#[test]
fn monster_mp_regeneration() -> Result<()> {
    let (_, _, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let m = &mut battle.monsters[0];
    let doc = Doc::parse(b"[level] 30 50 [MP regen speed] 30 40")?;
    let rate = mp::Parameters::regeneration(&doc, 1000, 50)?;
    Arc::get_mut(&mut m.data).unwrap().mp = mp::Parameters::new(1000, rate);
    m.created = 30000;
    assert!(m.receive_mp(998, m.created));
    for (elapsed, controlled, expected) in [
        (250, true, 998), (500, false, 998), (750, true, 998),
        (1000, true, 999), (2000, true, 1000), (2500, true, 1000),
    ] {
        m.advance_equipment(m.created + elapsed, controlled)?;
        assert_eq!(m.mp(), expected);
    }
    assert!(m.receive_mp(900, 32500));
    m.hp = 0;
    m.advance_equipment(33000, true)?;
    assert_eq!(m.mp(), 900);
    assert!(m.sync.outgoing_mp.is_none());
    Ok(())
}

/// 5AFC58 先推进已交付量，控制权在效果中途离开再返回时不追扣失控期间的份额。
#[test]
fn monster_mp_control() -> Result<()> {
    let (_, _, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let m = &mut battle.monsters[0];
    let original: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/resources/evidence/monster-mp.json"
    )))?;
    let mana = AttackInfo::from_script(b"[hit info] `[mana burn]` `[blood]` 0 1 [damage reaction] `[none]`")?;
    let mut burn = mana.clone();
    burn.hit_attack_type = 2;
    let before = (m.hp, m.mp());
    m.apply_damage(20, Some(11), &mana, facing(true), 0, 0)?;
    m.apply_damage(20, Some(11), &burn, facing(true), 0, 0)?;
    for sample in original["control"].as_array().unwrap() {
        let (now, controlled, value): (i32, bool, i32) = serde_json::from_value(sample.clone())?;
        m.set_master(Some(if controlled { 11 } else { 22 }), now);
        m.advance_equipment(now, m.master() == Some(11))?;
        let change = value - 100;
        assert_eq!((m.hp, m.mp()), (before.0 + change, before.1 + change));
    }
    assert!(m.sync.delayed.is_empty());
    Ok(())
}

/// 两端经过真实 NUDP 可靠队列，验证通知门、数值、身份和换主后的接收权限。
#[test]
fn monster_mp_peer() -> Result<()> {
    let (_, room, mut host, group) = fixture()?;
    let (_, _, mut peer, _) = fixture()?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let m = &mut host.monsters[0];
    let identity = m.identity();
    let max = m.max_mp();
    let hp = m.hp;
    assert_eq!(m.mp(), max);
    let mana = AttackInfo::from_script(b"[hit info] `[mana burn]` `[blood]` 0 1 [damage reaction] `[none]`")?;
    m.apply_damage(9, Some(11), &mana, facing(true), 0, 0)?;
    m.apply_damage(7, Some(11), &mana, facing(true), 0, 0)?;
    m.advance_equipment(500, true)?;
    assert_eq!(m.mp(), max - 7);
    m.advance_equipment(1500, true)?;
    assert!(m.sync.outgoing_mp.is_none());
    m.advance_equipment(1501, true)?;
    assert_eq!((m.hp, m.mp()), (hp, max - 16));
    assert_eq!(m.object_candidate().unwrap().mp, Some(max - 16));
    let mut packets = Vec::new();
    host.collect_peer([0x111, 11], [0; 2], 1501, &mut packets)?;
    let packets: Vec<_> = packets.into_iter().filter(|p| p.opcode == SET_MP).collect();
    assert_eq!(packets.len(), 1);
    let raw = transfer(0, packets)?.pop().unwrap();
    let packet = || ObjectMessage::decode(&raw, [0; 2], [0x111, 11], |_| None)
        .unwrap().unwrap();
    let map = &room.collision;
    assert!(!peer.receive_object(22, packet(), map)?);
    assert!(peer.receive_object(11, packet(), map)?);
    assert_eq!(peer.monsters[0].mp(), max - 16);
    assert!(peer.receive_master(11, identity, 22));
    assert!(!peer.receive_object(11, packet(), map)?);
    let m = &mut peer.monsters[0];
    m.advance_equipment(3000, true)?;
    assert!(m.sync.outgoing_mp.is_none());
    m.apply_damage(max, Some(22), &mana, facing(true), 0, 3000)?;
    m.advance_equipment(4000, true)?;
    assert_eq!((m.hp, m.mp()), (hp, 0));
    assert!(m.receive_mp(max + 1, 4000));
    assert_eq!(m.mp(), max + 1);
    assert_eq!(m.mp.synchronization_started_ms, -1);
    Ok(())
}
