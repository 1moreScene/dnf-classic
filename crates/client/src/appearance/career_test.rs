/// 按真实任务的成长结果装入地下城完整动作表，并核对时装隐藏与卸下恢复。
#[test]
fn career_actions() -> Result<()> {
    use super::AppearanceMotion;
    use crate::{action_test::ActionTest, actor_view::ActorView};
    use dnf_protocol::{Appearance, Character};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut count = 0;
    for job in 0..6 {
        let mut actor = ActionTest::load(&mut assets, job)?.actor;
        for grow in 1..=4 {
            if job == 4 && grow == 4 {
                continue;
            }
            let mut character = Character {
                job,
                growth: 16 | grow,
                level: 48,
                slot: 0,
                pvp_grade: 0,
                name: "职业核对".into(),
                appearance: vec![],
            };
            let mut view = ActorView::prepare(&mut assets, &mut actor, character.clone())?;
            view.advance_career(&mut actor, 0)?;
            view.advance_career(&mut actor, 500)?;
            let waiting = AppearanceMotion::load(&mut assets, &character, "[waiting motion]")?;
            assert_eq!(waiting.career, Some((job, grow)));
            let layers = |a: &AppearanceMotion| a.layers.iter().any(|p| p.contains("/growtype/"));
            assert_eq!(layers(&waiting), avatar(job, grow).is_some());
            if (job, grow) == (0, 1) {
                let arm = waiting.spectra.iter().find(|l| l.slot == 0x17).unwrap();
                assert_eq!((arm.color, arm.life), ([255, 255, 255, 150], 200));
                assert!(waiting.layers[arm.index].contains("/growtype/"));
                assert!(!waiting.weapon_layers.contains(&arm.index));
            }
            if matches!((job, grow), (2 | 5, 3)) {
                for path in MECHANIC_FRONT {
                    assets.animation(path)?;
                }
            }
            if job == 3 {
                let catalog = assets.equipment()?;
                let mut checked = 0;
                for (&id, item) in &catalog.0 {
                    let Some(a) = &item.avatar else { continue };
                    if a.hide_growtype_avatar.is_empty() {
                        continue;
                    }
                    character.appearance = vec![Appearance {
                        slot: item.slot,
                        item: id,
                        look: 0,
                        attribute: 0,
                        enchant: 0,
                    }];
                    let worn = AppearanceMotion::load(&mut assets, &character, "[waiting motion]")?;
                    assert_eq!(
                        worn.career.is_none(),
                        a.hide_growtype_avatar.contains(&i32::from(grow))
                    );
                    assert!(!layers(&worn));
                    character.appearance.clear();
                    let reset =
                        AppearanceMotion::load(&mut assets, &character, "[waiting motion]")?;
                    assert_eq!(reset.layers, waiting.layers);
                    checked += 1;
                }
                assert_eq!(checked, 3);
            }
            count += 1;
        }
    }
    assert_eq!(count, 23);
    Ok(())
}

/// 待机后在同一时刻平移和转身。存活粒子随脚底移动，停发后仍按原年龄结束。
#[test]
fn soulbringer_particles_follow_character() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    for left in [false, true] {
        let mut effect = Effects::load(&assets, Some((0, 2)))?;
        let mut particles = ParticleScene::default();
        let mut objects = dnf_game::passive_object::ObjectWorld::default();
        for now in (0..=400).step_by(20) {
            effect.advance(&mut particles, now, [80, 120, 0], left, true, MovementDirection::Stopped)?;
            particles.advance(&assets.pvf, &mut objects, now)?;
        }
        let before: Vec<_> = particles.particles.iter().map(|p| p.motion.spawn.position).collect();
        assert!(!before.is_empty());
        let delta = [if left { -52 } else { 52 }, 7, 11];
        effect.advance(&mut particles, 400, [80 + delta[0], 127, 11], !left, false,
            if left { MovementDirection::Left } else { MovementDirection::Right })?;
        particles.advance(&assets.pvf, &mut objects, 400)?;
        assert_eq!(particles.particles.len(), before.len());
        for (particle, old) in particles.particles.iter().zip(before) {
            assert_eq!(particle.motion.spawn.position, std::array::from_fn(|i| old[i] + delta[i] as f32));
        }
        // random range 还会改变每枚粒子的寿命，按 PTL 的最大偏移等到全部过期。
        let lifetime = particles.particles.iter().map(|p| {
            let doc = &p.document;
            doc.life.unwrap() * (1000 + doc.random_range * 10 / 2) / 1000
        }).max().unwrap();
        particles.advance(&assets.pvf, &mut objects, 400 + lifetime + 1)?;
        assert!(particles.particles.is_empty());
    }
    Ok(())
}
