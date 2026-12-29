//! 用同一房间和正式角色触屏入口检查女机械 59、63、83 的动作、投放、召唤与退场。
use super::*;

/// 左右朝向和两种画布均实送输入，保留所有者、附层、真实创建和退场时钟。
fn flight(
    assets: &mut Assets,
    font: &mut Font,
    skill: u8,
    right: bool,
    phone: bool,
    dir: Option<&Path>,
) -> Result<()> {
    let canvas = || {
        if phone {
            Canvas::mobile()
        } else {
            Canvas::desktop()
        }
    };
    if phone {
        assert_eq!(mobile::configure(2868, 1320), 1043);
    }
    let mut retained = canvas()?;
    // 正式副本在采集触点前启用全屏内容，两侧技能环也使用宽屏坐标。
    retained.mask_mobile_edges(true);
    assert_eq!(
        [retained.width, retained.height],
        [if phone { 1043 } else { 854 }, 480]
    );
    let (mut room, mut actor) = setup(assets, right)?;
    let p = &mut actor.player;
    p.install_skills(&assets.pvf, &[[skill, 2]])?;
    p.runtime.skill_input.entries.fill(None);
    p.runtime.skill_input.entries[0] = Some(skill.into());
    let mut keys = BindingInputContext::default();
    let mut pad = Pad::default();
    let mut particles = dnf_game::particle_scene::ParticleScene::default();
    let mut shown = BTreeSet::new();
    let mut appeared = None;
    let mut peak = 0;
    let mut samples = vec![];
    let prefix = format!(
        "air-{skill}-{}-{}",
        retained.width,
        if right { "right" } else { "left" }
    );
    for now in (0..=30000).step_by(20) {
        let p = &mut actor.player;
        if now == 20 {
            assert_eq!(p.shortcut_status(skill.into(), 0).reason, None, "{prefix}");
        }
        if phone {
            if now == 20 {
                touch(p, &mut pad, &retained, 0)?;
            }
            let mut sample = pad.sample();
            assert_eq!(sample.shortcuts, if now == 20 { 1 } else { 0 });
            sample.bind(&mut keys, &p.skill_environment.bindings);
        } else {
            keys.primary
                .set_key(p.skill_environment.bindings.shortcuts[0], now == 20);
        }
        let held = p
            .skill_environment
            .bindings
            .sample(&mut keys, &mut p.runtime, true);
        let map = room.world.collision_map();
        p.update(now, &held, Some(map))?;
        p.apply_local_notifications()?;
        let battle = &mut room.combat.battle;
        battle.update(p, map, now, &[])?;
        battle.resolve_monster_summons(&assets.pvf, map, p, &mut particles, now)?;
        p.advance_particles(&assets.pvf)?;
        for m in &mut battle.monsters {
            assert!(matches!(
                (skill, m.info.monster_index),
                (59, 60013..=60017) | (63, 60041) | (83, 60025)
            ));
            assert!(!m.hostile);
            p.particles.advance_monster_particles(
                &assets.pvf,
                &mut m.objects,
                &mut m.object_particles,
                now,
            )?;
        }
        let robots = battle.monsters.len();
        let field = p
            .objects
            .instances
            .iter()
            .any(|o| !o.dead && matches!(o.definition.index, 22223 | 22255));
        let end = appeared.is_some() && robots == 0 && !field;
        if robots > 0 {
            appeared.get_or_insert(now);
        }
        peak = peak.max(robots);
        let mut stage = vec![];
        for (key, condition) in [
            ("start", now == 80),
            ("field", field),
            ("robot", robots > 0),
            (
                "flight",
                robots > 0 && appeared.is_some_and(|t| now - t >= 1200),
            ),
            ("exit", end),
        ] {
            if condition && shown.insert(key) {
                stage.push(key);
            }
        }
        if stage.is_empty() {
            continue;
        }
        let [x, y, _] = p.camera_position();
        room.world.follow_world([x, y]);
        let mut scene = room.scene(assets, font, &actor)?;
        retained.begin_frame();
        scene.render_frame(assets, font, &mut retained)?;
        retained.finish_frame();
        let mut full = canvas()?;
        scene.render(assets, font, &mut full)?;
        assert!(retained.pixels == full.pixels, "{prefix} t={now} 局部重绘");
        if let Some(dir) = dir {
            full.save(&dir.join(format!("{prefix}-{now}.png")))?;
        }
        samples.push(serde_json::json!({"now":now,"stage":stage,"robots":robots}));
        if end {
            break;
        }
    }
    eprintln!("{prefix} 召唤物峰值 {peak} {samples:?}");
    assert!(
        shown.contains("robot") && shown.contains("flight"),
        "{prefix} {shown:?}"
    );
    assert!(skill == 63 || shown.contains("field"), "{prefix} {shown:?}");
    assert!(shown.contains("exit"), "{prefix} {shown:?}");
    Ok(())
}

/// 真实手机技能环和桌面快捷栏各跑两次。复用 96 的素材与取景，测试结束后恢复默认比例。
#[test]
fn at_mechanic_air_wide_render() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for group in [
        "gunner-skill",
        "gunner-mechanic",
        "at_mechanic",
        "common-skill",
        "character-action",
        "dungeon-noirpera-apc",
        "dungeon-monster-actions",
        "dungeon-monster-objects",
        "dungeon-monsters",
        "dungeon-death-actions",
        "equipment-effect",
        "skill-cutscene",
        "grappler-storm",
    ] {
        assets.mount(&format!("{group}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    let dir = std::env::var_os("DNF_AT_MECHANIC_FRAMES").map(std::path::PathBuf::from);
    if let Some(dir) = &dir {
        std::fs::create_dir_all(dir)?;
    }
    for phone in [false, true] {
        for skill in [59, 63, 83] {
            for right in [true, false] {
                flight(&mut assets, &mut font, skill, right, phone, dir.as_deref())?;
            }
        }
    }
    mobile::configure(16, 9);
    Ok(())
}
