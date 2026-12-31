//! 同版脚本装载、05 状态、15 创建和控制席/观察席的 13 接触。
use super::*;
use crate::{
    action::{Candidate, Key, Kind},
    character::StateRequest,
    jobs::{player::PlayerCharacter, priest::CNPriest},
    passive_object::HoldTarget,
};
use dnf_protocol::peer::HitPacket;
const OWNER: [u16; 2] = [0x111, 7];
const TARGET: [u16; 2] = [0x222, 4];
const POS: [i32; 3] = [510, 230, 0];

/// 读取项目使用的 Citris-60 脚本。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 由实际持有标志触发职业允许表重算。
fn placed(p: &mut PlayerCharacter, yes: bool) -> Result<()> {
    p.runtime.resources.motions.setCarryWeapon(!yes);
    p.runtime.refresh_availability(&CNPriest)
}

/// 构造具有场景双标识和共同碰撞门的对战双方。
fn actor(a: &Archive, weapon: usize, remote: bool, skills: &[[u8; 2]]) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 4, [400., 230., 0.], weapon, 0, 60, 2)?;
    p.install_skills(a, skills)?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.runtime.resources.facing = MovementDirection::Right;
    let me = Candidate {
        key: Key::Character(OWNER),
        network: Some(OWNER),
        kind: Kind::Character(4),
        team: Some(1),
        position: p.runtime.position(),
        right: true,
        level: 60,
        hp: Some(1000),
        max: Some(1000),
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    };
    let target = Candidate {
        key: Key::Monster(TARGET),
        network: Some(TARGET),
        kind: Kind::Monster(2),
        team: Some(2),
        position: POS,
        ..me
    };
    p.objects.install_scene(OWNER, remote, [me, target].into());
    p.objects.hold_targets = [HoldTarget {
        key: target.key,
        height: 90,
        hittable: true,
        grabbable: false,
        grabbable_without_flag: false,
    }]
    .into();
    p.objects.reference_hp = Some(500);
    p.particles.configure(
        crate::particle_quality::EffectFrame {
            local_owner: !remote,
            ..Default::default()
        },
        &Default::default(),
    );
    Ok(p)
}

/// 回放实际网络状态参数。
fn enter(p: &mut PlayerCharacter, st: CharacterState, arguments: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state: st,
        arguments,
        priority: 1,
        sent: true,
    })
}

/// 从本次有效施法时间及静态列取值。
fn cast(p: &mut PlayerCharacter) -> Result<()> {
    let s = &p.runtime.skills.skills[&BOXER];
    let args = Casting::arguments(
        BOXER,
        s.casting_time(&mut p.skill_environment),
        s.static_data(1, Some(&mut p.skill_environment)),
        3,
    );
    enter(p, CharacterState::Casting, args.to_vec())?;
    enter(p, CharacterState::Casting, vec![1])
}

/// 对 15 做编码、解码、错席、错值和重播验证。
fn transfer<const N: usize>(
    host: &mut PlayerCharacter,
    peer: &mut PlayerCharacter,
    now: i32,
) -> Result<StationaryObjectPacket<N>> {
    let mut sent = vec![];
    host.objects.publish_creations(0, &mut sent)?;
    host.objects.publish_creations(0, &mut sent)?;
    assert_eq!(sent.len(), 1);
    let p = StationaryObjectPacket::<N>::decode_body(&sent[0].body)?;
    let mut bad = p.clone();
    bad.data[N - 1] ^= 1;
    assert!(!peer.receive_skill_object(p.clone(), 1, now)?);
    assert!(!peer.receive_skill_object(bad, 0, now)?);
    assert!(peer.receive_monk_object(&sent[0].body, 0, now)?);
    assert!(!peer.receive_skill_object(p.clone(), 0, now)?);
    Ok(p)
}

/// 五个武器子类、武器离手、换武器、回收、单影双影、决斗与地下城的 05。
#[test]
fn weapons_and_cast() -> Result<()> {
    let a = archive()?;
    let (_, chr) = dnf_pvf::character::Document::for_job(&a, 4)?;
    let equalization = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for weapon in 0..5 {
        let mut skills = vec![[35, 5], [37, 1]];
        if weapon % 2 == 0 {
            skills.push([36, 1]);
        }
        let mut p = actor(&a, weapon, false, &skills)?;
        if weapon >= 3 {
            p.install_pvp_skills(&a, &equalization, &[])?;
        }
        placed(&mut p, false)?;
        assert!(!p.runtime.skills.skills[&BOXER].enabled_for_state);
        assert!(p.runtime.skills.skills[&STORM].enabled_for_state);
        assert!(cast(&mut p).is_err());
        placed(&mut p, true)?;
        assert!(p.runtime.skills.skills[&BOXER].enabled_for_state);
        cast(&mut p)?;
        assert!(p.runtime.common_skills.active(BOXER));
        let shadow = p
            .priest_apparition
            .as_ref()
            .unwrap()
            .shadow
            .as_ref()
            .unwrap();
        let delay = i32::from(shadow.delay);
        let n = shadow.live.as_ref().unwrap().strikes.len();
        assert_eq!(n, if weapon % 2 == 0 { 2 } else { 1 });
        p.update(1, &Default::default(), None)?;
        p.update(delay + 1, &Default::default(), None)?;
        assert_eq!(p.effects.shadow_boxers.len(), n);
        p.update(2 * delay + 1, &Default::default(), None)?;
        assert_eq!(p.effects.shadow_boxers.len(), n);
        p.change_weapon(&a, &chr, (weapon + 1) % 5)?;
        placed(&mut p, false)?;
        p.update(2 * delay + 2, &Default::default(), None)?;
        assert!(p.effects.shadow_boxers.is_empty());
        assert!(!p.runtime.common_skills.active(BOXER));
        enter(&mut p, state(), vec![])?;
        let rate = p.runtime.skills.skills[&STORM]
            .attack_percent(0, Some(&mut p.skill_environment.modifier));
        assert_eq!(p.runtime.resources.motions.attack.damage_bonus, rate - 100);
    }
    Ok(())
}

/// 24007 和 24025 各自只学习所需技能，第二击重新取值，不能借同一个 13 命中两次或改换受体。
#[test]
fn pursuit_peers() -> Result<()> {
    let a = archive()?;
    for shadow in [false, true] {
        let skills = if shadow {
            vec![[35, 5], [36, 1]]
        } else {
            vec![[16, 10]]
        };
        let mut host = actor(&a, 2, false, &skills)?;
        let mut peer = actor(&a, 2, true, &skills)?;
        let bounds = CollisionBox {
            origin: [505., 225., 5.],
            size: [10., 10., 24.],
        };
        for p in [&mut host, &mut peer] {
            placed(p, true)?;
            if shadow {
                cast(p)?;
            }
            p.runtime.resources.motions.attack.damage = 100.;
            p.runtime.resources.motions.attack.push_aside = 172;
            let skills = p.priest_apparition.as_mut().unwrap();
            if shadow {
                skills.contact(&p.runtime, &mut p.objects, TARGET, POS, bounds)?;
            } else {
                assert!(skills.shadow.is_none());
                skills.contact_extra(
                    &p.runtime,
                    &mut p.objects,
                    TARGET,
                    POS,
                    bounds,
                    vec![(0, -84), (0, -84)],
                    43,
                    false,
                )?;
            }
        }
        let msg = transfer::<25>(&mut host, &mut peer, 0)?;
        assert_eq!(msg.index, if shadow { SHADOW } else { CORKSCREW });
        let delay = i32::from(u16::from_le_bytes(msg.data[22..24].try_into()?));
        for t in [0, delay - 1, delay, 2 * delay] {
            for p in [&mut host, &mut peer] {
                p.objects.advance(t, p.runtime.position(), true)?;
            }
            let o = &mut host.objects.instances[0];
            let other = &mut peer.objects.instances[0];
            let key = Key::Monster(TARGET);
            assert!(other.take_native_contact_for(key).is_none());
            if t < delay {
                assert!(!o.has_native_contact_for(key));
                continue;
            }
            let (hit, flags) = o.take_native_contact_for(key).context("missing pursuit")?;
            assert_eq!(flags, [1, 1]);
            assert_eq!(hit.center(), bounds.center());
            assert!(o.take_native_contact_for(key).is_none());
            let (contact_x_bits, contact_remaining) =
                crate::combat::hit_dispatch::quantize_hit_contact(hit);
            let mut h = HitPacket {
                attacker: msg.identity,
                target: OWNER,
                contact_x_bits,
                contact_remaining,
                stuck: false,
                random_seed: t as u16,
            };
            let start = 4 + (t / delay - 1) as usize * 6;
            let value = i16::from_le_bytes(msg.data[start + 4..start + 6].try_into()?);
            for instance in [o, other] {
                h.target = OWNER;
                assert!(!instance.register_monster_contact(2, &h));
                h.target = TARGET;
                assert!(instance.register_monster_contact(2, &h));
                assert!(!instance.register_monster_contact(2, &h));
                let atk = instance.attack.as_ref().unwrap();
                assert_eq!(atk.push_aside, 172);
                assert_eq!(atk.damage_bonus, i32::from(value));
            }
        }
        host.objects
            .advance(2 * delay + 1, host.runtime.position(), true)?;
        assert!(host.objects.instances.is_empty() || host.objects.instances[0].dead);
    }
    Ok(())
}

/// 使用 37 的帧门推进，控制者独占 15 与转向，观察者只接收。验证命中前后和生命周期。
#[test]
fn hurricane_peers() -> Result<()> {
    let a = archive()?;
    let mut host = actor(&a, 4, false, &[[37, 2]])?;
    let mut peer = actor(&a, 4, true, &[[37, 2]])?;
    for p in [&mut host, &mut peer] {
        enter(p, state(), vec![])?;
    }
    let mut now = 0;
    while host.objects.instances.is_empty() && now < 3000 {
        now += 10;
        for p in [&mut host, &mut peer] {
            p.update(now, &Default::default(), None)?;
        }
    }
    assert!(peer.objects.instances.is_empty());
    let msg = transfer::<13>(&mut host, &mut peer, now)?;
    assert_eq!(msg.index, HURRICANE);
    let life = i32::from_le_bytes(msg.data[9..].try_into()?);
    for p in [&mut host, &mut peer] {
        let o = &mut p.objects.instances[0];
        assert_eq!(o.attached.len(), 5);
        let normal = o.attack.as_ref().unwrap().damage_rate_percent;
        use crate::combat::{hit_receive::AttackModifierPhase, target_kind::HitTarget};
        let target = HitTarget::Monster(&[7, 8, 9]);
        o.contact_modifiers(AttackModifierPhase::Before, target, |_| true);
        assert_eq!(
            o.attack.as_ref().unwrap().damage_rate_percent,
            normal * (u16::from_le_bytes([msg.data[6], msg.data[7]]) as f32 * 0.01)
        );
        o.contact_modifiers(AttackModifierPhase::After, target, |_| true);
        assert_eq!(o.attack.as_ref().unwrap().damage_rate_percent, normal);
        for t in [now + 160, now + 260] {
            p.objects.advance(t, p.runtime.position(), true)?;
        }
    }
    let mut sent = vec![];
    host.objects
        .collect_native_motion(OWNER, [1, 1], 0, now + 260, &mut sent);
    assert!(!sent.is_empty());
    peer.objects
        .collect_native_motion(OWNER, [1, 1], 0, now + 260, &mut sent);
    assert_eq!(sent.len(), 1);
    use dnf_protocol::peer::ObjectMessage;
    let event =
        ObjectMessage::decode(&sent[0], [1, 1], OWNER, |id| peer.objects.native_motion(id))?
            .context("missing native motion")?;
    let ObjectMessage::Motion(motion) = event else {
        anyhow::bail!("unexpected packet")
    };
    assert_eq!(motion.object, msg.identity);
    assert_ne!(motion.velocity, [0.; 3]);
    assert_eq!(
        peer.objects.receive_native_motion(OWNER[1], 1, &motion)?,
        Some(false)
    );
    assert_eq!(
        peer.objects.receive_native_motion(OWNER[1], 0, &motion)?,
        Some(true)
    );
    assert_eq!(peer.objects.instances[0].motion.velocity, motion.velocity);
    assert_eq!(peer.objects.instances[0].motion.position, motion.position);
    host.objects
        .advance(now + life, host.runtime.position(), true)?;
    assert!(host.objects.instances.is_empty() || host.objects.instances[0].dead);
    Ok(())
}

/// 35、36 和 37 的所有原等级行，核对 7765A4 和 776620 写回与两档的首份及后续透明度。
#[test]
fn original_values() -> Result<()> {
    let j: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../docs/pvf-script/evidence/monk-apparition.json"
    ))?;
    let a = archive()?;
    for (mode, quality) in [0, 2].into_iter().enumerate() {
        for index in 0..=1 {
            assert_eq!(j["alpha"][mode][index], alpha(quality, index));
        }
    }
    for (i, row) in j["rotations"].as_array().unwrap().iter().enumerate() {
        for (sample, bits) in row.as_array().unwrap().iter().enumerate() {
            let rotation = super::super::objects::corkscrew_rotation(i as i32, sample as u32);
            assert_eq!(*bits, rotation.to_bits(), "{i}/{sample}");
        }
    }
    let mut p = actor(&a, 0, false, &[[35, 5], [36, 1], [37, 1]])?;
    placed(&mut p, true)?;
    for (rank, entry) in j["dungeon"]["strikes"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        p.runtime.skills.skills.get_mut(&BOXER).unwrap().level = rank as i32 + 1;
        let s = p
            .priest_apparition
            .as_mut()
            .unwrap()
            .shadow
            .as_mut()
            .unwrap();
        s.begin(
            &mut p.runtime,
            &mut p.skill_environment.modifier,
            &mut p.objects,
        )?;
        let live = s.live.as_ref().unwrap();
        assert_eq!(entry[0], live.duration);
        for (i, &(fixed, pct)) in live.strikes.iter().enumerate() {
            assert_eq!(entry[1], fixed);
            assert_eq!(entry[i + 2], pct);
        }
        s.stop(&mut p.runtime, &mut p.effects);
    }
    for section in ["dungeon", "pvp"] {
        if section == "pvp" {
            let table = Arc::new(
                dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
                    .pvp_equalization()?,
            );
            p.install_pvp_skills(&a, &table, &[])?;
        }
        for (id, name) in [(BOXER, "boxer"), (STORM, "hurricane")] {
            let s = &p.runtime.skills.skills[&id];
            for (col, value) in j[section][name].as_array().unwrap().iter().enumerate() {
                assert_eq!(*value, s.static_data(col as i32, None));
            }
        }
        for (rank, entry) in j[section]["wind"].as_array().unwrap().iter().enumerate() {
            for col in 0..3 {
                assert_eq!(
                    entry[col],
                    p.runtime.skills.skills[&STORM].level_data(col as i32, rank as i32 + 1, None)
                );
            }
        }
    }
    Ok(())
}

/// 16 的三组最低学习等级、视觉角度和 15 的两种长度。用 13 发出的同一次接触在观察端预登记。
#[test]
fn corkscrew_by_skill() -> Result<()> {
    use crate::combat::{character_hit::HitCharacter, hit_receive::HitCallback};
    let a = archive()?;
    let bounds = CollisionBox::from_bounds([480, 210, 33, 20, 8, 16]);
    for (column, attack) in [56, 58, 31].into_iter().enumerate() {
        let skills = [[16, 10], [2, 1], [attack as u8, 1]];
        let mut source = actor(&a, 2, false, &skills)?;
        let mut remote = actor(&a, 2, true, &skills)?;
        let stat = |i| source.runtime.skills.skills[&16].static_data(i, None);
        let threshold = stat(column as i32);
        let n = stat(column as i32 + 3);
        let delay = stat(6);
        let react = stat(7);
        let pct = source.runtime.skills.skills[&16].level_data(column as i32, threshold, None);
        for p in [&mut source, &mut remote] {
            placed(p, true)?;
            if attack == 31 {
                enter(
                    p,
                    CharacterState::for_job(PriestState::GorgeousCombination),
                    vec![],
                )?;
            } else {
                enter(p, CharacterState::for_job(PriestState::Ducking), vec![])?;
                enter(
                    p,
                    CharacterState::for_job(PriestState::DuckingAttack),
                    vec![attack],
                )?;
            }
            let before = p.objects.effects.len();
            for level in [threshold - 1, threshold] {
                p.runtime.skills.skills.get_mut(&16).unwrap().level = level;
                p.body_hit_callback(
                    HitCallback::Attacker,
                    TARGET,
                    [490, 214, 0],
                    bounds,
                    true,
                    None,
                    false,
                )?;
                assert_eq!(
                    p.objects.effects.len(),
                    before + usize::from(level == threshold)
                );
            }
            let effect = p
                .objects
                .effects
                .last()
                .context("missing CorkscrewMastery/Hit.ani")?;
            assert!(effect.path.ends_with("corkscrewmastery/hit.ani"));
            assert_eq!(effect.position, [490, p.runtime.position()[1].max(214), 41]);
            let base = if attack == 58 { 90. } else { 0. };
            let angle = crate::global::math::ToDegree(effect.animation.rotation) - base;
            assert!((-20.001..=19.001).contains(&angle));
            assert!((angle - angle.round()).abs() < 0.001);
        }
        let mut messages = vec![];
        source.objects.publish_creations(0, &mut messages)?;
        assert_eq!(messages.len(), 1);
        let body = &messages[0].body;
        let (packet, data) = StationaryObjectPacket::<0>::decode_stationary_data(body)?;
        assert_eq!((packet.index, packet.parameter), (CORKSCREW, n));
        let hit = ShadowHit {
            target: TARGET,
            strikes: vec![(0, (pct - 100) as i16); n as usize],
            position: bounds.center(),
            delay: delay as u16,
            react: react == 1,
        };
        assert_eq!(data, hit.bytes());
        assert!(remote.receive_monk_object(body, 0, 0)?);
        assert!(!remote.receive_monk_object(body, 0, 0)?);
        assert_eq!(remote.objects.instances.len(), 1);
    }
    Ok(())
}

/// 装备与角色附加效果按当前等级修正。35 的归一化和 37 的网络创建都应读改后的列。
#[test]
fn equipment_and_buff() -> Result<()> {
    use crate::skill::{SkillDataSource, SkillModification};
    let a = archive()?;
    let mut p = actor(&a, 2, false, &[[35, 5], [36, 1], [37, 2]])?;
    placed(&mut p, true)?;
    let skill = &p.runtime.skills.skills[&BOXER];
    let duration = skill.level_data(0, skill.level, None);
    let wind = &p.runtime.skills.skills[&STORM];
    let bonus = wind.static_data(3, None);
    let extra = SkillModification {
        job: 4,
        skill: BOXER,
        index: 0,
        operation: 0,
        amount: 37,
        source: SkillDataSource::LevelInfo,
        mode: 14,
    };
    let slot = &mut p.skill_environment.modifier.slots[9];
    slot.equipment.push(extra.clone());
    slot.appendage.push(SkillModification {
        amount: 17,
        ..extra.clone()
    });
    slot.equipment.push(SkillModification {
        skill: STORM,
        index: 3,
        source: SkillDataSource::StaticData,
        ..extra
    });
    cast(&mut p)?;
    let shadow = p
        .priest_apparition
        .as_ref()
        .unwrap()
        .shadow
        .as_ref()
        .unwrap();
    assert_eq!(shadow.live.as_ref().unwrap().duration, duration + 54);
    let (_, bytes) = Wind::data(&p.runtime, &mut p.skill_environment.modifier)?;
    assert_eq!(
        i32::from(u16::from_le_bytes(bytes[6..8].try_into()?)),
        bonus + 37
    );
    Ok(())
}

/// 换房打断旧图的投掷，保留已成功挂接的时钟。武器回手或离开地下城才清理本人效果。
#[test]
fn interrupted_and_changed_room() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 0, false, &[[13, 1], [35, 5], [36, 1], [37, 1]])?;
    placed(&mut p, true)?;
    let s = &p.runtime.skills.skills[&BOXER];
    let args = Casting::arguments(
        BOXER,
        s.casting_time(&mut p.skill_environment),
        s.static_data(1, Some(&mut p.skill_environment)),
        3,
    );
    enter(&mut p, CharacterState::Casting, args.to_vec())?;
    let base = p
        .priest_apparition
        .as_ref()
        .unwrap()
        .shadow
        .as_ref()
        .unwrap()
        .base;
    assert!(
        p.effects.animations[base..base + 3]
            .iter()
            .any(|a| a.attached)
    );
    enter(&mut p, CharacterState::Standing, vec![])?;
    assert!(
        p.effects.animations[base..base + 4]
            .iter()
            .all(|a| !a.attached)
    );
    assert!(!p.runtime.common_skills.active(BOXER));
    cast(&mut p)?;
    p.update(1, &Default::default(), None)?;
    let s = p
        .priest_apparition
        .as_ref()
        .unwrap()
        .shadow
        .as_ref()
        .unwrap();
    let origin = s.live.as_ref().unwrap().start;
    assert!(!p.effects.shadow_boxers.is_empty());
    p.leave_room_objects(2)?;
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    assert!(p.runtime.common_skills.active(BOXER));
    assert!(p.effects.shadow_boxers.is_empty());
    let live = p
        .priest_apparition
        .as_ref()
        .unwrap()
        .shadow
        .as_ref()
        .unwrap()
        .live
        .as_ref()
        .unwrap();
    assert_eq!(live.start, origin);
    assert!(live.frames.is_empty() && live.opening.is_none());
    enter(&mut p, state(), vec![])?;
    p.leave_room_objects(3)?;
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    p.clear_object_effects()?;
    assert!(!p.runtime.common_skills.active(BOXER));
    assert!(p.runtime.resources.motions.isCarryWeapon());
    Ok(())
}
