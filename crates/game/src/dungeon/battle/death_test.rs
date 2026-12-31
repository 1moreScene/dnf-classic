use super::*;

/// 对照 Python 在原映像执行出的时长、发射范围、速度、倾角和单精度缩放。
#[test]
fn native_death_samples() -> Result<()> {
    let samples: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../docs/resources/evidence/monster-death.json"
    ))?;
    for row in samples["delay"].as_array().unwrap() {
        let [hp, uid, expected]: [i32; 3] = serde_json::from_value(row.clone())?;
        assert_eq!(duration(hp, uid as u16), expected);
        let death = Death {
            eye: None,
            at: 0,
            origin: [0; 3],
            right: false,
            duration: expected,
            action: 1,
            finished: false,
            removed: false,
            last_started: false,
        };
        assert_eq!(death.alpha(expected - 50), 127);
        assert_eq!(death.alpha(expected), 0);
    }
    let pvf = crate::test_archive()?;
    for (i, row) in samples["pieces"].as_array().unwrap().iter().enumerate() {
        let [action, weight, speed, tilt, count, area, spread, scale]: [i32; 8] =
            serde_json::from_value(row.clone())?;
        let event = DeathEffect {
            identity: [0; 2],
            at: 0,
            position: [500, 180, 0],
            height: 60,
            weight,
            image: 1,
            flags: 1,
            action,
        };
        let mut effects = DeathScene::load(&pvf)?;
        effects.emit(&event)?;
        effects.advance(0, 2)?;
        assert_eq!(effects.scene.particles.len(), count as usize);
        for p in &effects.scene.particles {
            let d = &p.document;
            assert_eq!(d.axes[2].first, [speed; 2]);
            assert_eq!(d.rotation[1], tilt);
            assert_eq!(d.area, [area, area * 2, area]);
            assert_eq!(d.angle, [spread; 2]);
            assert_eq!(p.scale.to_bits(), scale as u32);
            assert!(
                p.image
                    .as_ref()
                    .is_some_and(|(path, index)| path == "Monster/Common/m0001.img"
                        && (0..4).contains(index))
            );
        }
        let life = effects.scene.particles[0].document.life.unwrap();
        effects.advance(life, 2)?;
        assert!(effects.scene.particles.is_empty());
        // 首行是洛兰哥布林，按与原映像相同的评分逐批核对实际替换图像的数量。
        if i == 0 {
            for sample in samples["piece_bursts"].as_array().unwrap() {
                let (grade, score, expected): (usize, f32, usize) =
                    serde_json::from_value(sample.clone())?;
                let mut effects = DeathScene::load(&pvf)?;
                let frame = crate::particle_quality::EffectFrame {
                    grade,
                    score,
                    origins: Some([[0; 2]; 4]),
                    ..Default::default()
                };
                effects.scene.configure(frame, &Default::default());
                effects.emit(&event)?;
                effects.advance(0, grade)?;
                assert_eq!(effects.scene.particles.iter().filter(|p| p.image.is_some()).count(), expected);
            }
        }
    }
    Ok(())
}
