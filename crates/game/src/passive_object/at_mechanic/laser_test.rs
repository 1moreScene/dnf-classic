use super::*;
use crate::passive_object::at_mechanic::visual::fixture;

/// 669190 在实际绘制才更新轨迹。三档和双方向均不能因一帧重复绘制增加亮度层或攻击框。
#[test]
fn at_mechanic_laser_trail_and_explosion() -> Result<()> {
    let pvf = crate::test_archive()?;
    let (owner, d) = PassiveObjectDocument::load(&pvf, 22272)?;
    let laser = Laser::load(&pvf, &owner, &d)?;
    let primary = AttachedClip::load(&pvf, &owner, &d.motions[0], 0, 0)?;
    for (quality, count) in [20, 30, 40].into_iter().enumerate() {
        for right in [true, false] {
            let mut o = fixture(&pvf, 22272, right)?;
            let origin = o.position();
            let tail = Tail::default();
            tail.draw(&laser, &o, quality, 0, |_, _| unreachable!())?;
            o.motion.position[0] += if right { 420. } else { -420. };
            let mut samples = Vec::new();
            for _ in 0..2 {
                let mut pass = Vec::new();
                tail.draw(&laser, &o, quality, 100, |n, a| {
                    pass.push((n, a.position, a.path, a.animation.rotation));
                    Ok(())
                })?;
                assert_eq!(pass.len(), count);
                assert!(pass[0].2.ends_with("laser5.ani"));
                assert!(pass[count - 1].2.ends_with("laser1.ani"));
                samples.push(pass);
            }
            assert_eq!(samples[0], samples[1]);
            assert!(o.attack_boxes().is_empty());
            o.animation = Some(primary.start(110, 0.)?.clock);
            let boxes = o.attack_boxes();
            laser.explode(&mut o, 110, origin)?;
            assert_eq!(o.attack_boxes(), boxes);
            assert_eq!(o.animation.as_ref().unwrap().flip_type, Some(3));
            assert_eq!(
                o.attached
                    .iter()
                    .map(|a| a.clock.flip_type)
                    .collect::<Vec<_>>(),
                [Some(3), Some(3), None, None]
            );
            assert_eq!(o.attached[2].clock.rotation, o.attached[3].clock.rotation);
            assert_eq!(o.attached[2].scale, o.attached[3].scale);
        }
    }
    Ok(())
}
