//! 两队使用真实角色、脚底排序、字体和地图投影，核对 4C9740 和 4B4B70 的可见结果。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_game::character::attribute_record::AttributeRecord;
use dnf_protocol::{
    player::{CharacterDetails, CharacterStats},
    pvp::{CLOSED, OPEN, PvpRoomState, PvpSeatInfo, PvpSeats},
};
use dnf_pvf::ui::Parameters;

/// 每个席位使用独立的真实职业对象和属性。
fn setup(
    assets: &mut Assets,
    roster: [(u16, u8); 8],
) -> Result<(DungeonScene, ActiveCharacter, BTreeMap<u16, Character>)> {
    for manifest in [
        "character",
        "appearance",
        "job",
        "initial-skill",
        "throw",
        "town",
        "town-object",
        "town-area",
        "town-player",
        "game-ui",
        "dungeon",
    ] {
        assets.mount(&format!("{manifest}-resources.json"))?;
    }
    let maps = MapCatalog::load(&assets.pvf)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, 0)?;
    let mut data = PlayerData {
        actor_id: Some(11),
        ..Default::default()
    };
    let mut characters = BTreeMap::new();
    let mut changes = Vec::new();
    for (seat, (actor, team)) in roster.into_iter().enumerate() {
        changes.push(PvpSeatInfo {
            seat: seat as u8,
            actor,
            team,
        });
        if actor == EMPTY {
            continue;
        }
        characters.insert(
            actor,
            Character {
                slot: actor,
                name: format!("角色{actor}"),
                job: 0,
                growth: 0,
                level: 50,
                pvp_grade: 0,
                appearance: vec![],
            },
        );
        data.details.push(CharacterDetails {
            actor_id: actor,
            experience: 0,
            stats: CharacterStats::new(AttributeRecord::for_level(&doc, 50, 0)?.wire(100))?,
            equipment: vec![],
            skills: vec![],
            creature_level: 0,
            extensions: [0; 3],
        });
    }
    let mut active = ActiveCharacter::from_assets(
        assets,
        &characters[&11],
        data.local_details().unwrap(),
        false,
        0,
    )?;
    let info = PvpRoomInfo {
        title: 1,
        name: None,
        password: false,
        state: PvpRoomState {
            room: 1,
            state: 2,
            host: 1,
            map: 50025,
            mode: 1,
            extra: 0,
        },
        seats: PvpSeats {
            room: 1,
            mode: 1,
            changes,
        },
    };
    let room = DungeonScene::load_pvp(
        assets,
        &maps,
        &mut active,
        &characters,
        &data,
        info,
        50025,
        0,
        0,
    )?;
    Ok((room, active, characters))
}

/// 读正式绘制器提交的颜色和像素，不使用席位快照代替画面。
#[test]
fn team_circles_and_names() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, mut local, _) = setup(
        &mut assets,
        [
            (EMPTY, CLOSED),
            (11, 1),
            (12, 1),
            (13, 3),
            (EMPTY, OPEN),
            (EMPTY, OPEN),
            (21, 2),
            (22, 2),
        ],
    )?;
    room.world.follow_world([650, 250]);
    for (i, actor) in std::iter::once(&mut local)
        .chain(room.others.iter_mut().map(|m| &mut m.active))
        .enumerate()
    {
        let [x, y] = room.world.ground_position([80 + 115 * i as i32, 310]);
        for (axis, n) in actor.player.runtime.physics.axes.iter_mut().zip([x, y, 0]) {
            axis.position = n as f32;
        }
    }
    let mut retained = Canvas::new(640, 480)?;
    for (group, frame, enemy_color, ally_color) in [
        (2, 40, [0, 175, 255, 255], [255, 20, 0, 255]),
        (1, 39, [255, 20, 0, 255], [0, 175, 255, 255]),
    ] {
        let info = &mut room.pvp.as_mut().unwrap().info;
        for s in &mut info.seats.changes {
            if matches!(s.team, 1 | 2) {
                s.team = if s.actor < 20 { 3 - group } else { group };
            }
        }
        for (x, z, hidden) in [
            (345, 0, false),
            (345, 75, false),
            (5, 75, false),
            (345, 0, true),
        ] {
            let [wx, wy] = room.world.ground_position([x, 310]);
            let actor = &mut room
                .others
                .iter_mut()
                .find(|m| m.active.actor_id == 21)
                .unwrap()
                .active
                .player;
            for (axis, n) in actor.runtime.physics.axes.iter_mut().zip([wx, wy, z]) {
                axis.position = n as f32;
            }
            actor.effects.camouflaged = hidden;
            let mut scene = room.scene(&mut assets, &mut font, &local)?;
            assert!(scene.protection_bars.is_empty());
            for id in [11, 12, 13, 21, 22] {
                let visible = id != 13 && !(id == 21 && hidden);
                let circle = scene.find(&format!("pvp-team-circle-{id}")).ok();
                assert_eq!(circle.is_some(), visible && id >= 20);
                if let Some(key) = circle {
                    let Parameters::Image(image) = &scene.specs[key.index()] else {
                        panic!()
                    };
                    assert_eq!(
                        (image.sprite.path.as_str(), image.sprite.frame, image.effect),
                        ("interface/pvp.img", frame, 2)
                    );
                    assert!(key.index() < scene.local_body.unwrap().0.index());
                    if id == 21 {
                        assert_eq!(scene.states[key.index()].position, [x - 63, 310 - 21]);
                    }
                }
                for label in ["name", "level"] {
                    let key = scene.find(&format!("actor-{id}-{label}")).ok();
                    assert_eq!(key.is_some(), visible);
                    if let Some(key) = key {
                        let Parameters::Text(t) = &scene.specs[key.index()] else {
                            panic!()
                        };
                        assert_eq!(t.rgba, if id < 20 { ally_color } else { enemy_color });
                        assert!(t.outline);
                    }
                }
            }
            let mut full = Canvas::new(640, 480)?;
            scene.render(&mut assets, &mut font, &mut full)?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            assert!(full.pixels == retained.pixels);
            for [r, g, b, _] in [enemy_color, ally_color] {
                let packed = u32::from_be_bytes([0, r, g, b]);
                assert!(
                    full.pixels.iter().any(|&v| v == packed),
                    "missing text color {packed:x}"
                );
            }
            if hidden {
                continue;
            }
            let key = scene.find("pvp-team-circle-21")?;
            scene.set_visible(key, false)?;
            let mut without = Canvas::new(640, 480)?;
            scene.render(&mut assets, &mut font, &mut without)?;
            let mut changed = 0;
            for (i, (&a, &b)) in full.pixels.iter().zip(&without.pixels).enumerate() {
                if a == b {
                    continue;
                }
                changed += 1;
                assert!(
                    (x - 63..x + 63).contains(&(i as i32 % 640)) && (289..331).contains(&(i / 640))
                );
                assert_eq!((a ^ b) & if group == 1 { 0xffff } else { 0xff0000 }, 0);
            }
            assert!(changed > 0);
        }
    }
    let info = &mut room.pvp.as_mut().unwrap().info;
    info.state.mode = 0;
    for s in &mut info.seats.changes {
        if s.actor != EMPTY {
            s.team = if s.observer() { 4 } else { 0 };
        }
    }
    let scene = room.scene(&mut assets, &mut font, &local)?;
    assert!(
        !scene
            .document()
            .controls
            .iter()
            .any(|c| c.name.starts_with("pvp-team-circle-"))
    );
    Ok(())
}

/// 从 14h 回报驱动两名角色，核对消耗条像素、姓名避让、伪装和局部重绘。
#[test]
fn protection_gauges() -> Result<()> {
    use dnf_game::character::{StateRequest, state::CharacterState};
    use dnf_protocol::peer::HpDamagePacket;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[1] = (11, 1);
    roster[2] = (21, 2);
    let (mut room, mut local, _) = setup(&mut assets, roster)?;
    room.world.follow_world([650, 250]);
    let mut retained = Canvas::new(640, 480)?;
    for stage in 0..7 {
        for (i, actor) in std::iter::once(&mut local)
            .chain(room.others.iter_mut().map(|m| &mut m.active))
            .enumerate()
        {
            let player = &mut actor.player;
            if stage == 1 {
                player.receive_state(&StateRequest {
                    state: CharacterState::Damage, arguments: vec![1, 0, 0, 0, 80],
                    priority: 3, sent: true,
                })?;
            } else if stage == 2 {
                player.receive_state(&StateRequest {
                    state: CharacterState::Damage, arguments: vec![1, 2, 0, 0, 0],
                    priority: 3, sent: true,
                })?;
                player.receive_state(&StateRequest {
                    state: CharacterState::Down, arguments: vec![], priority: 3, sent: true,
                })?;
            }
            player.effects.camouflaged = stage == 4 && i == 1;
            if matches!(stage, 1 | 2 | 5) {
                let r = &mut player.runtime;
                let divisor = match (stage, i) {
                    (2, 1) => 9,
                    (5, _) => 6,
                    _ => 20,
                };
                let applied = r.attributes.integer("[hp max]")? / divisor;
                r.assign_hp(r.hp.value - applied, true);
                r.record_damage_report(HpDamagePacket {
                    attacker: [0x111, if i == 0 { 21 } else { 11 }],
                    target: r.network_identity.unwrap(), contact_x_bits: 0,
                    contact_remaining: [0; 5], damage: applied, applied, hp: r.hp.value,
                    critical: false, additional: 0, response: 0,
                })?;
            } else if stage == 6 {
                player.receive_state(&StateRequest {
                    state: CharacterState::Standing, arguments: vec![], priority: 0, sent: true,
                })?;
            }
            let [x, y] = room.world.ground_position([if i == 0 || stage == 3 { 215 } else { 425 }, 315]);
            let z = if stage <= 2 && i == 1 { 75 } else { 0 };
            for (axis, n) in player.runtime.physics.axes.iter_mut().zip([x, y, z]) {
                axis.position = n as f32;
            }
        }
        let mut scene = room.scene(&mut assets, &mut font, &local)?;
        assert_eq!(scene.protection_bars.len(), [0, 2, 2, 2, 1, 2, 0][stage]);
        let mut full = Canvas::new(640, 480)?;
        scene.render(&mut assets, &mut font, &mut full)?;
        let mut tops = Vec::new();
        for (id, x, widths) in [(11, 215, [35, 46]), (21, 425, [14, 18])] {
            if matches!(stage, 0 | 6) || (stage == 4 && id == 21) {
                continue;
            }
            let name = scene.find(&format!("actor-{id}-name"))?.index();
            let top = scene.states[name].position[1] + 14;
            tops.push(top);
            let left = if stage == 3 { 215 } else { x } - 35;
            for (slot, color) in [0x00afff, 0xffe700].into_iter().enumerate() {
                if stage == 1 && slot == 1 {
                    continue;
                }
                let start = (top as usize + 1 + slot * 4) * 640 + left;
                let line = &full.pixels[start..start + 71];
                assert_eq!((line[0], line[70]), (0, 0));
                let line = &line[1..70];
                let actual = line.iter().take_while(|&&p| p == color).count();
                assert!(line[actual..].iter().all(|&p| p == 0x1c2028));
                match stage {
                    1 => assert_eq!(actual, 52),
                    5 => assert_eq!(actual, 0),
                    _ => assert!(actual.abs_diff(widths[slot]) <= 1),
                }
            }
        }
        if stage == 3 {
            assert_eq!(tops[0] - tops[1], 24);
        }
        retained.begin_frame();
        scene.render_frame(&mut assets, &mut font, &mut retained)?;
        retained.finish_frame();
        assert!(full.pixels == retained.pixels);
        if let Some(dir) = std::env::var_os("DNF_PVP_SCREENSHOTS") {
            full.save(&std::path::PathBuf::from(dir).join(format!("protection-{stage}.png")))?;
        }
    }
    Ok(())
}

/// 从实际 HUD 控件读帧号，不从房间队别反推结果。
fn image_frame(scene: &Scene, name: &str) -> (i32, i32, [i32; 2]) {
    let i = scene.find(name).unwrap().index();
    let Parameters::Image(image) = &scene.specs[i] else {
        panic!("missing image {name}")
    };
    (
        image.sprite.frame,
        image.effect.into(),
        scene.states[i].position,
    )
}

/// 生命包、先行的频道死亡和本机扣血均从同一组角色取最后一击，个人模式和普通减员不播放。
#[test]
fn final_strike_by_mode() -> Result<()> {
    use dnf_protocol::peer::{HpPacket, ObjectMessage};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("option-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let roster = [
        (21, 2),
        (11, 1),
        (22, 2),
        (12, 1),
        (13, 3),
        (EMPTY, OPEN),
        (EMPTY, OPEN),
        (EMPTY, CLOSED),
    ];
    let path = "common/commoneffect/animation/laststrikeforkillboss.ani";
    for mode in [0, 1, 2, 3, 4] {
        let (mut room, mut local, _) = setup(&mut assets, roster)?;
        let p = room.pvp.as_mut().unwrap();
        p.info.state.mode = mode;
        p.info.seats.mode = mode;
        let team = matches!(mode, 1 | 2 | 4);
        if !team {
            for seat in &mut p.info.seats.changes {
                if seat.team <= 2 {
                    seat.team = 0;
                } else if seat.observer() {
                    seat.team = 4;
                }
            }
        }
        if mode == 2 {
            room.pvp_turn(&[2, 1, 0, 0, 0], 0)?;
        }
        room.pvp.as_mut().unwrap().opening.age = START_MS;
        room.world.follow_world([650, 250]);
        let [x, y] = room.world.ground_position([320, 310]);
        let target = &mut room
            .others
            .iter_mut()
            .find(|m| m.seat == 0)
            .unwrap()
            .active
            .player
            .runtime;
        for (axis, n) in target.physics.axes.iter_mut().zip([x, y, 65]) {
            axis.position = n as f32;
        }
        target.floating_height = 9;
        let packet = ObjectMessage::Hp(HpPacket {
            identity: target.network_identity.unwrap(),
            requested: 0,
            decrease: target.hp.value,
        })
        .message()?;
        if mode != 2 {
            room.pvp_death(&mut local, 2, 1, 90)?;
            assert!(room.impacts.pending.is_empty());
        }
        // 0C 先到，与 46 及重复的 0C 共用一次死亡。擂台的另一名蓝队角色还在待战。
        assert!(room.receive(21, packet.clone(), &mut local, &assets.pvf)?);
        assert_eq!(room.impacts.pending.len(), usize::from(team));
        room.pvp_death(&mut local, 0, 1, 100)?;
        room.receive(21, packet, &mut local, &assets.pvf)?;
        room.advance_pvp_finale(&mut local, 100);
        assert_eq!(room.impacts.pending.len(), usize::from(team));
        assert!(!room.combat.finale.sound);
        if !team {
            assert_eq!(room.combat.finale.update(2200), (2200, 0));
            continue;
        }
        let mut retained = Canvas::new(640, 480)?;
        for (ms, age) in [
            (0, 0),
            (800, 40),
            (2100, 105),
            (3850, 630),
            (3920, 699),
            (6000, 2779),
        ] {
            let (now, _) = room.combat.finale.update(100 + ms);
            assert_eq!(now, 100 + age);
            room.impacts.advance(&mut assets, now)?;
            let layers = room.impacts.impacts.inspect();
            if age < assets.game_animation(path)?.duration_ms() {
                assert_eq!(layers.len(), 1);
                assert_eq!(layers[0]["path"], path);
                assert_eq!(layers[0]["position"], serde_json::json!([x, y, 69]));
            } else {
                assert!(layers.is_empty());
            }
            if mode == 1 {
                let mut scene = room.scene(&mut assets, &mut font, &local)?;
                let mut full = Canvas::new(640, 480)?;
                scene.render(&mut assets, &mut font, &mut full)?;
                retained.begin_frame();
                scene.render_frame(&mut assets, &mut font, &mut retained)?;
                retained.finish_frame();
                assert!(full.pixels == retained.pixels, "last strike {ms}");
                if let Some(dir) = std::env::var_os("DNF_PVP_SCREENSHOTS") {
                    full.save(&std::path::PathBuf::from(dir).join(format!("strike-{ms}.png")))?;
                }
            }
        }
        if mode == 2 {
            // 登场时仍活着的替补独立触发，46 可早于对等消息。
            room.pvp_turn(&[2, 1, 0, 2, 0], 6200)?;
            room.pvp_death(&mut local, 2, 1, 14000)?;
            assert_eq!(room.impacts.pending.len(), 1);
        }
        if mode == 4 {
            room.pvp_revive(&mut local, 0, 1, 6200)?;
            let r = &room
                .others
                .iter()
                .find(|m| m.seat == 0)
                .unwrap()
                .active
                .player
                .runtime;
            assert!(r.hit_enabled && !r.hp.dead);
            room.pvp_death(&mut local, 0, 1, 10000)?;
            assert_eq!(room.impacts.pending.len(), 1);
        }
        if mode == 1 {
            // 同队仍有角色时不触发，最后一人本机扣血后先于频道上报触发。
            room.pvp_death(&mut local, 3, 0, 6200)?;
            assert!(room.impacts.pending.is_empty());
            assert!(local.player.runtime.request_hp(0, true)?);
            room.advance_pvp_finale(&mut local, 6300);
            assert_eq!(room.impacts.pending.len(), 1);
            assert!(!local.player.runtime.hit_enabled);
        }
    }
    Ok(())
}

/// 八个交错席位，个人战与分队战使用不同条位，擂台换人和观察状态不应遗留报名条。
#[test]
fn battle_bars_by_mode() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("option-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let roster = [
        (21, 2),
        (11, 1),
        (22, 2),
        (12, 1),
        (23, 2),
        (14, 1),
        (24, 2),
        (15, 1),
    ];
    let (mut room, mut local, characters) = setup(&mut assets, roster)?;
    let mut retained = Canvas::new(640, 480)?;
    let mut frame =
        |room: &DungeonScene, local: &ActiveCharacter, now, name: &str| -> Result<Scene> {
            let mut scene = room.scene(&mut assets, &mut font, local)?;
            room.draw_pvp_bars(
                &mut scene,
                &mut assets,
                &mut font,
                &local.status(),
                &characters,
                None,
                now,
            )?;
            let mut full = Canvas::new(640, 480)?;
            scene.render(&mut assets, &mut font, &mut full)?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            assert!(full.pixels == retained.pixels, "retained frame {name}");
            if let Some(dir) = std::env::var_os("DNF_PVP_SCREENSHOTS") {
                full.save(&std::path::PathBuf::from(dir).join(format!("bars-{name}.png")))?;
            }
            Ok(scene)
        };
    for mode in [0, 1, 3, 4, 2] {
        let battle = room.pvp.as_mut().unwrap();
        let team = matches!(mode, 1 | 2 | 4);
        battle.info.state.mode = mode;
        battle.info.seats.mode = mode;
        for (seat, (_, side)) in battle.info.seats.changes.iter_mut().zip(roster) {
            seat.team = if team { side } else { 0 };
        }
        if mode == 2 {
            room.pvp_turn(&[2, 1, 0, 0, 0], 0)?;
        }
        let scene = frame(&room, &local, 0, &format!("mode-{mode}"))?;
        for (i, (actor, side)) in roster.into_iter().enumerate() {
            let key = format!("party-bar-{i}");
            let (col, row) = if team {
                (i / 2, usize::from(side - 1))
            } else {
                (i % 4, i / 4)
            };
            let (x, y) = (4 + 160 * col as i32, 4 + 35 * row as i32);
            let image = |field: &str| image_frame(&scene, &format!("{key}-{field}"));
            let clip = |field: &str| {
                scene.visual_clips[&scene.find(&format!("{key}-{field}")).unwrap().index()]
            };
            assert_eq!(image("background"), (173, 0, [x, y]));
            assert_eq!(clip("background"), [0, 0, 150, 29]);
            assert_eq!(image("end"), (174, 0, [x + 150, y + 13]));
            assert_eq!(image("hp"), (176, 0, [x + 29, y + 15]));
            assert_eq!(image("mp"), (177, 0, [x + 29, y + 23]));
            assert_eq!(clip("hp"), [0, 0, 121, 5]);
            assert_eq!(clip("mp"), [0, 0, 121, 3]);
            let name = scene.find(&format!("{key}-name-{actor}"))?.index();
            let Parameters::Text(t) = &scene.specs[name] else {
                panic!()
            };
            assert_eq!((t.width, t.alignment, t.outline), (88, 1, true));
            assert_eq!(scene.states[name].position, [x + 49, y]);
            assert_eq!(image("rank").0, 0);
            assert_eq!(scene.find(&format!("{key}-team")).is_ok(), team);
            if team {
                let base = if side == 1 { 22 } else { 24 };
                assert_eq!(image("team"), (base, 0, [x - 3, y - 3]));
                assert_eq!(
                    scene.states[scene.find(&format!("{key}-team"))?.index()].alpha,
                    150
                );
                assert_eq!(
                    image("portrait"),
                    (177 + i32::from(side), 0, [x + 1, y + 1])
                );
                if mode == 2 && i < 2 {
                    assert_eq!(image("active"), (base + 1, 2, [x - 3, y - 3]));
                    assert_eq!(image("turn"), (122, 0, [x + 16, y + 1]));
                }
            }
            assert_eq!(
                scene.find(&format!("pvp-next-{i}")).is_ok(),
                mode == 2 && matches!(i, 2 | 3)
            );
        }
    }
    room.pvp_candidate(5)?;
    room.pvp_candidate(7)?;
    for (ms, alpha) in [(0, 150), (400, 255), (800, 150)] {
        let scene = frame(&room, &local, ms, &format!("request-{ms}"))?;
        assert!(scene.find("pvp-next-3").is_err());
        assert!(scene.find("pvp-next-2").is_ok());
        let image = scene.find("pvp-candidate-5")?.index();
        assert_eq!(scene.states[image].alpha, alpha);
        assert_eq!(image_frame(&scene, "pvp-candidate-5"), (117, 0, [352, 18]));
    }
    room.pvp_death(&mut local, 0, 1, 500)?;
    room.pvp_turn(&[2, 1, 0, 2, 0], 600)?;
    let scene = frame(&room, &local, 600, "turn")?;
    assert_eq!(image_frame(&scene, "party-bar-0-dead"), (91, 0, [6, 41]));
    assert_eq!(
        scene.visual_clips[&scene.find("party-bar-0-hp")?.index()][2],
        0
    );
    assert!(scene.find("party-bar-0-active").is_err());
    assert!(scene.find("party-bar-2-active").is_ok());
    for seat in [5, 7] {
        assert!(scene.find(&format!("pvp-candidate-{seat}")).is_err());
    }
    for seat in [3, 4] {
        assert!(scene.find(&format!("pvp-next-{seat}")).is_ok());
    }
    // 蓝方参战时本队在上。按实际属性改为半血和空蓝，再经通知 46、132 验证复活。
    let battle = room.pvp.as_mut().unwrap();
    battle.info.state.mode = 4;
    battle.info.seats.mode = 4;
    battle.turn = [OPEN; 2];
    for s in &mut battle.info.seats.changes {
        s.team = 3 - s.team;
    }
    room.pvp_revive(&mut local, 0, 1, 800)?;
    let max = local.status().gauges()?[0].maximum;
    local.player.runtime.assign_hp(max / 2, true);
    local.player.usage.mp.value = 0;
    let scene = frame(&room, &local, 800, "blue")?;
    assert!(scene.find("party-bar-0-dead").is_err());
    assert_eq!(
        scene.visual_clips[&scene.find("party-bar-0-hp")?.index()][2],
        121
    );
    assert_eq!(image_frame(&scene, "party-bar-1-team"), (24, 0, [1, 1]));
    assert_eq!(
        scene.visual_clips[&scene.find("party-bar-1-hp")?.index()][2],
        60
    );
    assert_eq!(
        scene.visual_clips[&scene.find("party-bar-1-mp")?.index()][2],
        0
    );
    // 受击端在死亡确认后切换观察视角，优先跟随本队存活者，132 回到参战视角。
    local.player.runtime.assign_hp(0, true);
    room.pvp_death(&mut local, 1, 0, 810)?;
    let scene = frame(&room, &local, 810, "dead")?;
    assert_eq!(
        image_frame(&scene, "party-bar-3-focus"),
        (175, 2, [165, 40])
    );
    assert_eq!(image_frame(&scene, "party-bar-1-dead"), (91, 0, [6, 41]));
    assert!(scene.find("party-bar-1-seat").is_ok());
    room.pvp_revive(&mut local, 1, 1, 850)?;
    let scene = frame(&room, &local, 850, "revived")?;
    assert!(scene.find("party-bar-1-dead").is_err());
    assert!(scene.find("party-bar-3-focus").is_err());
    assert_eq!(image_frame(&scene, "party-bar-1-team"), (24, 0, [1, 1]));
    assert!(scene.find("party-bar-1-rank").is_ok());
    // 本人转入观察席，空位不占列，原第八席的编号不随显示位置改变。
    let battle = room.pvp.as_mut().unwrap();
    battle.opening.age = START_MS;
    battle.info.seats.changes[1].team = 3;
    battle.info.seats.changes[3].actor = EMPTY;
    battle.info.seats.changes[3].team = CLOSED;
    room.update_pvp_focus();
    let scene = frame(&room, &local, 900, "observer")?;
    for seat in [1, 3] {
        assert!(scene.find(&format!("party-bar-{seat}-background")).is_err());
    }
    assert_eq!(image_frame(&scene, "party-bar-2-focus"), (175, 2, [165, 5]));
    assert_eq!(image_frame(&scene, "party-bar-7-seat"), (7, 0, [190, 36]));
    assert!(scene.find("party-bar-7-rank").is_err());
    // 跟随目标阵亡，54A250 按组号和席号重新选择。原目标复活后不夺回镜头。
    room.pvp_death(&mut local, 2, 4, 950)?;
    let scene = frame(&room, &local, 950, "observer-switch")?;
    assert_eq!(image_frame(&scene, "party-bar-0-focus"), (175, 2, [5, 5]));
    assert!(scene.find("party-bar-2-focus").is_err());
    room.pvp_revive(&mut local, 2, 1, 1000)?;
    let scene = frame(&room, &local, 1000, "observer-hold")?;
    assert_eq!(image_frame(&scene, "party-bar-0-focus"), (175, 2, [5, 5]));
    assert!(scene.find("party-bar-2-dead").is_err());
    Ok(())
}
