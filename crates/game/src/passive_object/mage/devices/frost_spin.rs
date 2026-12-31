//! 694BD0、6948F0、6949D0。命中与落地共用 +87C 的一次性破碎粒子。
use super::*;

const DESTROY: &str = "passiveobject/character/mage/particle/frostspinobjectdestroy.ptl";

impl PassiveObject {
    /// 694C1D 从同一 BYTE 选择主体和附层，仅槽 4、5 的冰块保留发射资格。
    pub(super) fn install_frost_spin(
        &mut self,
        state: &mut Device,
        def: &DeviceDefinition,
        variant: u8,
        now: i32,
    ) -> Result<()> {
        ensure!(variant <= 2, "invalid FrostSpin variant");
        let first = usize::from(variant) * 2;
        self.machine_motion(def, Some(first), &[(first + 1, 1)], now)?;
        state.grade = i32::from(variant);
        self.attack_enabled = true;
        Ok(())
    }

    /// 694986 与 694A85 都在 520160 后清空同一指针。双方以本实例坐标发射，不跟随或发包。
    pub(in crate::passive_object) fn frost_spin_impact(&mut self, landed: bool) {
        let Some(d) = self.mage_device.as_mut() else {
            return;
        };
        if d.grade != 2 || d.signalled {
            return;
        }
        d.signalled = true;
        let mut at = self.position();
        if landed {
            at[2] += 30;
        }
        self.outputs.push((
            self.id,
            at,
            self.motion.right,
            Command::ParticleAt(DESTROY.into()),
        ));
    }
}

/// 两席还原相同 15h 后，分别经过有效命中、STUCK、自然落地和提前注销，检查实际场景粒子。
#[test]
fn witch_devices_frost_spin_once() -> Result<()> {
    use crate::{
        jobs::player::PlayerCharacter, particle_scene::ParticleScene, passive_object::moving,
    };
    use dnf_protocol::peer::{HitPacket, ParticleMovement, PassiveObjectPacket, passive_network};

    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let template = Arc::new(ObjectDefinition::load(&a, 23066)?);
    let doc = moving::load_motion(&a, "character/mage/particle/frostspin.ptl")?;
    let owner = [0x111, 7];
    let mut p = PlayerCharacter::load_job(&a, 3, [350., 230., 0.], 4, 0, 60, 4)?;
    p.install_skills(&a, &[[109, 1]])?;
    p.runtime.network_identity = Some(owner);
    p.skill_environment.network_identity = Some(owner);
    for remote in [false, true] {
        p.runtime.controlling = !remote;
        for right in [false, true] {
            for variant in [0u8, 1, 2] {
                let packet = PassiveObjectPacket {
                    owner,
                    identity: [passive_network(0), 91],
                    secondary: [u16::MAX, 0],
                    index: 23066,
                    parameter: 1,
                    motion: moving::movement(&doc, [350, 230, 135], right)?,
                    data: vec![variant],
                };
                let pkt = PassiveObjectPacket::<ParticleMovement>::decode_particle(
                    &packet.encode_particle()?,
                )?;
                for mode in 0..5 {
                    let mut w = ObjectWorld::default();
                    w.install_scene(owner, remote, [].into());
                    crate::global::projectile::AddObject(&mut w,
                        ObjectSpawn {
                            definition: template.clone(),
                            level: pkt.parameter,
                            master: Some(Key::Character(owner)),
                        },
                        Some(doc.clone()),
                        moving::initial_motion(&pkt.motion, 0),
                        false,
                        Some((pkt.identity[0], Some(pkt.identity[1]))),
                    )?;
                    let o = &mut w.instances[0];
                    o.install_mage_parameters(
                        &p.runtime,
                        &mut p.skill_environment.modifier,
                        &pkt.data,
                    )?;
                    let mut now = 20;
                    o.update(now, [350, 230, 0], true)?;
                    let mut at = o.position();
                    assert!(at[2] > 0);
                    match mode {
                        0 | 1 => {
                            let hit = HitPacket {
                                attacker: pkt.identity,
                                target: [0x111, 10],
                                contact_x_bits: 320f32.to_bits(),
                                contact_remaining: [0; 5],
                                stuck: mode == 1,
                                random_seed: 1,
                            };
                            let hit = HitPacket::decode_body(&hit.encode_body())?;
                            o.complete_notified_hit(&hit, false, now)?;
                            o.frost_spin_impact(true);
                        }
                        2 | 4 => {
                            // 原始三轴参数下，545 ms 的 Z 为 135 + 43 - 178，550 ms 已穿过地面。
                            if mode == 4 {
                                now = 545;
                                o.update(now, [350, 230, 0], true)?;
                                assert_eq!(o.position()[2], 0);
                            } else {
                                while o.position()[2] > 0 && now < 2000 {
                                    now += 10;
                                    o.update(now, [350, 230, 0], true)?;
                                }
                                assert!(o.position()[2] < 0);
                            }
                            at = o.position();
                            at[2] += 30;
                            o.frost_spin_impact(false);
                        }
                        _ => o.destroy()?,
                    }
                    let origins = o
                        .outputs
                        .iter()
                        .filter_map(|(_, pos, _, cmd)| {
                            matches!(cmd, Command::ParticleAt(path) if path == DESTROY)
                                .then_some(*pos)
                        })
                        .collect::<Vec<_>>();
                    let expected = variant == 2 && mode != 3;
                    assert_eq!(origins, if expected { vec![at] } else { vec![] });
                    let mut scene = ParticleScene::default();
                    scene.quality = 2;
                    scene.advance(&a, &mut w, now)?;
                    assert_eq!(scene.particles.len(), if expected { 2 } else { 0 });
                }
            }
        }
    }
    Ok(())
}
