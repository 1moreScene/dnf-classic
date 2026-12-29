//! 真实地图上由快捷栏设置 Ez-8、Ex-S，并对独立圆环与爆炸进行全量和局部绘制比较。
use super::*;
use crate::{canvas::Canvas, font::Font};
use std::path::Path;

/// 测试按住后松手、控制端分配编号、区域指令和 22215、22216 的释放与消失。
#[test]
fn mechanic_robots_wide() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    for prefix in [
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
        assets.mount(&format!("{prefix}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    let dir = std::env::var_os("DNF_MECHANIC_ROBOT_FRAMES").map(std::path::PathBuf::from);
    if let Some(dir) = &dir {
        std::fs::create_dir_all(dir)?;
    }
    for (id, right) in [(28, false), (28, true), (29, true), (29, false)] {
        let (mut room, mut actor) = mechanic_awakening_test::setup(&mut assets, right)?;
        let p = &mut actor.player;
        p.install_skills(&assets.pvf, &[[27, 5], [28, 3], [29, 2], [50, 1]])?;
        p.runtime.skill_input.entries.fill(None);
        p.runtime.skill_input.entries[..2].copy_from_slice(&[Some(id), Some(50)]);
        if id == 29 {
            p.runtime
                .skills
                .skills
                .get_mut(&29)
                .unwrap()
                .data
                .level_info[3][1] = 2360;
        }
        let mut keys = BindingInputContext::default();
        let mut particles = dnf_game::particle_scene::ParticleScene::default();
        let mut retained = Canvas::desktop()?;
        assert_eq!([retained.width, retained.height], [854, 480]);
        let mut shown = [false; 4];
        for t in (0..=6800).step_by(20) {
            let p = &mut actor.player;
            let b = &mut p.skill_environment.bindings;
            keys.primary.set_key(
                b.shortcuts[0],
                t >= 20 && t <= if id == 28 { 1050 } else { 20 },
            );
            keys.primary.set_key(b.shortcuts[1], id == 28 && t == 1600);
            let held = b.sample(&mut keys, &mut p.runtime, true);
            let map = room.world.collision_map();
            p.update(t, &held, Some(map))?;
            p.apply_local_notifications()?;
            let battle = &mut room.combat.battle;
            battle.update(p, map, t, &[])?;
            battle.resolve_monster_summons(&assets.pvf, map, p, &mut particles, t)?;
            for m in &mut battle.monsters {
                p.particles.advance_monster_particles(
                    &assets.pvf,
                    &mut m.objects,
                    &mut m.object_particles,
                    t,
                )?;
            }
            p.advance_particles(&assets.pvf)?;
            room.update_auras(&mut actor, &assets.pvf, t)?;
            let list = &room.combat.battle.monsters;
            let effect = if id == 28 { 22215 } else { 22216 };
            let phase = if t == 100 {
                0
            } else if list.iter().any(|m| {
                m.objects
                    .instances
                    .iter()
                    .any(|o| !o.dead && o.definition.index == effect)
            }) {
                2
            } else if list
                .iter()
                .any(|m| m.info.monster_index == if id == 28 { 60003 } else { 60004 })
            {
                1
            } else if shown[2] && t >= 4800 {
                3
            } else {
                continue;
            };
            if std::mem::replace(&mut shown[phase], true) {
                continue;
            }
            if phase == 2 && id == 28 {
                assert!(t < 4000, "普通机械引爆先于自然倒计时");
            }
            let mut scene = room.scene(&mut assets, &mut font, &actor)?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            let mut full = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            assert!(full.pixels == retained.pixels, "{id} right={right} t={t}");
            wide_effects_test::check_region(
                &mut scene,
                &mut assets,
                &mut font,
                &full,
                [188, 120, 246, 260],
            )?;
            if let Some(dir) = &dir {
                full.save(&dir.join(format!("{id}-{right}-{phase}-{t}.png")))?;
            }
        }
        assert_eq!(shown, [true; 4], "{id} right={right}");
    }
    Ok(())
}
