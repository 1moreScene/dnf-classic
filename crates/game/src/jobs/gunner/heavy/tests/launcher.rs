//! 男枪炮师的学习、装备重算、武器拔击、按键和两席通知。
use super::*;
use crate::{character::character_entry::SkillLevelAdjustment, skill::learning};
use dnf_protocol::{
    Character,
    peer::{CHANGE_SKILL_EFFECT, SET_STATE, SetStatePacket},
    skill::SkillInfo,
};

/// 项目运行时读取的 PVF；Python 另核对对应原包散列。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 以真实转职和武器类型进入场景，观察席不做控制端采样。
pub(super) fn launcher(
    a: &Archive,
    skills: &[[u8; 2]],
    right: bool,
    peer: bool,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 2, [500., 300., 0.], 3, 0, 60, 2)?;
    let owner = [0x111, 10000];
    p.runtime.network_identity = Some(owner);
    p.skill_environment.network_identity = Some(owner);
    p.objects.install_scene(owner, peer, [].into());
    p.install_skills(a, skills)?;
    p.update(0, &Default::default(), None)?;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.runtime.controlling = !peer;
    Ok(p)
}

/// 54、65 的转职上限都是零。阿尔伯特与本职业导师对 40 的选择相反。
#[test]
fn gunner_launcher_learn() -> Result<()> {
    let a = archive()?;
    let mut c = Character {
        slot: 0,
        name: String::new(),
        job: 2,
        growth: 2,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    for (id, cap) in [(54, 20), (65, 10)] {
        let s = learning::load(&a, 2, id)?;
        for (growth, max) in [(2, 0), (0x11, 0), (0x12, cap), (0x13, 0), (0x14, 0)] {
            c.growth = growth;
            assert_eq!(learning::maximum(&s, id, &c), Ok(max));
            assert_eq!(learning::teacher_limit(&s, growth).unwrap_or(0), max);
        }
    }
    c.growth = 0x12;
    let s = learning::load(&a, 2, 54)?;
    let mut info = SkillInfo {
        skills: vec![[0, 39, 5], [1, 45, 4]],
        sp: 50,
        ..Default::default()
    };
    assert_eq!(learning::prepare(&s, 54, &c, &info), Err(13060));
    info.skills[1][2] = 5;
    c.level = 47;
    assert_eq!(learning::prepare(&s, 54, &c, &info), Err(1250));
    c.level = 48;
    assert_eq!(learning::prepare(&s, 54, &c, &info).unwrap().sp, 0);
    for (id, limit) in [(2, 10), (11, 5), (42, 5)] {
        let s = learning::load(&a, 2, id)?;
        assert!(learning::steal_offered(&a, 2, id)?);
        assert_eq!(learning::steal_limit(&s, 2), Some(limit));
        assert_eq!(learning::teacher_limit(&s, 2), None);
    }
    let s = learning::load(&a, 2, 40)?;
    assert_eq!(learning::teacher_limit(&s, 2), Some(20));
    assert_eq!(learning::steal_limit(&s, 2), None);
    for grow in [1, 3, 4] {
        assert!(learning::steal_limit(&s, grow).is_some());
    }
    Ok(())
}

/// 同一角色改装、精通升级、重新计算和卸装。刻意改变目标列，验证上一轮作用不会残留。
#[test]
fn gunner_launcher_mastery() -> Result<()> {
    let a = archive()?;
    let skills = [
        [21, 1],
        [44, 1],
        [40, 1],
        [73, 1],
        [80, 1],
        [81, 1],
        [54, 1],
    ];
    let mut p = launcher(&a, &skills, true, false)?;
    let gear = [SkillLevelAdjustment {
        job: 2,
        skill: 21,
        amount: 3,
    }];
    let m = &mut p.skill_environment.modifier;
    let bank = &mut p.runtime.skills;
    let maximums = bank
        .skills
        .iter()
        .map(|(&id, s)| (id, s.data.maximum_level))
        .collect();
    bank.skills.get_mut(&80).unwrap().mp_cost_rate = 0.82;
    bank.skills.get_mut(&81).unwrap().mp_cost_rate = 0.82;
    for equip in [&gear[..], &gear[..], &[][..]] {
        bank.recalculate_levels(2, &maximums, equip, &[], m);
        let rank = if equip.is_empty() { 1 } else { 4 };
        let s = &bank.skills[&21];
        assert_eq!(s.level, rank);
        let rate = (1. - f64::from(s.level_data(0, rank, None)) * f64::from(0.01_f32)) as f32;
        for id in [40, 54] {
            assert_eq!(bank.skills[&id].level, 2);
            assert_eq!(bank.skills[&id].mp_cost_rate, rate);
        }
        assert_eq!(bank.skills[&73].level, 1);
        for id in [80, 81] {
            assert_eq!(bank.skills[&id].mp_cost_rate, 0.82);
        }
    }
    for source in [21, 44] {
        let data = &mut bank.skills.get_mut(&source).unwrap().data;
        *data.static_data.iter_mut().find(|id| **id == 40).unwrap() = 73;
        if source == 21 {
            data.level_info[0][0] = 47;
        }
    }
    bank.recalculate_levels(2, &maximums, &[], &[], m);
    assert_eq!(bank.skills[&40].level, 1);
    assert_eq!(bank.skills[&40].mp_cost_rate, 1.);
    assert_eq!(bank.skills[&73].level, 2);
    assert!((bank.skills[&73].mp_cost_rate - 0.53).abs() < 0.00001);
    Ok(())
}

/// 70F68E 的独立弹在退出后坐后继续运行，直接命中触发一次定时器，改动列后验证每次 15 的实际数据。
#[test]
fn gunner_launcher_steyr() -> Result<()> {
    let a = archive()?;
    for (right, rank, pvp) in [(false, 1, false), (true, 5, true)] {
        let mut pair = [
            launcher(&a, &[[40, rank], [34, 2]], right, false)?,
            launcher(&a, &[[40, rank], [34, 2]], right, true)?,
        ];
        for p in &mut pair {
            if pvp {
                let doc = dnf_pvf::parameter::EtcParameterDocument::parse(
                    &a.read("etc/etcparameter.etc")?,
                )?;
                p.install_pvp_skills(&a, &Arc::new(doc.pvp_equalization()?), &[])?;
            }
            let data = &mut p.runtime.skills.skills.get_mut(&40).unwrap().data;
            data.static_data[3..=6].copy_from_slice(&[123, 130, 60, 2]);
            let s = &mut p.runtime.skills.skills.get_mut(&34).unwrap().data;
            s.level_info[2][1] = 153;
        }
        let [mut p, mut peer] = pair;
        p.runtime.skill_input.entries[0] = Some(40);
        let mut hits = vec![];
        let mut shot = None;
        for t in (1..2500).step_by(10) {
            peer.update(t, &Default::default(), None)?;
            directed_update(&mut p, t, t == 1, false)?;
            super::female::relay(&mut p, &mut peer)?;
            if t == 1 {
                let body = &p.runtime.resources.motions.getCurrentAnimation().unwrap().1;
                assert!(
                    body.clip.frames[2..=3]
                        .iter()
                        .any(|f| !f.attack_boxes.is_empty())
                );
                if !pvp {
                    assert_eq!(p.runtime.resources.motions.attack.damage_bonus, 53);
                }
            }
            let mut msgs = vec![];
            p.objects.publish_creations(1, &mut msgs)?;
            for msg in msgs {
                if shot.is_none() {
                    let packet = PassiveObjectPacket::<dnf_protocol::peer::ParticleMovement>::decode_particle(&msg.body)?;
                    assert_eq!(packet.index, 22203);
                    assert_eq!(packet.motion.landing, 3);
                    assert_eq!(
                        packet.motion.position,
                        [if right { 670 } else { 330 }, 300, 65]
                    );
                    assert!(!peer.receive_steyr_projectile(packet.clone(), 2)?);
                    assert!(peer.receive_steyr_projectile(packet.clone(), 1)?);
                    assert!(!peer.receive_steyr_projectile(packet, 1)?);
                    shot = Some(t);
                    for actor in [&mut p, &mut peer] {
                        let s = &actor.runtime.skills.skills[&40];
                        let o = actor
                            .objects
                            .instances
                            .iter_mut()
                            .find(|o| o.definition.index == 22203)
                            .unwrap();
                        assert_eq!(
                            o.attack.as_ref().unwrap().damage_bonus,
                            s.attack_percent(s.static_data(2, None), None) - 100
                        );
                        let bounds = crate::collision::CollisionBox {
                            origin: [510., 300., 48.],
                            size: [20., 8., 10.],
                        };
                        o.launcher_contact([0x111, 2000], [510, 300, 0], 100, bounds, t)?;
                        o.launcher_contact([0x111, 2001], [520, 310, 0], 90, bounds, t)?;
                    }
                } else {
                    let packet = StationaryObjectPacket::<36>::decode_body(&msg.body)?;
                    assert_eq!(packet.index, 22218);
                    assert_eq!(&packet.data[..2], &123u16.to_le_bytes());
                    assert_eq!(&packet.data[18..22], &[0x11, 1, 0xd0, 7]);
                    assert!(peer.receive_steyr_explosion(packet.clone(), 1, t)?);
                    assert!(!peer.receive_steyr_explosion(packet, 1, t)?);
                    hits.push(t - shot.unwrap());
                }
            }
            super::female::retire(&mut p, &mut peer, t)?;
        }
        assert_eq!(hits, [130, 190]);
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(p.objects.instances.is_empty() && peer.objects.instances.is_empty());
    }
    Ok(())
}

/// 724CB4 和 708E9F 的键组、状态时间与两套物件身份。在 15 到来前观察端绝不独立创建。
#[test]
fn gunner_launcher_cannon() -> Result<()> {
    let a = archive()?;
    for (down, rank, release, right) in [
        (true, 1, 10, false),
        (false, 7, 1700, true),
        (true, 7, 3000, false),
    ] {
        let mut p = launcher(&a, &[[73, rank]], right, false)?;
        let mut peer = launcher(&a, &[[73, rank]], right, true)?;
        p.runtime.skill_input.entries[0] = Some(73);
        let quality = if release == 10 {
            0
        } else if down {
            1
        } else {
            2
        };
        for q in [&mut p, &mut peer] {
            q.particles.quality = quality;
            let s = &mut q.runtime.skills.skills.get_mut(&73).unwrap().data;
            s.static_data[..7].copy_from_slice(&[270, 540, 330, 455, 781, 108, 151]);
            s.level_info[0][usize::from(rank) - 1] = 307;
            s.level_info[1][usize::from(rank) - 1] = 415;
        }
        let full = release > 10;
        let mut counts = [0; 3];
        let mut keys = BindingInputContext::default();
        for t in (1..3000).step_by(10) {
            peer.update(t, &Default::default(), None)?;
            let b = &mut p.skill_environment.bindings;
            keys.primary.set_key(b.shortcuts[0], t < release);
            keys.primary.set_key(b.keys[&1].key, down);
            let held = b.sample(&mut keys, &mut p.runtime, true);
            p.update(t, &held, None)?;
            let mut msgs = Vec::new();
            p.apply_notifications(Some(&mut msgs))?;
            for msg in msgs {
                match msg.opcode {
                    SET_STATE => {
                        let packet = SetStatePacket::decode_body(&msg.body)?;
                        peer.receive_state(&StateRequest {
                            state: CharacterState::from_native(packet.state.into()),
                            arguments: packet.arguments,
                            priority: 0,
                            sent: true,
                        })?;
                    }
                    CHANGE_SKILL_EFFECT => {
                        let effect = SkillEffectPacket::<4>::decode_body(&msg.body)?;
                        use crate::jobs::player::dispatch_character_effect;
                        let body = effect.message().body;
                        let mut calls = 0;
                        for expected in [true, false] {
                            assert_eq!(dispatch_character_effect(&body, |id| {
                                calls += 1;
                                assert_eq!(id, effect.identity);
                                Some(&mut peer)
                            })?, Some(expected));
                        }
                        assert_eq!(calls, 2);
                        assert_eq!(dispatch_character_effect(&body, |_| None)?, Some(false));
                        assert_eq!(dispatch_character_effect(&body[..body.len()-1], |_| panic!("残包查找受体"))?, None);

                        counts[0] += 1;
                    }
                    _ => {}
                }
            }
            let mut objects = vec![];
            p.objects.publish_creations(1, &mut objects)?;
            for msg in objects {
                if counts[1] == 0 {
                    let shot = PassiveObjectPacket::decode_body(&msg.body)?;
                    assert_eq!(shot.index, 22238);
                    assert_eq!(shot.parameter, if full { 315 } else { 207 });
                    assert_eq!(shot.motion.speed, [if full { 781 } else { 455 }; 2]);
                    assert_eq!(shot.motion.pitch, if down { -23 } else { 0 });
                    assert_eq!(shot.motion.right, right);
                    assert_eq!(shot.motion.life, 0);
                    let flashes = p
                        .objects
                        .effects
                        .iter()
                        .filter(|e| e.path.contains("/cannonball/shoot"))
                        .map(|e| e.reference.as_ref().unwrap().before)
                        .collect::<Vec<_>>();
                    if quality > 1 {
                        assert_eq!(flashes, [false, false, true]);
                    } else {
                        assert_eq!(flashes, [false]);
                    }
                    assert_eq!(shot.data[0], u8::from(full));
                    assert_eq!(&shot.data[1..5], &330i32.to_le_bytes());
                    assert!(peer.objects.instances.is_empty());
                    peer.receive_passive(shot.clone())?;
                    assert!(peer.receive_passive(shot).is_err());
                    counts[1] += 1;
                } else {
                    let explosion = StationaryObjectPacket::<4>::decode_body(&msg.body)?;
                    assert_eq!(explosion.index, 22239);
                    assert_eq!(explosion.data, [151, 0, 59, 1]);
                    assert!(peer.receive_cannon_explosion(explosion.clone(), 1, t)?);
                    assert!(!peer.receive_cannon_explosion(explosion, 1, t)?);
                    counts[2] += 1;
                }
            }
            super::female::retire(&mut p, &mut peer, t)?;
        }
        assert_eq!(counts, [1, 1, usize::from(full)]);
        for actor in [&p, &peer] {
            assert!(actor.effects.stationary.is_empty());
            assert!(
                !actor
                    .objects
                    .effects
                    .iter()
                    .any(|e| e.path.contains("/cannonball/shoot"))
            );
        }
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}

/// 71BED3 的霸体只在拔枪段。切到等待松开时应消失，换房后控制席和接收席都不得继续蓄力。
#[test]
fn gunner_launcher_cannon_room() -> Result<()> {
    let a = archive()?;
    let mut p = launcher(&a, &[[73, 1]], true, false)?;
    let mut peer = launcher(&a, &[[73, 1]], true, true)?;
    p.runtime.skill_input.entries[0] = Some(73);
    let mut armor = false;
    for t in (1..2000).step_by(10) {
        peer.update(t, &Default::default(), None)?;
        directed_update(&mut p, t, true, false)?;
        super::female::relay(&mut p, &mut peer)?;
        armor |= p.runtime.resources.motions.object_damage_type() == Some(1);
        if p.gunner.as_ref().unwrap().aiming_cannon() {
            assert!(armor);
            for q in [&mut p, &mut peer] {
                assert_eq!(q.runtime.resources.motions.object_damage_type(), None);
                q.leave_room_objects(t)?;
                assert_eq!(q.runtime.action.state, CharacterState::Standing);
                assert!(!q.gunner.as_ref().unwrap().aiming_cannon());
                assert!(q.objects.instances.is_empty());
                assert!(!q.receive_cannon_release(SkillEffectPacket {
                    identity: [0x111, 10000],
                    skill: 73,
                    data: 1500i32.to_le_bytes()
                }));
            }
            return Ok(());
        }
    }
    anyhow::bail!("未进入加农炮蓄力")
}
