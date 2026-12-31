//! 盖波加之拳的触屏输入与全画布、局部重绘。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_game::character::{
    attribute_record::AttributeRecord, movement::MovementDirection, state::CharacterState,
};
use dnf_protocol::player::CharacterStats;
use std::path::Path;

/// 使用正式入场和 EQU 属性安装，镜头及地图沿用洛兰的初始房间。
pub(super) fn setup(assets: &mut Assets, right: bool) -> Result<(DungeonScene, ActiveCharacter)> {
    let (job, weapon) = (2, 31337);
    assets.particle_random = dnf_game::particle_scene::ParticleRandom {
        clock: || 0,
        ..Default::default()
    };
    let (mut room, old) = benchmark_room::setup_monsters(assets, 0, 0, benchmark_room::LORIEN)?;
    let mut ch = room.view.character.clone();
    ch.job = job;
    ch.growth = 0x13;
    ch.level = 60;
    ch.appearance = dnf_protocol::default_appearance(job)?;
    let gun = ch
        .appearance
        .iter_mut()
        .find(|v| v.slot == 9)
        .context("missing gun")?;
    gun.item = weapon;
    gun.look = weapon;
    let mut details = room_fixture_test::swordman_details(assets, old.actor_id, 60)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, job)?;
    details.stats =
        CharacterStats::new(AttributeRecord::for_level(&doc, 60, ch.grow_type())?.wire(100))?;
    details.skills = vec![[63, 5], [67, 1], [68, 1]];
    details.equipment[0].id = weapon;
    details.equipment[0].look = weapon;
    details.equipment[0].durability = 1;
    let mut active = ActiveCharacter::enter(assets.equipment()?, &assets.pvf, &ch, &details, 0)?;
    room.combat.battle.install_control(active.actor_id, None, 0);
    let [x, y] = room.world.ground_position([420, 340]);
    room.world.follow_world([x, y]);
    let p = &mut active.player;
    p.runtime.controlling = true;
    p.runtime.physics.locally_controlled = true;
    p.runtime.damage.clock = || 0;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    assert!(p.runtime.teleport(room.world.collision_map(), [x, y, 0]));
    p.runtime.skill_input.entries[0] = Some(67);
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 5,
            ..Default::default()
        });
    p.particles.quality = 2;
    p.objects
        .install_scene([0x111, active.actor_id], false, [].into());
    room.view = ActorView::prepare(assets, p, ch)?;
    Ok((room, active))
}

/// 真实技能环的上划与独立按键各走一次，记录开关、开门、出拳、推镜、回收、销毁时的宽屏结果。
#[test]
fn mechanic_awakening_touch_render() -> Result<()> {
    use crate::{touch_pad::Pad, window::TouchPhase};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for manifest in [
        "gunner-skill",
        "gunner-mechanic",
        "common-skill",
        "character-action",
        "dungeon-noirpera-apc",
        "dungeon-monster-actions",
        "dungeon-monster-objects",
        "dungeon-monsters",
        "dungeon-death-actions",
        "equipment-effect",
    ] {
        assets.mount(&format!("{manifest}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    let dir = std::env::var_os("DNF_MECHANIC_AWAKENING_FRAMES").map(std::path::PathBuf::from);
    if let Some(dir) = &dir {
        std::fs::create_dir_all(dir)?;
    }
    for right in [false, true] {
        let mut pad = Pad::default();
        let (mut room, mut actor) = setup(&mut assets, right)?;
        let mut retained = Canvas::desktop()?;
        assert_eq!([retained.width, retained.height], [854, 480]);
        let mut shown = [false; 6];
        let mut pressed = None;
        let mut retracting = None;
        let mut keys = BindingInputContext::default();
        let start = std::time::Instant::now();
        let mut samples = 0;
        for t in (0..=10000).step_by(20) {
            let p = &mut actor.player;
            if t == 20 {
                let mut geometry = [[0; 3]; 15];
                geometry[if right { 0 } else { 3 }] = [598, 304, 96];
                pad.rings
                    .sync(p, true, std::array::from_fn(|i| i as u8), geometry);
                assert!(pad.rings.event(12, TouchPhase::Started, Some([598, 304])));
                assert!(pad.rings.event(
                    12,
                    TouchPhase::Ended,
                    Some([598, if right { 254 } else { 304 }])
                ));
            }
            let mut input = pad.sample();
            if t == 20 {
                assert_eq!(input.shortcuts, 1);
            }
            input.bind(&mut keys, &p.skill_environment.bindings);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut keys, &mut p.runtime, true);
            let map = room.world.collision_map();
            p.update(t, &held, Some(map))?;
            p.apply_local_notifications()?;
            room.combat.battle.update(p, map, t, &[])?;
            p.advance_particles(&assets.pvf)?;
            let [x, y, _] = p.camera_position();
            room.world.follow_world([x, y]);
            if let Some(frame) = p.effects.zoom_frame(t) {
                room.world.apply_zoom(frame, p.runtime.position());
            }
            samples += 1;
            let phase = if t == 80 {
                assert_eq!(p.runtime.action.state, CharacterState::from_native(34));
                0
            } else if let Some(object) = p.objects.instances.first() {
                assert_eq!(object.definition.index, 22228);
                assert_eq!(p.objects.instances.len(), 1);
                assert_eq!(object.motion.right, right);
                if object.attack_enabled {
                    if t - *pressed.get_or_insert(t) < 260 {
                        continue;
                    }
                    assert!(!object.attack_boxes().is_empty());
                    2
                } else if object.received_state == Some(4) {
                    if t - *retracting.get_or_insert(t) < 260 {
                        continue;
                    }
                    assert!(object.attack_boxes().is_empty());
                    assert!(room.world.camera_zoom.is_none());
                    4
                } else if pressed.is_some() {
                    if !room.world.camera_zoom.is_some_and(|zoom| zoom.scale == 1.2) {
                        continue;
                    }
                    3
                } else if t > 1580 {
                    1
                } else {
                    continue;
                }
            } else if pressed.is_some() {
                5
            } else {
                continue;
            };
            if std::mem::replace(&mut shown[phase], true) {
                continue;
            }
            let mut scene = room.scene(&mut assets, &mut font, &actor)?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            let mut full = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            assert!(
                retained.pixels == full.pixels,
                "局部重绘不符 t={t} right={right}"
            );
            wide_effects_test::check_region(
                &mut scene,
                &mut assets,
                &mut font,
                &full,
                [188, 120, 246, 260],
            )?;
            if let Some(dir) = &dir {
                full.save(&dir.join(format!("67-{right}-{phase}-{t}.png")))?;
            }
            if phase == 5 {
                break;
            }
        }
        eprintln!(
            "67 right={right} samples={samples} elapsed={:?}",
            start.elapsed()
        );
        assert_eq!(shown, [true; 6]);
        replay_spirit(&mut assets, &mut font, dir.as_deref(), right)?;
    }
    Ok(())
}

/// 通过 HP 门槛召唤 60019，持续到自然退场。验证实际地图层、光环、PTL 和清场，期间没有攻击物件。
fn replay_spirit(
    assets: &mut Assets,
    font: &mut Font,
    dir: Option<&Path>,
    right: bool,
) -> Result<()> {
    let (mut room, mut actor) = setup(assets, right)?;
    let mut emitted = dnf_game::particle_scene::ParticleScene::default();
    let mut retained = Canvas::desktop()?;
    let mut phases = [false; 4];
    let mut appeared = None;
    let mut duration = None;
    let mut count = 0;
    let mut peak = 0;
    let mut had_buff = false;
    let mut original = None;
    let start = std::time::Instant::now();
    let identity = [0x111, actor.actor_id];
    for now in (0..=26000).step_by(20) {
        let p = &mut actor.player;
        if now == 100 {
            p.runtime.assign_hp(1, true);
        }
        let map = room.world.collision_map();
        p.update(now, &Default::default(), Some(map))?;
        p.apply_local_notifications()?;
        let battle = &mut room.combat.battle;
        battle.update(p, map, now, &[])?;
        battle.resolve_monster_summons(&assets.pvf, map, p, &mut emitted, now)?;
        p.advance_particles(&assets.pvf)?;
        count += 1;
        assert!(battle.monsters.len() <= 1 && p.objects.instances.is_empty());
        let mut life = None;
        if let Some(robot) = battle.monsters.first_mut() {
            assert!(now >= 100);
            assert_eq!(robot.info.monster_index, 60019);
            assert_eq!(robot.source(), Some(identity));
            let age = now - *appeared.get_or_insert(now);
            if robot.hp <= 0 {
                duration.get_or_insert(age);
            }
            p.particles.advance_monster_particles(
                &assets.pvf,
                &mut robot.objects,
                &mut robot.object_particles,
                now,
            )?;
            assert!(robot.objects.instances.is_empty());
            life = Some(age);
        }
        let n = p.particles.particles.len();
        peak = peak.max(n);
        battle.finish_solo_frame()?;
        room.update_auras(&mut actor, &assets.pvf, now)?;
        let stats = actor.player.runtime.attributes.primary_stats()?;
        let base = *original.get_or_insert(stats);
        let bonuses = room
            .combat
            .battle
            .aura_status_changes(Some(identity), now)
            .filter(|(c, _)| matches!(c.kind, 0 | 1))
            .collect::<Vec<_>>();
        if !bonuses.is_empty() {
            assert_eq!(bonuses.len(), 2);
            assert!(bonuses.iter().all(|(c, _)| c.value == 30.));
            assert_eq!(stats[..2], [base[0] + 30, base[1] + 30]);
            had_buff = true;
        } else {
            assert_eq!(stats[..2], base[..2]);
        }
        if duration.is_some() {
            assert!(bonuses.is_empty());
        }
        let phase = match life {
            Some(a) if a >= 100 && a < 200 => 0,
            Some(a) if (3000..3200).contains(&a) => 1,
            _ if duration.is_some() && n > 0 => 2,
            None if phases[2] && n == 0 && actor.player.particles.generator_count() == 0 => 3,
            _ => continue,
        };
        if std::mem::replace(&mut phases[phase], true) {
            continue;
        }
        let mut scene = room.scene(assets, font, &actor)?;
        if phase <= 1 {
            let m = &room.combat.battle.monsters[0];
            let [net, uid] = m.identity();
            let key = scene.find(&format!("mob-{net}-{uid}-{}", m.body_layer()))?;
            assert_eq!(
                scene.state(key)?.position,
                room.world.screen_position(m.position(), Layer::Normal)
            );
        }
        retained.begin_frame();
        scene.render_frame(assets, font, &mut retained)?;
        retained.finish_frame();
        let mut full = Canvas::desktop()?;
        scene.render(assets, font, &mut full)?;
        assert!(
            retained.pixels == full.pixels,
            "斗志之歌局部重绘不符 t={now} right={right}"
        );
        wide_effects_test::check_region(&mut scene, assets, font, &full, [188, 120, 246, 260])?;
        if let Some(dir) = dir {
            full.save(&dir.join(format!("68-{right}-{phase}-{now}.png")))?;
        }
        if phase == 3 {
            break;
        }
    }
    eprintln!(
        "68 right={right} samples={count} peak={peak} lifetime={duration:?} elapsed={:?}",
        start.elapsed()
    );
    assert!(
        had_buff && peak > 0 && phases == [true; 4],
        "buff={had_buff}, peak={peak}, phases={phases:?}"
    );
    assert_eq!(duration, Some(20000));
    Ok(())
}
