use super::*;
use crate::combat::{character_hit::receive_attack_hit, damage::DamageRules};
use dnf_protocol::peer::HitPacket;

/// 由原施法入口生成装置，读取真正启用攻击的那一帧。
#[test]
fn contact_gate() -> Result<()> {
    let a = archive()?;
    let rules = DamageRules::load(&a)?;
    for (skill, index) in [(103, 23047), (105, 23054)] {
        for (stuck, immune) in [(true, false), (false, true), (false, false)] {
            let mut p = actor(&a, 4, skill, true)?;
            enter(&mut p, skill, 1)?;
            let mut target = PlayerCharacter::load_job(&a, 0, [410., 230., 0.], 0, 0, 60, 3)?;
            let key = [0x111, 22];
            target.runtime.network_identity = Some(key);
            target.runtime.hp.value = target.runtime.attributes.integer("[hp max]")?;
            target.runtime.hp.dead = false;
            target.runtime.skill_effects.ungrabbable = immune;
            target.runtime.damage.clock = || 0;
            p.runtime.damage.clock = || 0;
            let owner = p.runtime.network_identity.unwrap();
            use crate::{
                action::{Candidate, Key, Kind},
                passive_object::HoldTarget,
            };
            let me = Candidate {
                key: Key::Character(owner),
                network: Some(owner),
                kind: Kind::Character(3),
                team: Some(0),
                position: p.runtime.position(),
                right: true,
                level: 60,
                hp: Some(p.runtime.hp.value),
                max: None,
                mp: None,
                alive: true,
                confused: false,
                master: None,
                ai_target: None,
                attack: None,
                velocity: None,
            };
            let scene = vec![
                me,
                Candidate {
                    key: Key::Character(key),
                    network: Some(key),
                    kind: Kind::Character(0),
                    team: Some(1),
                    position: target.runtime.position(),
                    hp: Some(target.runtime.hp.value),
                    ..me
                },
            ];
            let mut checked = false;
            for now in (10..=19000).step_by(20) {
                p.objects.install_scene(owner, false, scene.clone().into());
                p.objects.hold_targets = scene
                    .iter()
                    .map(|v| HoldTarget {
                        key: v.key,
                        height: 80,
                        hittable: true,
                        grabbable: true,
                        grabbable_without_flag: true,
                    })
                    .collect();
                p.update(now, &Default::default(), None)?;
                p.apply_local_notifications()?;
                p.objects.publish_creations(1, &mut vec![])?;
                if let Some(i) = p.objects.instances.iter().position(|o| {
                    !o.dead && o.definition.index == index && o.attack.is_some() && o.attack_enabled
                }) {
                    let mut obj = p.objects.instances.remove(i);
                    let wire = HitPacket {
                        attacker: obj.local_identity(),
                        target: key,
                        contact_x_bits: 410f32.to_bits(),
                        contact_remaining: [230, 40, 10, 0, 20],
                        stuck,
                        random_seed: 123,
                    };
                    let eligible = crate::character::grab::Grab::eligible(&target.runtime);
                    let report =
                        receive_attack_hit(&wire, &mut p, &mut target, &rules, Some(&mut obj))?;
                    assert!(report.received);
                    let held = obj.holds_collider_target(key, target.runtime.resources.now_ms);
                    let pending = target
                        .runtime
                        .pending_request()
                        .map(|r| (r.state, r.arguments.clone()));
                    if skill == 105 {
                        assert_eq!(held, !stuck && eligible);
                    }
                    if stuck || immune {
                        assert!(!held);
                    }
                    println!(
                        "P7 device {index} {now} {stuck} {immune} {eligible} {held} {pending:?}"
                    );
                    checked = true;
                    break;
                }
            }
            assert!(checked, "{skill}");
        }
    }
    Ok(())
}
