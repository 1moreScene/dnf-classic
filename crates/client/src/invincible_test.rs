//! 用真实主体和默认穿戴，检查无敌的来源、起止、对象时钟和实际外轮廓。
use super::*;

/// 同一姿势依次开关受击来源。只用观察端状态复现，不需要命中包或本机控制权。
#[test]
fn invincible_sources() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut test = ActionTest::load(&mut assets, 0)?;
    let r = &mut test.actor.runtime;
    r.controlling = false;
    assert!(r.can_receive_checked_hit());
    assert_eq!(r.invincible_brightness(), None);
    r.defense.super_armor = true;
    assert_eq!(r.invincible_brightness(), None);
    r.defense.super_armor = false;
    for source in 0..4 {
        r.hit_enabled = source != 0;
        r.damage_box_enabled = source != 1;
        r.defense.protected = source == 2;
        r.resources
            .motions
            .set_damage_type_override((source == 3).then_some(2), 0)?;
        assert!(!r.can_receive_checked_hit());
        assert_eq!(r.invincible_brightness(), Some(50));
        r.hp.dead = true;
        assert_eq!(r.invincible_brightness(), None);
        r.hp.dead = false;
    }
    r.resources.motions.set_damage_type_override(None, 0)?;
    assert!(r.can_receive_checked_hit());
    assert_eq!(r.invincible_brightness(), None);
    r.defense.protected = true;
    r.resources.motions.setCurrentAnimation(None)?;
    assert_eq!(r.invincible_brightness(), None);
    Ok(())
}

/// 同一角色持续到一分钟后仍有白边。以普通外观作底，逐像素比较完整绘制与局部回放。
#[test]
fn invincible_phase_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut direct = Canvas::mobile()?;
    let mut report = Vec::new();
    let output = std::env::var_os("DNF_INVINCIBLE_FRAMES").map(PathBuf::from);
    for (side, facing) in [MovementDirection::Right, MovementDirection::Left]
        .into_iter()
        .enumerate()
    {
        let mut test = ActionTest::load(&mut assets, 0)?;
        let mut cached = Canvas::mobile()?;
        let origin = test.world.screen_position([0; 3], Layer::Normal);
        test.actor.runtime.physics.axes[0].position = (320 - origin[0]) as f32;
        test.actor.runtime.physics.axes[1].position = (320 - origin[1]) as f32;
        test.actor.runtime.resources.facing = facing;
        test.actor.runtime.controlling = side == 0;
        let mut base = empty_scene(&mut assets)?;
        test.appearance
            .draw(&mut base, &mut assets, &test.world, &test.actor, side == 0)?;
        base.render_frame(&mut assets, &mut font, &mut cached)?;
        let normal = cached.pixels.clone();
        let background = normal[0];
        if let Some(dir) = &output {
            cached.save(&dir.join(format!("normal-{side}.png")))?;
        }
        test.actor
            .runtime
            .resources
            .motions
            .set_damage_type_override(Some(2), 0)?;
        for now in (0..=1000).step_by(25).chain((60000..=61000).step_by(25)) {
            test.actor.runtime.resources.now_ms = now;
            let gray = test.actor.runtime.invincible_brightness().unwrap();
            let mut sample = empty_scene(&mut assets)?;
            test.appearance.draw(
                &mut sample,
                &mut assets,
                &test.world,
                &test.actor,
                side == 0,
            )?;
            assert_eq!(sample.actor_effects.len(), 1);
            assert_eq!(sample.states.len(), base.states.len());
            cached.begin_frame();
            sample.render_frame(&mut assets, &mut font, &mut cached)?;
            cached.finish_frame();
            sample.render_frame(&mut assets, &mut font, &mut direct)?;
            assert!(cached.pixels == direct.pixels, "side={side} t={now}");
            let outer = normal
                .iter()
                .zip(&cached.pixels)
                .filter(|(a, b)| **a == background && a != b)
                .count();
            assert!(outer > 0, "side={side} t={now}");
            report.push((side, now, gray, outer));
            if matches!(now, 0 | 175 | 250 | 60000)
                && let Some(dir) = &output
            {
                cached.save(&dir.join(format!("invincible-{side}-{now}.png")))?;
            }
        }
        test.actor
            .runtime
            .resources
            .motions
            .set_damage_type_override(None, 61000)?;
        cached.begin_frame();
        base.render_frame(&mut assets, &mut font, &mut cached)?;
        cached.finish_frame();
        assert!(cached.pixels == normal, "撤销后残留轮廓 side={side}");
    }
    if let Some(dir) = output {
        fs::write(dir.join("phases.json"), serde_json::to_vec(&report)?)?;
    }
    Ok(())
}
