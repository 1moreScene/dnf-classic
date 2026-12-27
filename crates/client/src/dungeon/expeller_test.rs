//! 天空之城驱逐者用原 MAP 行和客户端绘制器验证入场、穿戴和分段卸装。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_protocol::{dungeon::MapInfo, party::Party};

/// 将玩家放在原版矩形内，接收端依靠本地时钟起身，避免 AI 选招影响装备像素。
pub(super) fn approach(room: &mut DungeonScene, active: &mut ActiveCharacter) {
    let battle = &mut room.combat.battle;
    battle.install_control(
        active.actor_id,
        Some(Party {
            id: 1,
            members: [Some(11), Some(active.actor_id), None, None],
            title: 0,
            capacity: 2,
            leader: 0,
        }),
        0,
    );
    let [x, y, _] = battle.monsters[0].position();
    let r = &mut active.player.runtime;
    r.attack_enabled = false;
    r.hit_enabled = false;
    for (axis, n) in r.physics.axes.iter_mut().zip([x - 110, y, 0]) {
        axis.position = n as f32;
    }
    room.world.follow_world([x, y]);
}

/// 不直接修改怪物状态和动画，按真实房间战斗更新和图形粒子推进顺序执行。
pub(super) fn step(
    room: &mut DungeonScene,
    active: &mut ActiveCharacter,
    assets: &Assets,
    now: i32,
) -> Result<()> {
    active.player.runtime.resources.now_ms = now;
    room.combat
        .battle
        .update(&mut active.player, room.world.collision_map(), now, &[])?;
    active.player.advance_particles(&assets.pvf)
}

/// 保留角色与地图，仅移走当次要验证的绘制层，核对左右朝向的最终差分和局部重绘。
fn capture(
    room: &mut DungeonScene,
    active: &ActiveCharacter,
    assets: &mut Assets,
    font: &mut Font,
    out: &std::path::Path,
    phase: &str,
    hp: i32,
) -> Result<()> {
    let mut reused = Canvas::new(640, 480)?;
    for right in [true, false] {
        room.combat.battle.monsters[0].right = right;
        let m = &room.combat.battle.monsters[0];
        let [owner, uid] = m.identity();
        let index = m.info.monster_index;
        let body = m.body_layer();
        let offset = if hp == 20 { 40 } else { 0 };
        assert_eq!(m.animation.image_position_offset, [0, offset]);
        let mut view = room.scene(assets, font, active)?;
        let mut controls = vec![];
        for (n, path) in m.layers().iter().enumerate() {
            let id = view.find(&format!("mob-{owner}-{uid}-{n}"))?;
            let i = id.index();
            let removed = hp <= 75
                && (path.contains("headanimation/") || path.contains("headendanimation/"))
                || hp <= 50 && path.contains("rightarmanimation/")
                || hp <= 20 && path.contains("leganimation/");
            assert_eq!(view.states[i].visible, !removed, "{index} {phase} {path}");
            if removed {
                continue;
            }
            assert_eq!(view.mirrored_animations.contains(&i), !right);
            let p = view.players[i].as_ref().unwrap();
            if n == body {
                assert_eq!(p.state.frame, m.animation.frame.unwrap());
            }
            assert_eq!(
                p.visual().position[1],
                p.clip.frames[p.state.frame].position[1] + offset
            );
            if n != body || m.layers().len() == 1 {
                controls.push(id);
            }
        }
        let mut full = Canvas::new(640, 480)?;
        view.render(assets, font, &mut full)?;
        reused.begin_frame();
        view.render_frame(assets, font, &mut reused)?;
        reused.finish_frame();
        assert!(full.pixels == reused.pixels);
        // 对照裁剪边界，比较穿过主体中心的左半幅与全画布。
        let x = room.world.screen_position(m.position(), Layer::Normal)[0];
        assert!((1..640).contains(&x));
        let mut clipped = Canvas::new(640, 480)?;
        clipped.clip(Some([0, 0, x, 480]));
        view.render(assets, font, &mut clipped)?;
        for (a, b) in clipped
            .pixels
            .chunks_exact(640)
            .zip(full.pixels.chunks_exact(640))
        {
            assert!(a[..x as usize] == b[..x as usize]);
        }
        let file = out.join(format!(
            "{index}-{phase}-{}.png",
            if right { "right" } else { "left" }
        ));
        if file.exists() {
            std::fs::remove_file(&file)?;
        }
        full.save(&file)?;
        if hp < 100 || phase == "hit" {
            let mut hidden = Canvas::new(640, 480)?;
            let mut fragments = vec![];
            for (n, p) in active.player.particles.particles.iter().enumerate() {
                if let dnf_game::particle_scene::Visual::Animation(path, _) = &p.visual
                    && path.contains("/brokenparts")
                {
                    assert_eq!(
                        path.ends_with("brokenparts3.ani"),
                        index == 701,
                        "{index} {path}"
                    );
                    let id = view.find(&format!("action-test-particle-{}-{n}", active.actor_id))?;
                    view.states[id.index()].visible = false;
                    fragments.push(id);
                }
            }
            assert!(!fragments.is_empty(), "{index} {phase} missing particles");
            view.render(assets, font, &mut hidden)?;
            assert!(
                full.pixels != hidden.pixels,
                "{index} {phase} no visible particles"
            );
            for id in fragments {
                view.states[id.index()].visible = true;
            }
        }
        for id in controls {
            view.states[id.index()].visible = false;
        }
        let mut hidden = Canvas::new(640, 480)?;
        view.render(assets, font, &mut hidden)?;
        assert!(
            full.pixels != hidden.pixels,
            "{index} {phase} no visible layers"
        );
    }
    Ok(())
}

/// 像素比对和窗口负载测试共用原地图放置行、装备与角色位置。
pub(super) fn setup(
    assets: &mut Assets,
    maps: &MapCatalog,
    map: u16,
    row: u8,
    index: u16,
) -> Result<(DungeonScene, ActiveCharacter)> {
    let nearby = map == 2203;
    let spine = matches!(map, 4004 | 4037);
    let palace=map==2408;
    let bloodhell = matches!(map, 6017 | 6018);
    let (mut scene, mut active) =
        benchmark_room::setup_monsters(assets, 0, 1, if spine { (4,26) } else if bloodhell { (4, 27) } else { (3, if palace {15} else if nearby { 14 } else { 17 }) })?;
    let source = &maps.maps[&map];
    let room = scene.entry.loading_room()?;
    room.map_index = map;
    room.gates.clear();
    room.collision = dnf_game::world::CNRDMap::load(&assets.pvf, &source.path, &source.map)?;
    let MapInfo::Create(data) = &mut room.start.info else {
        unreachable!()
    };
    data.map_index = map;
    let info = &mut data.monsters[0];
    info.monster_index = source
        .map
        .dungeon
        .placement(row)
        .unwrap()
        .index
        .try_into()?;
    assert_eq!(info.monster_index, index);
    info.list_index = row;
    info.monster_level = if spine {37} else if bloodhell {39} else if palace {30} else {27};
    info.monster_type = if matches!(index,702|3000|3002|1043) { 3 } else { 0 };
    scene.world = MapScene::load_dungeon(assets, maps, room)?;
    scene.combat = combat::RoomCombat::load(assets, maps, room, false, 0)?;
    approach(&mut scene, &mut active);
    Ok((scene, active))
}

/// 同一组动作按各自声明加载。普通驱逐者与斧之驱逐者另外检查三次 HP 阶段。
#[test]
fn skycastle_expeller_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = root.join("artifacts/expeller-visual/render");
    std::fs::create_dir_all(&out)?;
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    for (map, row, index, count) in [
        (2203, 0, 700, 7),
        (2203, 2, 701, 7),
        (2203, 6, 702, 8),
        (4605, 0, 704, 7),
        (4605, 2, 705, 7),
        (4607, 5, 50063, 8),
    ] {
        let nearby = map == 2203;
        let (mut scene, mut active) = setup(&mut assets, &maps, map, row, index)?;
        let delay = if nearby { 2000 } else { 0 };
        step(&mut scene, &mut active, &assets, 0)?;
        if nearby {
            step(&mut scene, &mut active, &assets, delay - 1)?;
            assert!(scene.combat.battle.monsters[0].animation.is_paused());
        }
        for (t, phase, frame) in [(0, "start", 0), (1600, "middle", 8), (2399, "end", 11)] {
            step(&mut scene, &mut active, &assets, delay + t)?;
            let m = &scene.combat.battle.monsters[0];
            assert_eq!(m.layers().len(), 1, "{index} {:?}", m.layers());
            assert!(m.layers()[0].ends_with("wakeup.ani"));
            assert_eq!(m.animation.frame, Some(frame), "{index} {phase}");
            capture(
                &mut scene,
                &active,
                &mut assets,
                &mut font,
                &out,
                phase,
                100,
            )?;
        }
        let awake = delay + 2400;
        step(&mut scene, &mut active, &assets, awake)?;
        assert_eq!(
            scene.combat.battle.monsters[0].layers().len(),
            count,
            "{index}"
        );
        capture(
            &mut scene,
            &active,
            &mut assets,
            &mut font,
            &out,
            "awake",
            100,
        )?;
        if index == 705 {
            // 80FA2E 的碎片跟随一次实际 13h 受击回调，不消耗护甲槽。
            let m = &scene.combat.battle.monsters[0];
            let [x, y, _] = m.position();
            let r = &mut active.player.runtime;
            r.attack_enabled = true;
            r.resources.motions.attack.attack_enemy = true;
            let packet = dnf_protocol::peer::HitPacket {
                attacker: r.network_identity.unwrap(),
                target: m.identity(),
                contact_x_bits: (x as f32).to_bits(),
                contact_remaining: [y.try_into()?, 50, 10, 10, 10],
                random_seed: 0,
                stuck: false,
            };
            assert!(
                scene
                    .combat
                    .battle
                    .receive_hit(&mut active.player, packet)?
            );
            active.player.runtime.attack_enabled = false;
            step(&mut scene, &mut active, &assets, awake + 45)?;
            capture(
                &mut scene,
                &active,
                &mut assets,
                &mut font,
                &out,
                "hit",
                100,
            )?;
        }
        if matches!(index, 700 | 701) {
            for (dt, hp, phase) in [(100, 75, "head"), (200, 50, "arm"), (300, 20, "legs")] {
                let m = &mut scene.combat.battle.monsters[0];
                m.hp = m.max_hp() * hp / 100;
                step(&mut scene, &mut active, &assets, awake + dt)?;
                step(&mut scene, &mut active, &assets, awake + dt + 45)?;
                capture(&mut scene, &active, &mut assets, &mut font, &out, phase, hp)?;
            }
        }
    }
    Ok(())
}
