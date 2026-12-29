//! 通过房间共用的命中资格和 13h 解码器核对攻击来源、受体控制端和命中历史。
use super::*;
use crate::actor_hit::{HitTiming, attempt_player_hit};
use dnf_game::combat::{character_hit::receive_attack_hit, damage::DamageRules};
use dnf_protocol::peer::HitPacket;

/// 控制者实际开火，不主动指定命中。将受体置于实测落点，使用当前 ANI 的攻击和受击框判交。
#[test]
fn gunner_launcher_bomb_contact() -> Result<()> {
    let a = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let rules = DamageRules::load(&a)?;
    for (skill, index) in [(45, 22206), (75, 22241)] {
        for right in [true, false] {
            let mut p = PlayerCharacter::load_job(&a, 2, [600., 300., 0.], 3, 0, 60, 2)?;
            let mut skills = vec![[12, 5], [13, 5]];
            setup(&mut p, &mut skills);
            p.install_skills(&a, &skills)?;
            p.runtime.network_identity = Some([0x111, 11]);
            p.objects.install_scene([0x111, 11], false, [].into());
            p.runtime.resources.facing = if right {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            p.runtime.skill_input.entries[0] = Some(skill);
            p.update(0, &Default::default(), None)?;
            let mut dev = BindingInputContext::default();
            let mut last_stuck = -1;
            let mut clock: fn() -> u32 = || 0;
            let mut contacted = BTreeSet::new();
            for now in (1..4001).step_by(10) {
                dev.primary
                    .set_key(p.skill_environment.bindings.shortcuts[0], now == 1);
                let held = p
                    .skill_environment
                    .bindings
                    .sample(&mut dev, &mut p.runtime, true);
                p.update(now, &held, None)?;
                p.apply_local_notifications()?;
                p.objects.publish_creations(1, &mut vec![])?;
                let mut objects = std::mem::take(&mut p.objects.instances);
                for o in objects.iter_mut().filter(|o| {
                    o.definition.index == index && o.attack_enabled && !o.attack_boxes().is_empty()
                }) {
                    let blast = skill == 75 || o.animation_path().ends_with("/cloud_dodge.ani");
                    if contacted.contains(&blast) || o.position()[2] > 35 {
                        continue;
                    }
                    assert_eq!(
                        o.local_identity()[0],
                        dnf_protocol::peer::passive_network(1)
                    );
                    assert!(!o.can_attack_team(0, 0));
                    assert!(o.can_attack_team(0, 1));
                    let [x, y, _] = o.position();
                    let mut target =
                        PlayerCharacter::load_job(&a, 0, [x as f32, y as f32, 0.], 1, now, 60, 4)?;
                    target.runtime.network_identity = Some([0x111, 22]);
                    target.runtime.damage.clock = clock;
                    target.update(now, &Default::default(), None)?;
                    p.runtime.controlling = false;
                    for (local, teams, expected) in [
                        (false, [0, 1], false),
                        (true, [0, 0], false),
                        (true, [0, 1], true),
                        (true, [0, 1], false),
                    ] {
                        target.runtime.controlling = local;
                        let packet = attempt_player_hit(
                            &mut p,
                            &mut target,
                            Some(o),
                            None,
                            teams,
                            HitTiming {
                                last_hit: None,
                                last_stuck: &mut last_stuck,
                                clock: &mut clock,
                            },
                        )?;
                        assert_eq!(
                            packet.is_some(),
                            expected,
                            "{skill} {now} control={local} {teams:?} {blast}"
                        );
                        if let Some(packet) = packet {
                            let decoded = HitPacket::decode_body(&packet.encode_body())?;
                            assert_eq!(decoded.attacker, o.local_identity());
                            assert_eq!(decoded.target, [0x111, 22]);
                            let result =
                                receive_attack_hit(&decoded, &mut p, &mut target, &rules, Some(o))?;
                            assert!(result.received);
                            if !decoded.stuck {
                                assert!(result.damage.is_some());
                            }
                            contacted.insert(blast);
                        }
                    }
                    p.runtime.controlling = true;
                }
                p.objects.instances = objects;
            }
            assert!(contacted.contains(&true));
            assert_eq!(contacted.contains(&false), skill == 45);
        }
    }
    Ok(())
}
