use super::*;
use crate::particle_scene::ParticleScene;

/// 真实 PVF 的重复路径必须保留不同的翻转位、角度和时钟；发射器不提供额外攻击框。
#[test]
fn at_mechanic_body_and_shells() -> Result<()> {
    let pvf = crate::test_archive()?;
    let (owner, d) = PassiveObjectDocument::load(&pvf, 22269)?;
    let art = Visual::load(&pvf, &owner, &d)?;
    for right in [true, false] {
        let mut o = fixture(&pvf, 22269, right)?;
        let mut state = State::default();
        art.start(&mut o, 0)?;
        let at = o.attached[0].clock.GetFrameStartTime(28);
        let end = o.attached[0].clock.scaled_duration_ms();
        assert_eq!(o.attached.len(), 5);
        assert!(!art.appeared(&o, end - 1));
        assert!(art.appeared(&o, end));
        for age in [at - 1, at, at + 1] {
            art.update(
                &mut o,
                age,
                Frame {
                    age,
                    ..Default::default()
                },
                &mut state,
            )?;
            assert_eq!(o.attached.len(), if age < at { 5 } else { 24 });
        }
        assert_eq!(
            o.attached
                .iter()
                .filter(|a| a.clock.flip_type == Some(3))
                .count(),
            4
        );
        assert!(o.attack_boxes().is_empty());
        let mut scene = ParticleScene::default();
        scene.set_effect_rate(2);
        for fire in (0..=1000).step_by(20) {
            let now = end + fire;
            for a in &mut o.attached {
                a.clock.advance_visual(now)?;
            }
            o.attached
                .retain(|a| !a.clock.finished || !a.clock.detach_on_finish);
            if fire == 500 {
                o.animation = Some(art.clips[0].start(now, 0.)?.clock);
            }
            if fire == 900 {
                o.animation = None;
            }
            art.update(
                &mut o,
                now,
                Frame {
                    age: now,
                    fire: Some(fire),
                    gatling: (fire == 500).then_some(0),
                    missile: (fire == 600).then_some(1),
                    laser: (fire == 800).then_some(0),
                    leaving: false,
                },
                &mut state,
            )?;
            let find = |i: usize| o.attached.iter().find(|a| art.clips[i].owns(&a.clock));
            assert!(find(5).is_none() && find(1).is_some());
            if fire == 0 {
                assert!(find(50).is_some() && find(64).is_some());
            }
            if fire == 280 {
                assert_eq!(find(52).unwrap().clock.flip_type, Some(3));
            }
            if fire == 500 {
                let sign = if right { 1 } else { -1 };
                assert_eq!(o.motion_emitters[0].point, [500 - sign * 35, 300, 146]);
                assert_eq!(o.motion_emitters[1].point, [500 + sign * 70, 300, 174]);
                assert_eq!(o.motion_sound_group, Some((10000, None)));
            }
            if fire == 600 {
                assert_eq!(find(40).unwrap().offset, [-22, -166]);
                assert_eq!(find(47).unwrap().offset, [56, -167]);
            }
            if fire == 800 {
                assert!(
                    o.attached
                        .iter()
                        .any(|a| a.ground && (0.7..=1.3).contains(&a.scale))
                );
                assert_eq!(find(66).unwrap().clock.flip_type, Some(3));
                assert!(scene.particles.iter().any(|p|matches!(&p.visual,crate::particle_scene::Visual::Animation(path,_) if path.ends_with("gatlingshell.ani"))));
            }
            if fire == 900 {
                assert!(find(29).is_none());
                assert_eq!(o.motion_sound_group, None);
                assert!(o.motion_emitters.is_empty());
            }
            scene.advance_motion_emitters(&mut o, now)?;
        }
        art.update(
            &mut o,
            end + 1001,
            Frame {
                age: end + 1001,
                leaving: true,
                ..Default::default()
            },
            &mut state,
        )?;
        assert!(
            o.attached
                .iter()
                .any(|a| a.layer == -1 && art.clips[68].owns(&a.clock))
        );
        assert!(o.attached.iter().any(|a| art.clips[1].owns(&a.clock)));
    }
    Ok(())
}

/// 600FCE 的投影检查关闭时，全屏白闪允许发生点在画面外。相同事件只交付一次，接收席不影响镜头。
#[test]
fn at_mechanic_feedback_local() -> Result<()> {
    use crate::{action::Command, jobs::player::PlayerCharacter};
    let pvf = crate::test_archive()?;
    let mut p = PlayerCharacter::load_job(&pvf, 5, [500., 300., 0.], 0, 0, 60, 3)?;
    let mut w = crate::passive_object::ObjectWorld::default();
    let mut o = fixture(&pvf, 22269, true)?;
    o.g0_appearance();
    w.instances.push(o);
    w.g0_feedback(&mut p.effects, 20, false);
    w.g0_feedback(&mut p.effects, 20, true);
    assert!(p.effects.visible_flashes(|_| true).next().is_none());
    assert!(p.effects.zoom_frame(30).is_none());
    w.instances[0].g0_appearance();
    w.g0_feedback(&mut p.effects, 40, true);
    w.g0_feedback(&mut p.effects, 40, true);
    let mut it = p.effects.visible_flashes(|_| false);
    let first = *it.next().unwrap();
    assert!(it.next().is_none());
    drop(it);
    assert_eq!(first.sample(40), Some([255, 255, 255, 150]));
    assert_eq!(first.sample(180), Some([255, 255, 255, 75]));
    assert_eq!(first.sample(320), None);
    assert_eq!(p.effects.zoom_frame(90).unwrap().scale, 1.1);
    assert!(p.effects.zoom_frame(140).is_none());
    p.effects.flash_screen(true, first);
    assert_eq!(p.effects.visible_flashes(|_| false).count(), 1);
    assert_eq!(p.effects.visible_flashes(|_| true).count(), 2);
    let mut missile = fixture(&pvf, 22271, true)?;
    missile.g0_missile_shake();
    w.instances.push(missile);
    let mut laser = fixture(&pvf, 22272, true)?;
    laser.g0_laser_impact();
    laser.remote = true;
    laser.peer_id = Some([0x111, 55]);
    w.instances.push(laser);
    w.g0_feedback(&mut p.effects, 80, true);
    assert_eq!(w.outputs.len(), 1);
    assert!(matches!(w.outputs[0].3, Command::Shake([3, 50])));
    w.instances[2].remote = false;
    w.instances[2].g0_laser_impact();
    w.g0_feedback(&mut p.effects, 100, true);
    assert_eq!(w.outputs.len(), 2);
    assert!(matches!(w.outputs[1].3, Command::Shake([15, 100])));
    let impact = *p.effects.visible_flashes(|_| false).last().unwrap();
    assert_eq!(impact.sample(100), Some([255, 255, 255, 40]));
    assert_eq!(impact.sample(180), None);
    Ok(())
}
