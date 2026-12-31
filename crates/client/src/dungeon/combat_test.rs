use dnf_game::character::input::LogicalKey;

/// 真实怪物主体和装备同步后，左右朝向各绘制一次，对照关闭霸体的同帧像素。
#[test]
fn monster_armor_pixels() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    use dnf_game::character::action_effects::ArmorFrame;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut dungeon, mut active) = super::room_fixture_test::setup(&mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    for right in [true, false] {
        let m = &mut dungeon.combat.battle.monsters[0];
        m.animation.advance(0)?;
        m.right = right;
        m.armor = Some(ArmorFrame { scale_delta: 0., color: [255, 0, 0], hit_offset: None });
        let [x, y, _] = m.position();
        dungeon.world.follow_world([x, y]);
        let mut scene = dungeon.scene(&mut assets, &mut font, &mut active)?;
        assert_eq!(scene.actor_effects.len(), 1);
        let mut with = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut with)?;
        scene.actor_effects.clear();
        let mut without = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut without)?;
        assert!(with.pixels.iter().zip(&without.pixels).any(|(a, b)| a != b));
    }
    Ok(())
}

/// 7D6281 只改变 HitRapid 实例。用原动画和怪物附层消费者检查两侧逐帧缩放、色值与实绘像素。
#[test]
fn fighter_nen_flower_hit_scale() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    use dnf_game::{animation::AnimationClip, passive_object::AttachedAnimation};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("nen-skill-resources.json")?;
    let (mut dungeon, mut active) = super::room_fixture_test::setup(&mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let path = "monster/fighter/animation/nenflower/hitrapid.ani";
    let ani = dnf_pvf::ani::Animation::parse_for_playback(&assets.pvf.read(path)?)?;
    let mut clock = dnf_game::global::animation::CreateAnimation(std::sync::Arc::new(AnimationClip::from_animation(&ani)?), 0)?;
    clock.advance(80)?;
    clock.rgb_override = Some([255, 255, 128]);
    let m = &mut dungeon.combat.battle.monsters[0];
    m.animation.advance(0)?;
    let [x, y, _] = m.position();
    let [owner, uid] = m.identity();
    let n = m.attached.len();
    m.attached.push((AttachedAnimation {
        offset: [0; 2], scale: 1., ground: false, path: path.into(), clock, layer: 11,
    }, [0, -33]));
    dungeon.world.follow_world([x, y]);
    for right in [false, true] {
        let mut frames = Vec::new();
        for scale in [0.8, 1.2] {
            let m = &mut dungeon.combat.battle.monsters[0];
            m.right = right;
            m.attached[n].0.scale = scale;
            let mut scene = dungeon.scene(&mut assets, &mut font, &mut active)?;
            let id = scene.find(&format!("mob-sub-{owner}-{uid}-{n}"))?;
            let player = scene.players[id.index()].as_ref().unwrap();
            let (frame, image) = player.drawing_frame(!right);
            assert!(image.is_some());
            assert_eq!(frame.scale, [if right { scale } else { -scale }, scale]);
            assert_eq!(scene.states[id.index()].animation_rgb, Some([Some(255), Some(255), Some(128)]));
            let mut canvas = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            frames.push(canvas.pixels);
        }
        assert!(frames[0] != frames[1], "HitRapid scale had no effect right={right}");
    }
    Ok(())
}

/// 61508 的武器由 ACT 附加。实际推进待机并分别核对左右朝向的武器像素。
#[test]
fn monster_action_pixels() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut dungeon, mut active) = super::room_fixture_test::setup(&mut assets, 0)?;
    // 夹具不预挂职业包，验证进图后即可解码动作附层、光环主体和受体粒子。
    for path in [
        "sprite/character/swordman/effect/chargecrash/charge.img",
        "sprite/character/swordman/effect/illusionslash/slash.img",
        "sprite/character/mage/effect/bellatrix/supergirl_change_glows.img",
        "sprite/common/etc/auramaster.img",
        "sprite/common/etc/iceauraminionparticle.img",
    ] {
        assert!(assets.sprite_count(path)? > 0, "{path}");
    }
    let mut font = Font::new(assets.font()?)?;
    let mut maps = MapCatalog::load(&assets.pvf)?;
    let room = dungeon.entry.loading_room()?;
    let MapInfo::Create(data) = &mut room.start.info else { unreachable!() };
    maps.maps.get_mut(&room.map_index).unwrap().map.dungeon.monsters[0].index = 61508;
    data.monsters[0].monster_index = 61508;
    let mut battle = Battle::load(&assets.pvf, &maps, room, false, 0)?;
    battle.install_control(active.actor_id, None, 0);
    battle.update(&mut active.player, dungeon.world.collision_map(), 0, &[])?;
    dungeon.combat.battle = battle;
    for right in [true, false] {
        let m = &mut dungeon.combat.battle.monsters[0];
        assert_eq!(m.attached.len(), 1);
        assert!(m.attached[0].0.path.ends_with("/weapon/stay_wp.ani"));
        m.right = right;
        let [x, y, _] = m.position();
        dungeon.world.follow_world([x, y]);
        let [owner, id] = m.identity();
        let mut scene = dungeon.scene(&mut assets, &mut font, &mut active)?;
        let mut with = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut with)?;
        let control = scene.find(&format!("mob-sub-{owner}-{id}-0"))?;
        scene.set_alpha(control, 0)?;
        let mut without = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut without)?;
        assert!(with.pixels != without.pixels, "right={right}");
    }
    Ok(())
}

/// 复用洛兰的可见出生点，分别移除所有装备层，检查正反方向上主体以外的可见像素。
#[test]
fn monster_equipment_pixels() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut dungeon, mut active) = super::room_fixture_test::setup(&mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let mut maps = MapCatalog::load(&assets.pvf)?;
    for (index, count) in [(11, 3), (15, 6), (21, 5), (31, 5), (402, 2), (700, 7), (760, 6)] {
        let room = dungeon.entry.loading_room()?;
        let MapInfo::Create(data) = &mut room.start.info else { unreachable!() };
        maps.maps.get_mut(&room.map_index).unwrap().map.dungeon.monsters[0].index = i32::from(index);
        data.monsters[0].monster_index = index;
        dungeon.combat.battle = Battle::load(&assets.pvf, &maps, room, false, 0)?;
        // 摩根起身时用独立的附加动作，站立后才应绘制构造器装配的服装。
        if index == 402 {
            let m = &mut dungeon.combat.battle.monsters[0];
            m.state = dnf_game::dungeon::battle::State::Waiting;
            let clip = assets.game_animation(&m.layers()[m.body_layer()])?;
            m.animation = dnf_game::global::animation::CreateAnimation(clip, 0)?;
        }
        // 11 的第二个攻击只有五帧牛角，身体有六帧。模拟进入主体末帧。
        if index == 11 {
            let m = &mut dungeon.combat.battle.monsters[0];
            m.state = dnf_game::dungeon::battle::State::Attack(1);
            let clip = assets.game_animation(&m.layers()[m.body_layer()])?;
            assert_eq!(clip.frames.len(), 6);
            m.animation = dnf_game::global::animation::CreateAnimation(clip, 0)?;
            m.animation.seek_to_frame(5, 0)?;
        }
        // 驱逐者先播独立的起身 ANI，结束后才穿上构造器登记的六件装备。
        let now = if index == 700 {
            super::expeller_test::approach(&mut dungeon, &mut active);
            for t in [0, 2000, 4400] {
                super::expeller_test::step(&mut dungeon, &mut active, &assets, t)?;
            }
            4400
        } else { 0 };
        for right in [true, false] {
            let m = &mut dungeon.combat.battle.monsters[0];
            m.animation.advance(now)?;
            m.right = right;
            let [x, y, _] = m.position();
            dungeon.world.follow_world([x, y]);
            let id = m.identity();
            let body = m.body_layer();
            assert_eq!(m.layers().len(), count, "MOB {index} {:?}", m.layers());
            let mut scene = dungeon.scene(&mut assets, &mut font, &mut active)?;
            let mut with = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut with)?;
            for n in 0..count {
                if n != body {
                    let control = scene.find(&format!("mob-{}-{}-{n}", id[0], id[1]))?;
                    scene.set_alpha(control, 0)?;
                }
            }
            let mut without = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut without)?;
            assert!(with.pixels != without.pixels, "MOB {index} right={right}");
        }
    }
    Ok(())
}

/// 在原 6206 的第三条 MAP 出生点绘制市政厅，单独隐藏出怪附层和召唤物，检查可见像素。
#[test]
fn city_hall_pixels() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    use super::room_fixture_test::{ASTRAY_THIEF, setup_monsters};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut dungeon, mut active) = setup_monsters(&mut assets, 0, 1, ASTRAY_THIEF)?;
    let mut font = Font::new(assets.font()?)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let room = dungeon.entry.loading_room()?;
    room.map_index = 6206;
    room.start.position = [2, 1];
    room.gates.clear();
    let entry = &maps.maps[&room.map_index];
    room.collision = dnf_game::world::CNRDMap::load(&assets.pvf, &entry.path, &entry.map)?;
    let MapInfo::Create(data) = &mut room.start.info else { unreachable!() };
    data.map_index = room.map_index;
    let row = &mut data.monsters[0];
    row.list_index = 2;
    row.monster_index = entry.map.dungeon.placement(2).context("missing 6206 gate")?.index.try_into()?;
    row.monster_level = 51;
    dungeon.world = MapScene::load_dungeon(&mut assets, &maps, room)?;
    dungeon.combat.battle = Battle::load(&assets.pvf, &maps, room, false, 0)?;
    dungeon.combat.battle.install_control(active.actor_id, None, 0);
    dungeon.world.follow_world([875, 151]);
    // 8742C0 在首次普通 AI 时刻启动 +3060，保持攻击后 300ms、700ms 两次采样。
    for now in [0, 334, 2335, 2635, 3035] {
        active.player.runtime.resources.now_ms = now;
        let battle = &mut dungeon.combat.battle;
        if now == 3035 {
            battle.monsters[0].confirm_death()?;
        }
        let map = dungeon.world.collision_map();
        battle.update(&mut active.player, map, now, &[])?;
        battle.resolve_monster_summons(
            &assets.pvf, map, &mut active.player, &mut dungeon.combat.deaths.scene, now,
        )?;
        dungeon.combat.deaths.advance(now, active.player.particles.quality)?;
        if now < 2635 { continue; }
        if now == 3035 {
            assert_eq!(battle.monsters.len(), 16);
            assert!(!dungeon.room_clear(&active));
        }
        for right in [true, false] {
            let mut names = vec![];
            for m in &mut dungeon.combat.battle.monsters {
                m.right = right;
                let [owner, uid] = m.identity();
                if now == 2635 {
                    names.push(format!("mob-sub-{owner}-{uid}-0"));
                } else if !m.is_map_monster() {
                    names.extend((0..m.layers().len()).map(|i| format!("mob-{owner}-{uid}-{i}")));
                }
            }
            let mut scene = dungeon.scene(&mut assets, &mut font, &mut active)?;
            let mut with = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut with)?;
            for name in names {
                let id = scene.find(&name)?;
                scene.set_alpha(id, 0)?;
            }
            let mut without = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut without)?;
            assert!(with.pixels != without.pixels, "now={now} right={right}");
            if now == 3035 {
                use dnf_game::particle_scene::Visual;
                let parts = &dungeon.combat.deaths.scene.particles;
                let index = parts.iter().position(|p| {
                    matches!(&p.visual, Visual::Animation(path, _) if path.ends_with("cityhallgate_destroyed.ani"))
                }).context("missing city hall remains")?;
                let id = scene.find(&format!("monster-death-{index}"))?;
                scene.set_alpha(id, 0)?;
                let mut bare = Canvas::desktop()?;
                scene.render(&mut assets, &mut font, &mut bare)?;
                assert!(without.pixels != bare.pixels, "remains right={right}");
            }
        }
    }
    Ok(())
}
