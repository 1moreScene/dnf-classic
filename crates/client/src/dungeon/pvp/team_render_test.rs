//! 两队使用真实角色、脚底排序、字体和地图投影，核对 4C9740 和 4B4B70 的可见结果。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_game::character::attribute_record::AttributeRecord;
use dnf_protocol::{
    player::{CharacterDetails, CharacterStats},
    pvp::{CLOSED, OPEN, PvpRoomState, PvpSeatInfo, PvpSeats},
};
use dnf_pvf::ui::Parameters;
#[path = "team_render/area_test.rs"]
mod area;
#[path="battle_mage_test.rs"]
mod battle_mage;
#[path="battle_mage_grab_test.rs"]
mod battle_mage_grab;
#[path = "team_render/at_spitfire_reinforcement_test.rs"]
mod at_spitfire_reinforcement;
#[path = "team_render/ranger_test.rs"]
mod ranger;
#[path = "team_render/exorcist_test.rs"]
mod exorcist;
#[path = "team_render/attack_cancel_test.rs"]
mod attack_cancel;
#[path = "team_render/storm_test.rs"]
mod storm;
#[path = "team_render/queued_object_test.rs"]
mod queued_object;
#[path = "team_render/witch_test.rs"]
mod witch;

/// 每个席位使用独立的真实职业对象和属性。
fn setup(
    assets: &mut Assets,
    roster: [(u16, u8); 8],
) -> Result<(DungeonScene, ActiveCharacter, BTreeMap<u16, Character>)> {
    let maps = MapCatalog::load(&assets.pvf)?;
    setup_map(assets, roster, &maps, 50025)
}

/// 走通知 45 对应的装图路径，逐图复用同一份地图目录。
fn setup_map(
    assets: &mut Assets,
    roster: [(u16, u8); 8],
    maps: &MapCatalog,
    map_id: u16,
) -> Result<(DungeonScene, ActiveCharacter, BTreeMap<u16, Character>)> {
    setup_players(assets,roster,maps,map_id,11,None)
}

/// 复用同一套决斗场通知和角色安装入口，可从两个席位装入各自的战斗副本。
pub(in crate::dungeon) fn setup_players(
    assets: &mut Assets, roster: [(u16,u8);8], maps: &MapCatalog, map_id:u16,
    local:u16, skill_owner:Option<(u16,u8,u8,Vec<[u8;2]>)>,
) -> Result<(DungeonScene, ActiveCharacter, BTreeMap<u16, Character>)> {
    equipped_players(assets,roster,maps,map_id,local,skill_owner,None)
}

/// 仍从对手明细安装武器，保证本地与接收席使用同一件物品的层和命中框。
fn equipped_players(
    assets:&mut Assets,roster:[(u16,u8);8],maps:&MapCatalog,map_id:u16,local:u16,
    skill_owner:Option<(u16,u8,u8,Vec<[u8;2]>)>,weapon:Option<dnf_protocol::player::EquippedItem>,
) -> Result<(DungeonScene,ActiveCharacter,BTreeMap<u16,Character>)>{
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
    let mut data = PlayerData {
        actor_id: Some(local),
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
        let (job,growth,skills)=skill_owner.as_ref().filter(|v|v.0==actor)
            .map(|v|(v.1,v.2,v.3.clone())).unwrap_or_default();
        let (_,doc)=dnf_pvf::character::Document::for_job(&assets.pvf,job)?;
        characters.insert(
            actor,
            Character {
                slot: actor,
                name: format!("角色{actor}"),
                job,
                growth,
                level: 50,
                pvp_grade: 0,
                appearance: vec![],
            },
        );
        data.details.push(CharacterDetails {
            actor_id: actor,
            experience: 0,
            // CHR 只取转职编号。觉醒位保留在 Character，不能带入基础属性表下标。
            stats: CharacterStats::new(AttributeRecord::for_level(&doc, 50, characters[&actor].grow_type())?.wire(100))?,
            equipment: weapon.iter().filter(|_|skill_owner.as_ref().is_some_and(|s|s.0==actor)).cloned().collect(),
            skills,
            creature_level: 0,
            extensions: [0; 3],
        });
    }
    let mut active = ActiveCharacter::from_assets(
        assets,
        &characters[&local],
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
            map: map_id,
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
        maps,
        &mut active,
        &characters,
        &data,
        info,
        map_id,
        0,
        0,
    )?;
    Ok((room, active, characters))
}

/// 未进地下城且队中没有魔道学者时，驱魔师的斗志表盘也要能从共用战斗资源绘制。
#[test]
fn cold_pvp_counted_gauge() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[0] = (21, 2);
    roster[1] = (11, 1);
    let priest = Some((11, 4, 0x13, vec![[89, 1]]));
    let (mut room, actor, _) = setup_players(&mut assets, roster, &maps, 50025, 11, priest)?;
    room.pvp.as_mut().unwrap().opening.age = START_MS;
    assert!(actor.player.counted_gauges().any(|g| g.red));
    let mut scene = room.scene(&mut assets, &mut font, &actor)?;
    scene.find("counted-frame-0-0")?;
    scene.render(&mut assets, &mut font, &mut Canvas::desktop()?)?;
    Ok(())
}

/// 直接进入决斗场，逐帧读取黑洞、召唤物和落地导弹共用的图集。
#[test]
fn cold_pvp_shared_skill_images() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    for (job, growth, paths) in [
        (3, 1, &[
            "passiveobject/character/mage/animation/blackhole/stay2.ani",
            "passiveobject/character/mage/animation/blackhole/stay3.ani",
        ][..]),
        (3, 2, &[
            "equipment/monster/spirit/magefireglow/stay.ani",
            "equipment/monster/spirit/magewaterglow/stay.ani",
            "monster/spirit/magefirehigheranimation/element_fire_slash1_ldodge.ani",
            "monster/soldier/particle/animation/brokenparts1.ani",
        ][..]),
        (5, 0x13, &[
            "passiveobject/character/gunner/animation/g0/missileexplanddodge.ani",
            "passiveobject/character/gunner/animation/g0/missileexplandnormal.ani",
        ][..]),
    ] {
        let mut assets = Assets::open(&root)?;
        let maps = MapCatalog::load(&assets.pvf)?;
        let mut roster = [(EMPTY, OPEN); 8];
        roster[0] = (21, 2);
        roster[1] = (11, 1);
        let owner = Some((11, job, growth, vec![]));
        setup_players(&mut assets, roster, &maps, 50025, 11, owner)?;
        for &ani in paths {
            let clip = assets.animation(ani)?;
            let mut seen = false;
            for frame in &clip.frames {
                if let Some((image, index)) = &frame.image {
                    assets.sprite(image, *index).with_context(|| format!("{ani} → {image}"))?;
                    seen = true;
                }
            }
            assert!(seen, "{ani}");
        }
    }
    Ok(())
}

/// 从 PVF 枚举实际战场，检查切换画幅时的镜头边界、反投影和扩展地砖下沿。
#[test]
fn wide_battle_maps() -> Result<()> {
    use crate::town::{TILE_WIDTH, VIEW_WIDTH, WORLD_Y_OFFSET, mobile};
    use std::path::Path;

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    // 只固定离屏场景生成雪花时读取的毫秒数，便于软件绘制与 GPU 逐帧对照。
    assets.particle_random.clock = || 0;
    let mut font = Font::new(assets.font()?)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let rules = dnf_pvf::pvp::Rules::load(&assets.pvf)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[0] = (21, 2);
    roster[1] = (11, 1);
    let dir = std::env::var_os("DNF_WIDE_CASES");
    #[cfg(not(mobile_platform))]
    mobile::configure_desktop();
    // 顺序表首项为随机选图，通知 45 实际只会交付之后的索引。
    for &id in &rules.order[1..] {
        assets.begin_frame();
        let (mut room, local, _) = setup_map(&mut assets, roster, &maps, id)?;
        let span = room.world.tiles.len() as i32 * TILE_WIDTH;
        let last = span - VIEW_WIDTH;
        let bottom = room.world.collision_map().extension_rows() as i32 * WORLD_Y_OFFSET;
        let mut heights = vec![0, bottom / 2, bottom];
        heights.dedup();
        let mut reference = BTreeMap::new();
        const NARROWEST: i32 = 844;
        for width in [NARROWEST, 854, mobile::WIDTH] {
            mobile::configure(width as u32, mobile::HEIGHT as u32);
            let mut canvas = Canvas::mobile()?;
            let mut draw = crate::dungeon::wide_effects_test::renderer(&canvas)?;
            let view = room.world.screen_view();
            assert_eq!(view.width, width, "战场 {id} 未启用宽屏");
            for &y in &heights {
                for x in [0, last / 2, last] {
                    room.world.camera = [x, y];
                    let left = (x + view.left).clamp(0, span - width);
                    for dx in [0, width / 2, width - 1] {
                        let pos = [left + dx, y, 0];
                        let point = room.world.screen_position(pos, Layer::Normal);
                        assert_eq!(point, [view.left + dx, WORLD_Y_OFFSET]);
                        assert_eq!(room.world.ground_position(point), [left + dx, y]);
                    }
                    let mut scene = room.scene(&mut assets, &mut font, &local)?;
                    for ms in [0, 1000] {
                        scene.advance(ms);
                        draw(&mut scene, &mut assets, &mut font, &mut canvas)?;
                        let name = format!("{id}-{width}-{x}-{y}-{ms}");
                        if let Some(folder) = &dir {
                            canvas.save(&Path::new(folder).join(format!("{name}.png")))?;
                        }
                        assert_eq!(room.world.camera, [x, y]);
                        for edge in [0, canvas.width - 1] {
                            let mut column = canvas.pixels[edge..].iter().step_by(canvas.width);
                            ensure!(
                                column.any(|&c| c != canvas.pixels[edge]),
                                "未绘制边列 {name}"
                            );
                        }
                        let clear = canvas.pixels.iter().filter(|&&p| p == 0x27232b).count();
                        ensure!(clear < canvas.width, "战场露底 {name} 共 {clear} 像素");
                        // 左端的视差层共用零原点。逐行核对各宽屏共有区域，避免把整幅地图横向拉伸。
                        if x == 0 {
                            let original = reference
                                .entry((y, ms))
                                .or_insert_with(|| canvas.pixels.clone());
                            for (row, old) in canvas
                                .pixels
                                .chunks_exact(canvas.width)
                                .zip(original.chunks_exact(NARROWEST as usize))
                            {
                                ensure!(row.starts_with(old), "宽屏共有像素变化 {name}");
                            }
                        }
                        // 雪地最右列的 SP17 为整块岩壁，接续行须与上方同列一致，不能透出远山。
                        if id == 50019 && y == bottom && x == last {
                            let rows = canvas.pixels.rchunks_exact(canvas.width);
                            let band = WORLD_Y_OFFSET as usize;
                            for (a, b) in rows.clone().zip(rows.skip(band)).take(band) {
                                let start = canvas.width - TILE_WIDTH as usize;
                                ensure!(a[start..] == b[start..], "雪地崖壁截断 {name}");
                            }
                        }
                    }
                }
            }
        }
        assets.finish_frame();
    }
    Ok(())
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
    let mut retained = Canvas::mobile()?;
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
            (room.world.screen_view().left + 5, 75, false),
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
            assert!(scene.pvp_protection.is_empty());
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
            let mut full = Canvas::mobile()?;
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
            let mut without = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut without)?;
            let mut changed = 0;
            for (i, (&a, &b)) in full.pixels.iter().zip(&without.pixels).enumerate() {
                if a == b {
                    continue;
                }
                changed += 1;
                assert!(
                    (x - 63..x + 63).contains(&((i % full.width) as i32 - full.ime_origin_x()))
                        && (289..331).contains(&(i / full.width))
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
    for mode in 0..=4 {
        protection_gauge_mode(mode)?;
    }
    Ok(())
}

/// 练习对手先收到挑起的 14h，再进入浮空。追击越线后蓝点仍在原列，重置浮空保护才重新定位。
#[test]
fn practice_air_marker() -> Result<()> {
    use dnf_game::character::{StateRequest, state::CharacterState};
    use dnf_protocol::{peer::HpDamagePacket, pvp::PRACTICE};

    let mut canvas = Canvas::desktop()?;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("option-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[1] = (11, 1);
    let (mut room, mut local, characters) =
        setup_players(&mut assets, roster, &maps, 50025, 11, None)?;
    let info = &mut room.pvp.as_mut().unwrap().info;
    info.state.mode = PRACTICE;
    // 常规测试房由 1 号席创建，练习房真人在 0 号席，1 号席专供本地对手。
    info.state.host = 0;
    info.seats.mode = PRACTICE;
    info.seats.changes[0] = PvpSeatInfo {
        seat: 0,
        team: 1,
        actor: 11,
    };
    info.seats.changes[1] = PvpSeatInfo {
        seat: 1,
        team: CLOSED,
        actor: EMPTY,
    };
    room.install_practice(&mut assets, &maps, &mut local, 5301, false, 0)?;
    let apc = room.combat.battle.practice_apc_mut().unwrap();
    let target = apc.identity();
    let r = &mut apc.player.runtime;
    r.regeneration_scene.pvp_elapsed_ms = Some(0);
    let maximum = r.attributes.integer("[hp max]")?;
    let start = maximum - maximum / 10;
    r.assign_hp(start, true);
    let mut samples = Vec::new();
    let mut total = 0;
    for percent in [5, 15, 20, 24, 30, 35] {
        if percent == 35 {
            room.practice_settings(&mut local, [false, true, true, true, true], 0)?;
            room.practice_settings(&mut local, [true; 5], 0)?;
        }
        let player = &mut room.combat.battle.practice_apc_mut().unwrap().player;
        let next = maximum * percent / 100;
        let applied = next - total;
        let hp = start - next;
        player.runtime.assign_hp(hp, true);
        player.runtime.record_damage_report(HpDamagePacket {
            attacker: local.player.runtime.network_identity.unwrap(),
            target,
            contact_x_bits: 0,
            contact_remaining: [0; 5],
            damage: applied,
            applied,
            hp,
            critical: false,
            additional: 0,
            response: 0,
        })?;
        if total == 0 {
            player.receive_state(&StateRequest {
                state: CharacterState::Damage,
                arguments: vec![1, 0, 0, 0, 80],
                priority: 3,
                sent: true,
            })?;
        }
        total = next;
        player.runtime.physics.axes[2].position = 75.;
        let mut scene = room.scene(&mut assets, &mut font, &local)?;
        room.draw_pvp_bars(
            &mut scene,
            &mut assets,
            &mut font,
            &local.status(),
            &characters,
            None,
            0,
        )?;
        let (frame, _, pos) = image_frame(&scene, "party-bar-1-protection-air");
        assert_eq!(frame, 9);
        let bar = scene.find("party-bar-1-hp")?.index();
        let row = scene
            .find(&format!("actor-{}-protection-air", target[1]))?
            .index();
        samples.push((
            pos,
            scene.visual_clips[&bar][2],
            scene.visual_clips[&row][2],
        ));
        scene.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(dir) = std::env::var_os("DNF_PVP_SCREENSHOTS") {
            canvas
                .save(&std::path::PathBuf::from(dir).join(format!("practice-air-{percent}.png")))?;
        }
    }
    assert!(samples.windows(2).all(|p| p[0].1 > p[1].1), "{samples:?}");
    assert_eq!(
        samples.iter().map(|s| s.2).collect::<Vec<_>>(),
        [69, 23, 1, 0, 0, 69]
    );
    let first = samples[0].0;
    assert!(samples[..5].iter().all(|s| s.0 == first), "{samples:?}");
    // 右侧血条向右缩短，重置后从上一击结束时的血量开始计算。
    assert!(samples[5].0[0] > first[0], "{samples:?}");
    Ok(())
}

/// 各模式都核对 90cn 头顶图像，只有组队和擂台额外核对血槽指示点。
fn protection_gauge_mode(mode: u8) -> Result<()> {
    use dnf_game::character::{StateRequest, state::CharacterState};
    use dnf_protocol::peer::HpDamagePacket;

    /// 以原图非透明边界检查字图紧贴底槽，检查 1:1 绘制出的中文笔画及其颜色。
    fn check_label(
        scene: &Scene, assets: &mut Assets, full: &Canvas, key: &str, frame: i32,
    ) -> Result<()> {
        let (_, _, [left, top]) = image_frame(scene, key);
        let (actual, effect, [x, y]) = image_frame(scene, &format!("{key}-label"));
        assert_eq!((actual, effect), (frame, 0));
        let label = assets.sprite(REVISION, actual)?;
        let [x, y] = [x + label.trim[0], y + label.trim[1]];
        assert_eq!(x + label.width as i32, left + 16 - 2);
        assert_eq!(y + label.height as i32 / 2, top + 4);
        let mut count = 0;
        for (i, &[r, g, b, a]) in label.pixels.iter().enumerate() {
            if a == 255 && (r | g | b) != 0 {
                let offset = (y as usize + i / label.width) * full.width
                    + (x + full.ime_origin_x()) as usize + i % label.width;
                assert_eq!(full.pixels[offset], u32::from_be_bytes([0, r, g, b]), "{key} {i}");
                count += 1;
            }
        }
        assert!(count > 0);
        Ok(())
    }

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("option-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[1] = (11, 1);
    roster[2] = (21, 2);
    let (mut room, mut local, characters) = setup(&mut assets, roster)?;
    let info = &mut room.pvp.as_mut().unwrap().info;
    info.state.mode = mode;
    info.seats.mode = mode;
    if matches!(mode, 0 | 3) {
        for seat in &mut info.seats.changes {
            if seat.actor != EMPTY { seat.team = 0; }
        }
    }
    if mode == 2 {
        room.pvp_turn(&[2, 1, 0, 2, 0], 0)?;
    }
    let large = matches!(mode, 1 | 2);
    room.world.follow_world([650, 250]);
    let mut retained = Canvas::desktop()?;
    let view = room.world.screen_view();
    let end = view.left + view.width;
    let center = view.left + view.width / 2;
    // 宽屏可显示完整的 800 列原框、292 列血槽和 122 × 53 的 VS 图像。
    assert!(view.width >= 800);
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
                // 左侧先损失约 5%，右侧先损失约 10%，落地后的保护点应分别同列和分开。
                let divisor = match (stage, i) {
                    (1, 1) => 10,
                    (2, 1) => 25,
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
            // 相隔 120 像素时仅底槽不会相交，算上左侧中文字图则应触发避让。
            let x = match (i, stage) {
                (0, _) => 215,
                (_, 3) => 335,
                _ => 425,
            };
            let [x, y] = room.world.ground_position([x, 315]);
            let z = if stage <= 2 && i == 1 { 75 } else { 0 };
            for (axis, n) in player.runtime.physics.axes.iter_mut().zip([x, y, z]) {
                axis.position = n as f32;
            }
        }
        room.shake.offset = if stage == 3 { [3, -4] } else { [0, 0] };
        let mut scene = room.scene(&mut assets, &mut font, &local)?;
        let actors = [0, 2, 2, 2, 1, 2, 0][stage];
        assert_eq!(scene.pvp_protection.len(), actors);
        let images = scene.specs.iter()
            .filter(|spec| matches!(spec, Parameters::Image(i) if i.sprite.path == REVISION))
            .count();
        let rows = if stage == 1 { 1 } else { 2 };
        assert_eq!(images, actors * rows * 3);
        room.draw_pvp_bars(&mut scene, &mut assets, &mut font, &local.status(), &characters, None, 0)?;
        if large && stage == 0 {
            assert_eq!(image_frame(&scene, "party-bar-1-team"), (5, 0, [view.left, 4]));
            assert_eq!(image_frame(&scene, "party-bar-2-team"), (6, 0, [end - 276, 4]));
            assert_eq!(image_frame(&scene, "pvp-vs"), (1, 2, [center - 61, 0]));
            let [left, top, width, _] = scene.touch_pvp_counter.unwrap();
            assert_eq!((left, top), (center - (width + 1) / 2, 53));
            for seat in [1, 2] {
                let mut layers = 0;
                for (i, ctrl) in scene.document().controls.iter().enumerate() {
                    if ctrl.name.starts_with(&format!("party-bar-{seat}-face:")) {
                        assert_eq!(scene.mirrored_animations.contains(&i), seat == 2);
                        layers += 1;
                    }
                }
                assert!(layers > 0);
            }
        }
        // 左边和右边的剩余生命相向展开，保护点与角色共用可见性，震屏不能移动 HUD。
        for (seat, actor, right) in [(1, 11, false), (2, 21, true)] {
            let visible = large && !matches!(stage, 0 | 6) && !(stage == 4 && right);
            let key = format!("party-bar-{seat}");
            assert_eq!(scene.find(&format!("{key}-damage")).is_ok(), visible);
            let target = if right { &room.others[0].active } else { &local };
            let max_hp = target.player.runtime.attributes.integer("[hp max]")?;
            for (kind, index) in [("air", 9), ("down", 8)] {
                let name = format!("{key}-protection-{kind}");
                let show = visible && (index == 9 || stage >= 2);
                assert_eq!(scene.find(&name).is_ok(), show);
                if !show { continue; }
                let (frame, _, [x, _]) = image_frame(&scene, &name);
                assert_eq!(frame, index);
                let hp = scene.find(&format!("{key}-hp"))?.index();
                let anchor = scene.states[hp].position[0];
                let px = if right { anchor + 292 - x - 4 } else { x + 4 - anchor };
                let hp_width = scene.visual_clips[&hp][2];
                // 两个点各自固定在首击对应的列，越线后仍留在已扣除的区间。
                assert_eq!(px > hp_width, stage == 5);
                let threshold = if index == 9 {
                    max_hp - max_hp / 5 - 1
                } else {
                    max_hp - max_hp / if right { 10 } else { 20 } - max_hp * 15 / 100 - 1
                };
                assert_eq!(px, threshold * 292 / max_hp, "{actor} {kind}");
            }
        }
        let mut full = Canvas::desktop()?;
        scene.render(&mut assets, &mut font, &mut full)?;
        let mut tops = Vec::new();
        for (id, x) in [(11, 215), (21, 425)] {
            if matches!(stage, 0 | 6) || (stage == 4 && id == 21) {
                continue;
            }
            let name = scene.find(&format!("actor-{id}-name"))?.index();
            let top = scene.states[name].position[1] + 16;
            tops.push(top);
            let x = if id == 21 && stage == 3 { 335 } else { x };
            let left = x + room.shake.offset[0] - 134 / 2 + 134 - 109;
            for (slot, (kind, frame)) in [("air", 6), ("down", 5)].into_iter().take(rows).enumerate() {
                let key = format!("actor-{id}-protection-{kind}");
                let y = top + slot as i32 * 21 + 6;
                assert_eq!(image_frame(&scene, &format!("{key}-base")), (3, 0, [left, y]));
                assert_eq!(image_frame(&scene, &key), (frame, 0, [left, y]));
                check_label(&scene, &mut assets, &full, &key, frame - 4)?;
                let clip = scene.visual_clips[&scene.find(&key)?.index()];
                let width = clip[2];
                assert_eq!(clip, [16, 2, width, 5]);
                let expected = match stage {
                    1 if id == 11 => 69,
                    1 => 46,
                    5 => 0,
                    _ if id == 11 => [46, 61][slot],
                    _ => [28, 67][slot],
                };
                assert!(
                    width.abs_diff(expected) <= u32::from(matches!(stage, 2..=4)),
                    "{mode} {stage} {key} {width} ≠ {expected}"
                );
                // 按源图中线逐像素比较填充终点和剩余底槽，包括越线后的整段空槽。
                let base = assets.sprite(REVISION, 3)?;
                let fill = assets.sprite(REVISION, frame)?;
                let start = (y + 4) as usize * full.width + (left + full.ime_origin_x() + 16) as usize;
                for (i, &pixel) in full.pixels[start..start + 91].iter().enumerate() {
                    let [r, g, b, a] = if i < width as usize {
                        fill.pixels[2 * fill.width + i]
                    } else {
                        base.pixels[4 * base.width + 16 + i]
                    };
                    assert_eq!(a, 255);
                    assert_eq!(pixel, u32::from_be_bytes([0, r, g, b]), "{mode} {stage} {key} {i}");
                }
            }
        }
        if stage == 3 {
            assert!(tops[0] - tops[1] >= 16 + 2 * 21);
        }
        retained.begin_frame();
        scene.render_frame(&mut assets, &mut font, &mut retained)?;
        retained.finish_frame();
        assert!(full.pixels == retained.pixels);
        if let Some(dir) = std::env::var_os("DNF_PVP_SCREENSHOTS") {
            let prefix = match mode {
                0 => "protection-individual",
                1 => "protection",
                2 => "protection-relay",
                3 => "protection-survival",
                _ => "protection-team-survival",
            };
            full.save(&std::path::PathBuf::from(dir).join(format!("{prefix}-{stage}.png")))?;
        }
        if large && stage == 5 {
            // 左侧只重置浮空，右侧只重置倒地，另一种三角的横纵坐标都应保持原值。
            let left = local.player.runtime.pvp_protection();
            let right = room.others[0].active.player.runtime.pvp_protection();
            let mut down_only = left;
            let mut air_only = right;
            down_only[0] = false;
            air_only[1] = false;
            local.player.runtime.set_pvp_protection(down_only)?;
            room.others[0].active.player.runtime.set_pvp_protection(air_only)?;
            let mut after = room.scene(&mut assets, &mut font, &local)?;
            room.draw_pvp_bars(&mut after, &mut assets, &mut font, &local.status(), &characters, None, 0)?;
            assert!(after.find("party-bar-1-protection-air").is_err());
            assert!(after.find("party-bar-2-protection-down").is_err());
            for key in ["party-bar-1-protection-down", "party-bar-2-protection-air"] {
                assert_eq!(image_frame(&after, key), image_frame(&scene, key));
            }
            if let Some(dir) = std::env::var_os("DNF_PVP_SCREENSHOTS") {
                after.render(&mut assets, &mut font, &mut full)?;
                full.save(&std::path::PathBuf::from(dir).join(format!("independent-{mode}.png")))?;
            }
            local.player.runtime.set_pvp_protection(left)?;
            room.others[0].active.player.runtime.set_pvp_protection(right)?;
        }
    }
    // 从真实地面普攻进入硬直。各模式只在头顶使用相同的橙色量表，粗槽另有触发点。
    let attacker = &mut room.others[0].active.player;
    attacker.receive_state(&StateRequest {
        state: CharacterState::NormalAttack, arguments: vec![0], priority: 0, sent: true,
    })?;
    let [x,y,_] = local.player.runtime.position();
    let contact = dnf_protocol::peer::HitPacket {
        attacker: attacker.runtime.network_identity.unwrap(),
        target: local.player.runtime.network_identity.unwrap(),
        contact_x_bits: (x as f32).to_bits(),
        contact_remaining: [y.try_into()?, 0, 10, 10, 10],
        stuck: false, random_seed: 1,
    };
    let hit = dnf_game::combat::character_hit::receive_attack_hit(
        &contact, attacker, &mut local.player, &local.rules, None,
    )?;
    assert!(hit.report.is_some_and(|report| report.applied > 0));
    local.player.apply_state_notification(None)?;
    assert_eq!(local.player.runtime.action.state, CharacterState::Knockback);
    let mut scene = room.scene(&mut assets, &mut font, &local)?;
    room.draw_pvp_bars(&mut scene, &mut assets, &mut font, &local.status(), &characters, None, 0)?;
    let key = "actor-11-protection-standing";
    assert_eq!(image_frame(&scene, key).0, 4);
    let width = scene.visual_clips[&scene.find(key)?.index()][2];
    assert!((1..=91).contains(&width));
    let point = "party-bar-1-protection-standing";
    assert_eq!(scene.find(point).is_ok(), large);
    if large {
        let (frame, _, [x, _]) = image_frame(&scene, point);
        assert_eq!(frame, 7);
        let r = &local.player.runtime;
        let max_hp = r.attributes.integer("[hp max]")?;
        let total = r.damage.reports.last().unwrap().applied;
        let target = r.hp.value - ((max_hp + 3) / 4 - total);
        assert_eq!(x + 4 - (view.left + 57), target * 292 / max_hp);
    }
    let mut full = Canvas::desktop()?;
    scene.render(&mut assets, &mut font, &mut full)?;
    check_label(&scene, &mut assets, &full, key, 0)?;
    retained.begin_frame();
    scene.render_frame(&mut assets, &mut font, &mut retained)?;
    retained.finish_frame();
    assert!(full.pixels == retained.pixels);
    if let Some(dir) = std::env::var_os("DNF_PVP_SCREENSHOTS") {
        full.save(&std::path::PathBuf::from(dir).join(format!("standing-{mode}.png")))?;
    }
    if large {
        // 独立 HP 同步不改变站立连击。血槽末端应移动，橙色指示点和头顶额度均保持不变。
        let before = image_frame(&scene, point);
        let hp = "party-bar-1-hp";
        let filled = scene.visual_clips[&scene.find(hp)?.index()][2];
        let r = &mut local.player.runtime;
        r.assign_hp(r.hp.value / 2, true);
        let mut after = room.scene(&mut assets, &mut font, &local)?;
        room.draw_pvp_bars(&mut after, &mut assets, &mut font, &local.status(), &characters, None, 0)?;
        assert!(after.visual_clips[&after.find(hp)?.index()][2] < filled);
        assert_eq!(image_frame(&after, point), before);
        assert_eq!(after.visual_clips[&after.find(key)?.index()][2], width);
        after.render(&mut assets, &mut font, &mut full)?;
        if let Some(dir) = std::env::var_os("DNF_PVP_SCREENSHOTS") {
            full.save(&std::path::PathBuf::from(dir).join(format!("standing-sync-{mode}.png")))?;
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
        let mut retained = Canvas::mobile()?;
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
                let mut full = Canvas::mobile()?;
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
    let title = assets.job_title(&characters[&11])?;
    let view = room.world.screen_view();
    let end = view.left + view.width;
    let center = view.left + view.width / 2;
    assert!(view.width >= 800);
    let mut retained = Canvas::mobile()?;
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
            let mut full = Canvas::mobile()?;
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
        if mode == 2 {
            assert_eq!(image_frame(&scene, "pvp-vs"), (1, 2, [center - 61, 0]));
        } else {
            assert!(scene.find("pvp-vs").is_err());
        }
        for (i, (actor, side)) in roster.into_iter().enumerate() {
            let key = format!("party-bar-{i}");
            let (col, row) = if team {
                (i / 2, usize::from(side - 1))
            } else {
                (i % 4, i / 4)
            };
            let (x, y) = (view.left + 4 + 160 * col as i32, 4 + 35 * row as i32);
            let image = |field: &str| image_frame(&scene, &format!("{key}-{field}"));
            let clip = |field: &str| {
                scene.visual_clips[&scene.find(&format!("{key}-{field}")).unwrap().index()]
            };
            if matches!(mode, 1 | 2) {
                let right = side == 2;
                assert!(scene.find(&format!("pvp-next-{i}")).is_err());
                if mode == 2 && i >= 2 {
                    assert!(scene.find(&format!("{key}-background")).is_err());
                    assert!(scene.find(&format!("{key}-name-{actor}")).is_err());
                    continue;
                }
                if mode == 2 {
                    assert_eq!(image("background"), (0, 0, [if right { end - 800 } else { view.left }, 4]));
                    assert_eq!(clip("background"), [if right {400} else {0}, 0, 400, 43]);
                    let x = if right { end - 349 } else { view.left + 57 };
                    assert_eq!(image("team"), if right {(6, 0, [end - 276, 4])} else {(5, 0, [view.left, 4])});
                    assert_eq!(image("hp"), (if right {10} else {9}, 0, [x, 15]));
                    assert_eq!(clip("hp"), [0, 0, 292, 17]);
                    assert_eq!(image("mp"), (11, 0, [x, 36]));
                    assert_eq!(clip("mp"), [0, 0, 292, 7]);
                    for field in ["rank", "glow", "seat"] {
                        assert!(scene.find(&format!("{key}-{field}")).is_err());
                    }
                    let name = scene.find(&format!("{key}-name-{actor}"))?.index();
                    let Parameters::Text(t) = &scene.specs[name] else { panic!() };
                    assert_eq!((t.width, t.alignment), (284, if right {2} else {0}));
                    assert_eq!(scene.states[name].text.as_deref(), Some(characters[&actor].name.as_str()));
                } else {
                    let offset = 6 + (col as i32 % 2) * 184;
                    let small_x = if right { end - offset - 184 } else { view.left + offset };
                    let row_y = 4 + (col as i32 / 2) * 35;
                    assert!(scene.find(&format!("{key}-team")).is_err());
                    assert_eq!(image("background"), (if right {23} else {16}, 0, [small_x, row_y]));
                    assert_eq!(image("hp").0, if right {21} else {19});
                    assert_eq!(image("mp").0, if right {22} else {20});
                    assert_eq!(image("rank").0, 0);
                    assert_eq!(clip("hp"), [0, 0, 139, 9]);
                    assert_eq!(clip("mp"), [0, 0, 139, 7]);
                }
                assert!(scene.find(&format!("{key}-name-{actor}")).is_ok());
                continue;
            }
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
            }
            assert!(scene.find(&format!("pvp-next-{i}")).is_err());
        }
    }
    for age in [1999, 2000, 3999, 4000] {
        room.pvp.as_mut().unwrap().opening.age = START_MS + age;
        let scene = frame(&room, &local, age as u64, &format!("title-{age}"))?;
        for (i, actor) in [(0,21), (1,11)] {
            let label = scene.find(&format!("party-bar-{i}-name-{actor}"))?.index();
            let expected = if (2000..4000).contains(&age) { &title } else { &characters[&actor].name };
            assert_eq!(scene.states[label].text.as_ref(), Some(expected));
        }
    }
    room.pvp_candidate(5)?;
    room.pvp_candidate(7)?;
    // 当前出战者不会因队友报名看见额外一排血条。轮次通知后报名标志全部清除。
    let scene = frame(&room, &local, 400, "request-400")?;
    for seat in [5, 7] {
        assert!(room.pvp_registered(seat));
        assert!(scene.find(&format!("pvp-candidate-{seat}")).is_err());
        assert!(scene.find(&format!("party-bar-{seat}-hp")).is_err());
    }
    room.pvp_death(&mut local, 0, 1, 500)?;
    room.pvp_turn(&[2, 1, 0, 2, 0], 600)?;
    let scene = frame(&room, &local, 600, "turn")?;
    assert_eq!(image_frame(&scene, "party-bar-2-team").0, 6);
    for seat in 0..8 {
        assert!(!room.pvp_registered(seat));
        assert_eq!(scene.find(&format!("party-bar-{seat}-hp")).is_ok(), matches!(seat, 1 | 2));
        assert!(scene.find(&format!("pvp-next-{seat}")).is_err());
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
    assert_eq!(image_frame(&scene, "party-bar-1-team"), (24, 0, [view.left + 1, 1]));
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
        (175, 2, [view.left + 165, 40])
    );
    assert_eq!(image_frame(&scene, "party-bar-1-dead"), (91, 0, [view.left + 6, 41]));
    assert!(scene.find("party-bar-1-seat").is_ok());
    room.pvp_revive(&mut local, 1, 1, 850)?;
    let scene = frame(&room, &local, 850, "revived")?;
    assert!(scene.find("party-bar-1-dead").is_err());
    assert!(scene.find("party-bar-3-focus").is_err());
    assert_eq!(image_frame(&scene, "party-bar-1-team"), (24, 0, [view.left + 1, 1]));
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
    assert_eq!(image_frame(&scene, "party-bar-2-focus"), (175, 2, [view.left + 165, 5]));
    assert_eq!(image_frame(&scene, "party-bar-7-seat"), (7, 0, [view.left + 190, 36]));
    assert!(scene.find("party-bar-7-rank").is_err());
    // 跟随目标阵亡，54A250 按组号和席号重新选择。原目标复活后不夺回镜头。
    room.pvp_death(&mut local, 2, 4, 950)?;
    let scene = frame(&room, &local, 950, "observer-switch")?;
    assert_eq!(image_frame(&scene, "party-bar-0-focus"), (175, 2, [view.left + 5, 5]));
    assert!(scene.find("party-bar-2-focus").is_err());
    room.pvp_revive(&mut local, 2, 1, 1000)?;
    let scene = frame(&room, &local, 1000, "observer-hold")?;
    assert_eq!(image_frame(&scene, "party-bar-0-focus"), (175, 2, [view.left + 5, 5]));
    assert!(scene.find("party-bar-2-dead").is_err());
    Ok(())
}

/// 真实 45 装图和两端穿戴。冻结、队友冰附魔、反伤和绝对追加分别走原有 2D、15、13、14。
#[test]
#[cfg(debug_assertions)]
fn equipment_duel_replay() -> Result<()> {
    use dnf_game::character::active_status::StatusAttack;
    use dnf_game::character::equipment_effects::{
        EquipmentEvent, EventContext, toggle_item_effect_test,
    };
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, EQUIPMENT_EFFECT, HIT, HP_DAMAGE, StatusObjectPacket,
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[0] = (21, 2);
    roster[1] = (11, 1);
    roster[2] = (12, 1);
    for (id, job, event, mut expected) in [
        (27098, 0, EquipmentEvent::AttackSuccess, None),
        (29119, 1, EquipmentEvent::AttackSuccess, None),
        (27547, 0, EquipmentEvent::AttackSuccess, None),
        (
            20117,
            0,
            EquipmentEvent::AttackSuccess,
            Some((StatusAttack::ABSOLUTE, 100)),
        ),
        (
            30253,
            1,
            EquipmentEvent::AttackSuccess,
            Some((StatusAttack::ABSOLUTE, 300)),
        ),
        // 46E4D7…46E4E1 的 0.01 为单精度，1000 × 20 × 0.01f 在转整数前略小于 200。
        (
            35038,
            4,
            EquipmentEvent::Hit,
            Some((StatusAttack::THORN[4], 199)),
        ),
    ] {
        let owner = Some((11, job, 0, vec![]));
        let gear = Some(dnf_protocol::player::EquippedItem {
            slot: assets.equipment()?.get(id)?.slot,
            id,
            durability: 10,
            attribute: 0,
            look: 0,
            additional: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        });
        let (mut host, mut actor, _) = equipped_players(
            &mut assets,
            roster,
            &maps,
            50025,
            11,
            owner.clone(),
            gear.clone(),
        )?;
        let (mut peer, mut victim, _) =
            equipped_players(&mut assets, roster, &maps, 50025, 21, owner, gear)?;
        for (room, local) in [(&mut host, &mut actor), (&mut peer, &mut victim)] {
            room.pvp.as_mut().unwrap().opening.age = START_MS;
            for m in std::iter::once(local).chain(room.others.iter_mut().map(|m| &mut m.active)) {
                let r = &mut m.player.runtime;
                r.set_pvp_standing_protection(false);
                r.damage.clock = || 0;
                for (axis, v) in r.physics.axes.iter_mut().zip([300., 300., 0.]) {
                    axis.position = v;
                    axis.velocity = 0.;
                }
                m.player.update(100, &Default::default(), None)?;
                assert_eq!(m.player.skill_environment.modifier.mode, 4);
            }
            room.outgoing.clear();
        }
        if id == 29119 {
            assert_eq!(actor.player.skill_environment.job, 1);
            actor.player.registered_object(
                &assets.pvf,
                20011,
                5,
                [300, 300, 0],
                true,
                100,
                None,
            )?;
            assert!(
                actor
                    .player
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 20011)
            );
        }
        let ctx = EventContext {
            target: victim.player.runtime.network_identity,
            distance: Some(100),
            damage: 1000,
            damage_known: true,
            magical: Some(false),
            ..Default::default()
        };
        let mut projectile = None;
        if id == 27098 {
            // 地裂·波动剑由目标席发送 13 和 14。控制者仅在收到主伤害后生成一份 48081。
            use dnf_protocol::peer::{HitPacket, ObjectMessage};
            let remote = &mut peer.others.iter_mut().find(|m| m.active.actor_id == 11).unwrap().active.player;
            let attacker = crate::dungeon::dispatch::absolute::wave(
                &assets.pvf, &mut actor.player, Some(remote), 1,
            )?;
            projectile = Some(attacker);
            let packet = HitPacket {
                attacker, target: [0x111, 21], contact_x_bits: 300.5f32.to_bits(),
                contact_remaining: [300, 30, 10, 10, 10], stuck: false, random_seed: 128,
            };
            let mut objects = std::mem::take(&mut remote.objects.instances);
            let object = objects.iter_mut().find(|o| o.local_identity() == attacker).unwrap();
            let hit = dnf_game::combat::character_hit::receive_attack_hit(
                &packet, remote, &mut victim.player, &actor.rules, Some(object),
            )?;
            remote.objects.instances = objects;
            let report = hit.report.context("波动剑缺少 14")?;
            assert!(report.damage > 0);
            assert!(host.receive(21, ObjectMessage::Hit(packet).message()?, &mut actor, &assets.pvf)?);
            assert_eq!(host.combat.pending_damage.len(), 1);
            assert!(host.outgoing.iter().all(|m| m.opcode != CREATE_PASSIVE_OBJECT));
            actor.player.objects.instances.clear();
            assert!(host.receive(21, report.message(), &mut actor, &assets.pvf)?);
            assert!(host.combat.pending_damage.is_empty());
            expected = Some((StatusAttack::ABSOLUTE, report.damage * 30 / 100));
        } else if id == 20117 {
            // 对手的 14 抵达后才提交中毒目标的 10% 追加，重复 14 不再派发。
            use dnf_game::character::active_status::ActiveStatus;
            assert!(actor.effects.requires_damage_report);
            host.combat.pending_damage.push(EventContext {
                target: ctx.target,
                target_statuses: vec![ActiveStatus::Poison],
                hit: Some(dnf_protocol::peer::HitPacket {
                    attacker: [0x111, 11],
                    target: [0x111, 21],
                    contact_x_bits: 300f32.to_bits(),
                    contact_remaining: [300, 30, 1, 1, 1],
                    stuck: false,
                    random_seed: 0,
                }),
                contact: Some([300, 300, 30, 1, 1, 1]),
                ..Default::default()
            });
            let hp = victim.player.runtime.hp.value - 1000;
            victim.player.runtime.assign_hp(hp, true);
            let report = dnf_protocol::peer::HpDamagePacket {
                attacker: [0x111, 11],
                target: [0x111, 21],
                contact_x_bits: 300f32.to_bits(),
                contact_remaining: [300, 30, 1, 1, 1],
                damage: 1000,
                applied: 1000,
                hp,
                critical: false,
                additional: 0,
                response: 0,
            };
            for _ in 0..2 {
                assert!(host.receive(21, report.message(), &mut actor, &assets.pvf)?);
            }
            assert!(host.combat.pending_damage.is_empty());
        } else {
            toggle_item_effect_test();
            let result = host.event(&mut actor, &assets.pvf, event, ctx, 100);
            toggle_item_effect_test();
            result?;
        }
        let mut hits = 0;
        let mut created = None;
        for m in std::mem::take(&mut host.outgoing) {
            if !matches!(m.opcode, EQUIPMENT_EFFECT | CREATE_PASSIVE_OBJECT | HIT) {
                continue;
            }
            if m.opcode == CREATE_PASSIVE_OBJECT {
                let (p, _) = StatusObjectPacket::decode_directed(&m.body)?;
                assert_eq!(p.target, [0x111, 21]);
                assert_ne!(Some(p.identity), projectile);
                created = Some((p.index, p.parameter));
            }
            if m.opcode == HIT {
                hits += 1;
            }
            let opcode = m.opcode;
            assert!(
                peer.receive(11, m, &mut victim, &assets.pvf)?,
                "{id} {opcode:X}"
            );
        }
        assert_eq!(created, expected, "{id}");
        assert_eq!(hits, usize::from(expected.is_some()));
        if id == 27547 {
            let request = victim
                .player
                .runtime
                .pending_request()
                .context("missing equipment knockback")?;
            assert_eq!(
                request.state,
                dnf_game::character::state::CharacterState::Knockback
            );
            assert_eq!(request.arguments.get(5), Some(&1));
        } else if expected.is_some() {
            let mut delivered = 0;
            for m in std::mem::take(&mut peer.outgoing)
                .into_iter()
                .filter(|m| m.opcode == HP_DAMAGE)
            {
                assert!(host.receive(21, m, &mut actor, &assets.pvf)?);
                delivered += 1;
            }
            assert_eq!(delivered, 1, "{id}");
            let remote = &host
                .others
                .iter()
                .find(|m| m.active.actor_id == 21)
                .unwrap()
                .active;
            assert_eq!(
                remote.player.runtime.hp.value,
                victim.player.runtime.hp.value
            );
        } else {
            for (room, local) in [(&host, &actor), (&peer, &victim)] {
                for m in std::iter::once(local).chain(room.others.iter().map(|m| &m.active)) {
                    let effects = &m.player.runtime.resources.enchantments;
                    assert_eq!(
                        effects.len(),
                        usize::from(m.actor_id != 21),
                        "{}",
                        m.actor_id
                    );
                    if let Some(e) = effects.first() {
                        assert!(e.active(59999));
                        assert!(!e.active(60101));
                    }
                }
            }
        }
    }
    Ok(())
}

/// 以远端席位实际换装，核对称号、主体前气球、段位显示和伪装共用的决斗场绘制路径。
#[test]
fn equipment_title_pvp() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[0] = (21, 2);
    roster[1] = (11, 1);
    let (mut room, local, _) = setup(&mut assets, roster)?;
    room.pvp.as_mut().unwrap().opening.age = START_MS;
    let mut canvas = Canvas::desktop()?;
    let [wx, wy] = room.world.ground_position([335, 310]);
    let mut previous = None;
    for (worn, rank, hidden, alpha) in [
        (true, false, false, 255),
        (true, true, false, 100),
        (true, false, true, 0),
        (true, false, false, 255),
        (false, false, false, 255),
    ] {
        let member = room
            .others
            .iter_mut()
            .find(|m| m.active.actor_id == 21)
            .unwrap();
        let mut ch = member.view.character.clone();
        ch.appearance.clear();
        if worn {
            ch.appearance.push(dnf_protocol::Appearance {
                slot: 10,
                item: 26070,
                look: 0,
                attribute: 0,
                enchant: 0,
            });
        }
        let player = &mut member.active.player;
        member.view.refresh_appearance(&mut assets, player, &ch)?;
        for (axis, n) in player.runtime.physics.axes.iter_mut().zip([wx, wy, 30]) {
            axis.position = n as f32;
        }
        player.effects.camouflaged = hidden;
        player.effects.equipment_alpha = Some(alpha);
        assets.show_rank = rank;
        let mut scene = room.scene(&mut assets, &mut font, &local)?;
        if let Some(old) = &previous {
            scene.inherit_animations(old)?;
        }
        let title = scene.find("actor-21-title-26070");
        assert_eq!(title.is_ok(), worn && !hidden);
        assert!(scene.find("actor-11-title-26070").is_err());
        if let Ok(id) = title {
            assert_eq!(scene.state(id)?.visible, !rank);
            let name = scene.find("actor-21-name")?;
            assert!(scene.state(id)?.position[1] < scene.state(name)?.position[1]);
            assert_eq!(scene.find("actor-21-rank").is_ok(), rank);
        }
        let balloon = scene.find("actor-21-title-balloon-6");
        assert_eq!(balloon.is_ok(), worn);
        if let Ok(id) = balloon {
            assert_eq!(scene.states[id.index()].animation_alpha, Some(alpha));
            assert_eq!(scene.state(id)?.visible, alpha != 0);
        }
        canvas.begin_frame();
        scene.render(&mut assets, &mut font, &mut canvas)?;
        canvas.finish_frame();
        if let Ok(id) = scene.find("actor-21-title-26070") {
            assert_eq!(
                scene.state(id)?.animation.as_ref().unwrap().elapsed_ms,
                scene.elapsed_ms()
            );
        }
        scene.advance(115);
        previous = Some(scene);
    }
    Ok(())
}
