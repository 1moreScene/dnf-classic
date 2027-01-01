//! 使用利库天井原图和角色受击框，区分下落的攻击物件与破碎后的纯显示粒子。
use super::*;
use dnf_game::particle_scene::Visual;

/// 两台投石车同时选点。闪避后原地只碎一次，留在落点时应在触地前扣血。
#[test]
fn ridge_snowball_solo() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    for dodge in [true, false] {
        let (mut scene, mut actor) = room_fixture_test::setup_monsters(&mut assets, 0, 1, (6, 42))?;
        // 保留 9001 第一行的班图战士，让 8128 栅栏在两轮射击期间保持关闭。
        let MapInfo::Create(info) = &mut scene.entry.loading_room()?.start.info else {
            anyhow::bail!("缺少利库天井房间创建记录")
        };
        info.map_index = 9001;
        info.monsters[0].monster_index = maps.maps[&9001]
            .map
            .dungeon
            .placement(0)
            .unwrap()
            .index
            .try_into()?;
        load_object_room(&mut scene, &actor, &mut assets, &maps, 9001)?;
        scene.combat =
            combat::RoomCombat::load(&mut assets, &maps, scene.entry.loading_room()?, false, 0)?;
        scene.combat.battle.install_control(actor.actor_id, None, 0);
        let r = &mut actor.player.runtime;
        r.attributes.set_base("[stuck resistance]", -100000)?;
        for (axis, n) in r.physics.axes.iter_mut().zip([610, 520, 0]) {
            axis.position = n as f32;
        }
        let initial = r.hp.value;
        let start = r.resources.now_ms;
        actor.player.particles.set_effect_rate(2);
        scene.world.follow_world([610, 520]);
        let mut warned = false;
        let mut falling = false;
        let mut shattered = None;
        let mut next_shot = false;
        let mut last_z = 400;
        for dt in [0, 4999].into_iter().chain((5000..=17000).step_by(20)) {
            let now = start + dt;
            let r = &mut actor.player.runtime;
            r.resources.now_ms = now;
            if dodge && warned {
                r.physics.axes[0].position = 760.;
            }
            scene.update_auras(&mut actor, &assets.pvf, now)?;
            let p = &mut actor.player;
            p.objects.advance_on_map(
                now,
                p.runtime.position(),
                true,
                Some(scene.world.collision_map()),
            )?;
            let count = |index| {
                p.objects
                    .instances
                    .iter()
                    .filter(|o| !o.dead && o.definition.index == index)
                    .count()
            };
            if count(8105) != 0 {
                assert!(warned && shattered.is_none());
                assert_eq!(count(8105), 2);
                for ball in p
                    .objects
                    .instances
                    .iter()
                    .filter(|o| o.definition.index == 8105)
                {
                    let [x, y, z] = ball.position();
                    assert_eq!([x, y], [610, 520]);
                    assert_eq!(ball.attack_boxes(), [[-16, -10, -2, 36, 20, 38]]);
                    assert_eq!(ball.attack.as_ref().unwrap().damage, 400.);
                    assert!(ball.target_controlled_field() && ball.attacks_field_target(0));
                    assert!(z > 0 && z <= last_z);
                    if !falling {
                        assert_eq!(z, 400);
                    }
                    last_z = z;
                }
                falling = true;
            }
            scene.attack_members(&mut actor, &assets.pvf)?;
            actor.player.advance_particles(&assets.pvf)?;
            scene.collect_objects(&mut actor)?;
            let p = &actor.player;
            let markers = p
                .objects
                .instances
                .iter()
                .filter(|o| !o.dead && o.definition.index == 48012)
                .count();
            if markers > 0 {
                assert_eq!(markers, 2);
                if let Some(at) = shattered {
                    // 上一批碎雪消失后，投石车应重新瞄准移动后的角色。
                    assert!(now - at > 2000);
                    for marker in p
                        .objects
                        .instances
                        .iter()
                        .filter(|o| !o.dead && o.definition.index == 48012)
                    {
                        assert_eq!(marker.position(), [if dodge { 760 } else { 610 }, 520, 0]);
                    }
                    next_shot = true;
                    break;
                }
                assert!(!falling);
                warned = true;
            }
            let shards = p.particles.particles.iter().filter(|s| {
                matches!(&s.visual, Visual::Animation(path, _) if path.ends_with("/snowballdestroy.ani"))
            }).collect::<Vec<_>>();
            if !shards.is_empty() && shattered.is_none() {
                assert!(falling);
                assert_eq!(shards.len(), 2);
                assert!(
                    p.objects
                        .instances
                        .iter()
                        .all(|o| o.dead || o.definition.index != 8105)
                );
                for s in &shards {
                    assert_eq!(s.document.life, Some(1000));
                    assert_eq!(s.motion.spawn.position[2] == 0., dodge);
                }
                assert_eq!(p.runtime.hp.value < initial, !dodge);
                shattered = Some(now);
            }
            if let Some(at) = shattered {
                let age = now - at;
                assert_eq!(
                    shards.len(),
                    if age < 1000 { 2 } else { 0 },
                    "碎雪经过 {age} ms"
                );
                assert_eq!(
                    p.particles.generator_count(),
                    0,
                    "碎雪经过 {age} ms，躲避 {dodge}"
                );
                if dodge && age == 200 {
                    assert_eq!(p.particles.particles.len(), shards.len());
                    let mut full = Canvas::desktop()?;
                    let mut base = Canvas::desktop()?;
                    scene.scene(&mut assets, &mut font, &actor)?.render(
                        &mut assets,
                        &mut font,
                        &mut full,
                    )?;
                    let particles = std::mem::take(&mut actor.player.particles.particles);
                    scene.scene(&mut assets, &mut font, &actor)?.render(
                        &mut assets,
                        &mut font,
                        &mut base,
                    )?;
                    actor.player.particles.particles = particles;
                    assert!(full.pixels != base.pixels, "破碎动画未绘制");
                }
            }
        }
        assert!(next_shot);
        if dodge {
            assert_eq!(actor.player.runtime.hp.value, initial);
        }
    }
    Ok(())
}
