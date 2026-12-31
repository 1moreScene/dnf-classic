//! C4 临时投掷层与首次补装的散弹枪预载层共用真实角色和接收入口。
use super::*;
use crate::jobs::gunner::GunnerState;

/// 先学散弹枪和投掷中补学都要维持四个缓存槽。再投一枚时应复用空槽，不能累积临时实例。
#[test]
fn c4_throw_preserves_later_cross_shoot_layers() -> Result<()> {
    let pvf = crate::test_archive()?;
    let put = |state, arguments| StateRequest { state, arguments, priority: 1, sent: true };
    let ready = CharacterState::for_job(GunnerState::C4Remote);
    let cross = CharacterState::for_job(GunnerState::CrossShoot);
    let skills = [[C4 as u8, 2], [48, 1]];
    for job in [BasicJob::Gunner, BasicJob::AtGunner] {
        for during in [false, true] {
            let mut p = actor_for_job(&pvf, job, C4, 2, true)?;
            let effect = SkillEffectPacket {
                identity: p.runtime.network_identity.unwrap(),
                skill: C4 as u8,
                data: [],
            };
            if !during {
                p.install_skills(&pvf, &skills)?;
            }
            p.receive_state(&put(ready, vec![1]))?;
            assert!(p.receive_empty_skill_effect(effect)?);
            if during {
                p.install_skills(&pvf, &skills)?;
            }
            let count = p.effects.animations.len();
            let slots = |p: &PlayerCharacter| {
                p.effects.animations.iter().enumerate()
                    .filter(|(_, layer)| layer.path.contains("/crossshoot/"))
                    .map(|(i, layer)| (i, layer.path.clone())).collect::<Vec<_>>()
            };
            let cached = slots(&p);
            assert_eq!(cached.len(), 4);
            for attempt in 0..2 {
                if attempt == 1 {
                    p.receive_state(&put(ready, vec![0]))?;
                    assert!(p.receive_empty_skill_effect(effect)?);
                    assert_eq!(p.effects.animations.len(), count);
                }
                assert!(p.effects.animations.iter().any(|l| l.attached && l.path.ends_with("c4remote/throw.ani")));
                p.receive_state(&put(CharacterState::Standing, vec![]))?;
                assert!(p.effects.animations.iter().all(|l| !l.path.ends_with("c4remote/throw.ani")));
                assert_eq!(slots(&p), cached);
                p.receive_state(&put(cross, vec![]))?;
                assert!(cached.iter().all(|(i, _)| p.effects.animations[*i].attached));
                p.receive_state(&put(CharacterState::Standing, vec![]))?;
                assert!(cached.iter().all(|(i, _)| !p.effects.animations[*i].attached));
            }
        }
    }
    Ok(())
}
