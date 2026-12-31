//! 原 05 和 15 建立远端攻击源，13 只由目标控制者扣血，14 回写攻击者所在端。
use super::*;
use crate::character::{StateRequest, state::CharacterState};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket, passive_network};

/// 分开回放两次相同的强挥剑，以真实 ANI 的物理、魔法交框分别验证两笔独立伤害。
#[test]
fn monster_damage() -> Result<()> {
    let (pvf, room, _, group) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    for shock in [false, true] {
        let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
        let mut guest = Battle::load(&pvf, &maps, &room, false, 0)?;
        host.install_control(11, Some(group.clone()), 0);
        guest.install_control(22, Some(group.clone()), 0);
        for battle in [&mut host, &mut guest] {
            let m = &mut battle.monsters[0];
            m.position = [215., 60., 0.];
            m.set_master(Some(11), 0);
            m.animation.advance(0)?;
        }
        let mut p = PlayerCharacter::load_job(&pvf, 0, [180., 60., 0.], 1, 0, 60, 4)?;
        let owner = [0x111, 22];
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = false;
        p.runtime.damage.clock = || 0;
        p.objects.remote = true;
        p.install_skills(&pvf, &[[62, 1]])?;
        p.runtime.resources.facing = MovementDirection::Right;
        for arguments in [vec![0], vec![1, 1]] {
            p.receive_state(&StateRequest {
                state: CharacterState::JobSpecific(34),
                arguments,
                priority: 1,
                sent: true,
            })?;
        }
        // 实际客户端由 ActorView 装入 C 层。角色主体仅声明受击框，挥剑攻击框来自武器。
        let (key, body) = p.runtime.resources.current_motion().unwrap();
        let blade = dnf_pvf::ani::Animation::parse_for_playback(&pvf.read(
            "equipment/character/swordman/weapon/katana/katanac/standalonewavestrong.ani",
        )?)?;
        // 4DBD90 与客户端 Assets::varied_animation 一致，武器逐帧继承主体时长。
        let mut clip = crate::animation::AnimationClip::from_animation(&blade)?;
        for (frame, timing) in clip.frames.iter_mut().zip(&body.clip.frames) {
            frame.delay_ms = timing.delay_ms;
        }
        p.runtime
            .resources
            .motions
            .install_additional_bodies(key, vec![clip.into()])?;
        let object = [passive_network(1), 7];
        let mut applied = false;
        for now in (10..650).step_by(10) {
            if shock && now == 100 {
                let packet = StationaryObjectPacket {
                    owner: Some(owner),
                    identity: object,
                    index: 20027,
                    parameter: 160,
                    direction: ObjectDirection::from(true),
                    position: [210, 61, 94],
                    data: 100u16.to_le_bytes(),
                }
                .message();
                assert!(p.receive_mastery_object(&packet.body, 1, now)?);
            }
            p.update(now, &Default::default(), None)?;
            let (attacker, pos, boxes) = if shock {
                let Some(o) = p.objects.instances.first() else {
                    continue;
                };
                assert_eq!(o.attack.as_ref().unwrap().attack_type, 1);
                (object, o.position(), o.attack_boxes())
            } else {
                assert_eq!(p.runtime.resources.motions.attack.attack_type, 0);
                (
                    owner,
                    p.runtime.position(),
                    p.runtime.resources.motions.current_attack_boxes(),
                )
            };
            let target = &host.monsters[0];
            let frame = target
                .animation
                .current_frame()
                .context("missing monster frame")?;
            let Some(bounds) = intersect_animation_boxes(
                &boxes,
                pos,
                true,
                &frame.damage_boxes,
                target.position(),
                target.right,
            ) else {
                continue;
            };
            let before = target.hp;
            let packet = crate::global::network::SendHitObjectPacketWithNoStuck(
                &mut p,
                attacker,
                target.identity(),
                bounds,
            );
            let packet = HitPacket::decode_body(&packet.encode_body())?;
            assert!(host.receive_hit(&mut p, packet.clone())?);
            assert!(!host.receive_hit(&mut p, packet)?);
            let reports = host.monsters[0].take_damage_reports();
            assert_eq!(reports.len(), 1);
            let report = HpDamagePacket::decode_body(&reports[0].message().body)?;
            assert!(report.damage > 0 && report.applied > 0 && host.monsters[0].hp < before);
            assert_eq!(guest.monsters[0].hp, before);
            assert!(!guest.receive_damage(22, report, &room.collision)?);
            assert!(guest.receive_damage(11, report, &room.collision)?);
            assert_eq!(guest.monsters[0].hp, host.monsters[0].hp);
            applied = true;
            break;
        }
        assert!(applied, "no hit for shock={shock}");
    }
    Ok(())
}
