//! ATGunner 的三种属性弹与两个独立附加在正常攻击发射和 15h 接收时只安装一次。
use super::*;
use dnf_protocol::peer::{PassiveObjectPacket, SET_STATE, SetStatePacket, passive_network};

/// 使用本职真实职业技能表，修改进入消费者前的列，核对装填、余量和穿甲。
#[test]
fn at_spitfire_ammo_stock_and_projectile() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (kind, id) in [(0, 1), (1, 2), (2, 30), (3, 1), (4, 2)] {
        let prepare = |remote: bool| -> Result<PlayerCharacter> {
            let mut p = PlayerCharacter::load_job(&a, 5, [300., 300., 0.], kind, 0, 60, 4)?;
            p.runtime.network_identity = Some([0x111, 22]);
            p.runtime.controlling = !remote;
            p.objects.install_scene([0x111, 22], remote, [].into());
            p.install_skills(
                &a,
                &[[1, 2], [2, 1], [30, 1], [31, 1], [38, 1], [49, 1], [99, 1]],
            )?;
            p.update(0, &Default::default(), None)?;
            for (skill, value) in [(id, 17), (49, 6), (31, 37), (38, 29)] {
                let s = p.runtime.skills.skills.get_mut(&skill).unwrap();
                s.data.level_info[0][s.level as usize - 1] = value;
            }
            for skill in [31, 38, id] {
                let args = arguments(
                    &p.runtime.skills.skills[&skill],
                    &mut p.skill_environment,
                    false,
                );
                enter(&mut p, CharacterState::Casting, &args)?;
                enter(&mut p, CharacterState::Casting, &[1])?;
                enter(&mut p, CharacterState::Standing, &[])?;
            }
            assert_eq!(loaded(&p.runtime), Some(id));
            assert_eq!(p.runtime.common_skills.remaining_stock(id, 0), 23);
            assert_eq!(p.runtime.common_skills.parameters(38), Some([29, 0]));
            enter(&mut p, CharacterState::NormalAttack, &[0, 0])?;
            Ok(p)
        };
        let (mut p, mut peer) = (prepare(false)?, prepare(true)?);
        let mut found = false;
        for t in (1..=900).step_by(5) {
            // 拔枪与开枪各有一次 05h。观察席不能靠自己的未发送队列切换到下一动作。
            let mut out = Vec::new();
            p.update(t, &Default::default(), None)?;
            p.apply_notifications(Some(&mut out))?;
            peer.update(t, &Default::default(), None)?;
            for m in out.iter().filter(|m| m.opcode == SET_STATE) {
                let v = SetStatePacket::decode_body(&m.body)?;
                enter(
                    &mut peer,
                    CharacterState::from_native(v.state.into()),
                    &v.arguments,
                )?;
            }
            if let Some(packet) = p
                .objects
                .instances
                .iter_mut()
                .find_map(|o| o.take_creation(passive_network(1)))
            {
                let body = packet.encode_body()?;
                peer.receive_passive(PassiveObjectPacket::decode_body(&body)?)?;
                for actor in [&p, &peer] {
                    let o = &actor.objects.instances[0];
                    assert_eq!(
                        o.piercing_power,
                        Some(actor.gun_parameters().unwrap()[8] + 37),
                        "gun={kind}"
                    );
                    assert!(o.elemental_bullet());
                    assert_eq!(actor.runtime.common_skills.remaining_stock(id, t), 22);
                }
                assert_eq!(
                    p.objects.instances[0].attack.as_ref().unwrap().hit_scale,
                    peer.objects.instances[0].attack.as_ref().unwrap().hit_scale
                );
                found = true;
                break;
            }
        }
        assert!(found, "gun={kind}");
    }
    Ok(())
}
