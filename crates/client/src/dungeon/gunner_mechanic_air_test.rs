//! 男机械师在洛兰的投放、飞行和退场。游戏帧走真实技能键、物件和怪物更新入口。
use super::*;
use crate::{canvas::Canvas, font::Font, touch_pad::Pad, window::TouchPhase};
use std::{path::Path, time::Instant};

/// 一侧为技能环上滑，另一侧为独立的第一快捷键，均让触控模块生成真实的按键位。
fn touch(p: &mut dnf_game::jobs::player::PlayerCharacter, pad: &mut Pad, right: bool) {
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

/// 保留原等级行和投放数量。空房没有头撞目标，测试权重限定为会按 S4 自爆的火焰型。
fn replay(
    assets: &mut Assets,
    font: &mut Font,
    dir: Option<&Path>,
    skill: u8,
    right: bool,
) -> Result<()> {
    let (mut room, mut actor) = mechanic_awakening_test::setup(assets, right)?;
    let p = &mut actor.player;
    let level = if right { 3 } else { 1 };
    p.install_skills(&assets.pvf, &[[skill, level]])?;
    p.runtime.skill_input.entries.fill(None);
    p.runtime.skill_input.entries[0] = Some(skill.into());
    if skill == 59 {
        let s = p.runtime.skills.skills.get_mut(&59).unwrap();
        s.data.static_data[1..4].fill(0);
    }
    let mut keys = BindingInputContext::default();
    let mut pad = Pad::default();
    let mut particles = dnf_game::particle_scene::ParticleScene::default();
    let mut retained = Canvas::desktop()?;
    assert_eq!([retained.width, retained.height], [854, 480]);
    let mut shown = [false; 6];
    let mut started = None;
    let mut times = vec![];
    let mut frames = vec![];
    let mut peak = 0usize;
    for t in (0..=32000).step_by(20) {
        let start = Instant::now();
        let p = &mut actor.player;
        if t == 20 {
            assert_eq!(
                p.shortcut_status(skill.into(), 0).reason,
                None,
                "{skill} right={right}"
            );
            touch(p, &mut pad, right);
        }
        let mut input = pad.sample();
        assert_eq!(input.shortcuts, if t == 20 { 1 } else { 0 });
        input.bind(&mut keys, &p.skill_environment.bindings);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut keys, &mut p.runtime, true);
        let map = room.world.collision_map();
        p.update(t, &held, Some(map))?;
        p.apply_local_notifications()?;
        let battle = &mut room.combat.battle;
        battle.update(p, map, t, &[])?;
        battle.resolve_monster_summons(&assets.pvf, map, p, &mut particles, t)?;
        let mut boom = false;
        let mut active = 0usize;
        for m in &mut battle.monsters {
            assert!(matches!(
                (skill, m.info.monster_index),
                (59, 60013 | 60014) | (63, 60018) | (83, 60025)
            ));
            assert_eq!(m.source(), p.runtime.network_identity);
            assert!(!m.hostile);
            p.particles.advance_monster_particles(
                &assets.pvf,
                &mut m.objects,
                &mut m.object_particles,
                t,
            )?;
            active += usize::from(m.visible());
            boom |=
                m.objects.instances.iter().any(|o| {
                    !o.dead && matches!(o.definition.index, 22222 | 22226 | 22227 | 22257)
                });
        }
        peak = peak.max(active);
        if active > 0 {
            started.get_or_insert(t);
        }
        p.advance_particles(&assets.pvf)?;
        let field = p
            .objects
            .instances
            .iter()
            .any(|o| !o.dead && matches!(o.definition.index, 22223 | 22255));
        boom |= p
            .objects
            .instances
            .iter()
            .any(|o| !o.dead && o.definition.index == 22255 && o.attack_enabled);
        let end = started.is_some() && battle.monsters.is_empty() && !field;
        battle.finish_solo_frame()?;
        room.update_auras(&mut actor, &assets.pvf, t)?;
        times.push(start.elapsed().as_micros() as u64);
        let conditions = [
            t == 80,
            field,
            active > 0,
            active > 0 && started.is_some_and(|s| t - s >= 1200),
            boom,
            end,
        ];
        if !conditions
            .iter()
            .zip(shown)
            .any(|(yes, seen)| *yes && !seen)
        {
            continue;
        }
        for (seen, yes) in shown.iter_mut().zip(conditions) {
            *seen |= yes;
        }
        let [x, y, _] = actor.player.camera_position();
        room.world.follow_world([x, y]);
        let mut scene = room.scene(assets, font, &actor)?;
        let start = Instant::now();
        retained.begin_frame();
        scene.render_frame(assets, font, &mut retained)?;
        retained.finish_frame();
        let us = start.elapsed().as_micros();
        let mut full = Canvas::desktop()?;
        scene.render(assets, font, &mut full)?;
        assert!(
            full.pixels == retained.pixels,
            "{skill} right={right} t={t} 局部重绘"
        );
        wide_effects_test::check_region(&mut scene, assets, font, &full, [188, 120, 246, 260])?;
        frames.push(serde_json::json!({"ms":t,"visible":active,"field":field,"explosion":boom,"render_us":us}));
        if let Some(dir) = dir {
            full.save(&dir.join(format!("{skill}-{right}-{t}.png")))?;
        }
        if end {
            break;
        }
    }
    times.sort_unstable();
    let stats = serde_json::json!({"skill":skill,"level":level,"right":right,"visible_peak":peak,
        "updates":times.len(),"p50_us":times[times.len()/2],"p95_us":times[times.len()*95/100],
        "max_us":times.last(),"frames":frames});
    if let Some(dir) = dir {
        std::fs::write(
            dir.join(format!("{skill}-{right}.json")),
            serde_json::to_vec_pretty(&stats)?,
        )?;
    }
    eprintln!("{stats}");
    assert_eq!(
        shown,
        [true, skill != 63, true, true, true, true],
        "{skill} right={right}"
    );
    Ok(())
}

/// 三个技能各取两个方向和两个技能等级，统计更新耗时和采样帧的局部绘制耗时。
#[test]
fn gunner_mechanic_air_touch_render() -> Result<()> {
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
    let dir = std::env::var_os("DNF_MECHANIC_AIR_FRAMES").map(std::path::PathBuf::from);
    if let Some(dir) = &dir {
        std::fs::create_dir_all(dir)?;
    }
    for skill in [59, 63, 83] {
        for right in [false, true] {
            replay(&mut assets, &mut font, dir.as_deref(), skill, right)?;
        }
    }
    Ok(())
}
