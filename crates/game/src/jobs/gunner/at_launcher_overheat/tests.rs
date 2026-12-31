//! 对照 705590、705660 的原 CPU 样本，并通过快捷栏、指令和对等消息驱动实际子对象。
use super::*;
use crate::{
    character::{
        StateRequest, character_entry::SkillLevelAdjustment, equipment::EquipmentRules,
        input::LogicalKey, movement::MovementDirection, skill_use::SkillUseNotification,
        state::CharacterState,
    },
    input::BindingInputContext,
    jobs::gunner::{GunnerState, launcher},
    random::SeededRandom,
    skill::{SkillDataSource, SkillModification},
};
use anyhow::Result;
use dnf_protocol::peer::{
    CHANGE_SKILL_EFFECT, ObjectMessage, SET_STATE, SetStatePacket, StationaryObjectPacket,
};
use dnf_pvf::Archive;
use std::sync::Arc;

const OWNER: [u16; 2] = [0x111, 10000];
const LEVELS: [[u8; 2]; 5] = [[4, 1], [12, 1], [39, 1], [41, 1], [62, 1]];

/// 读取运行中的同一份 Script.pvf，绝不将另一职业的技能实例移入女枪。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 两席分别装配角色和控制权，技能 93 从女枪技能表读取。
fn actor(a: &Archive, job: u8, rank: u8, peer: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [300., 300., 0.], 0, 0, 60, 2)?;
    p.runtime.network_identity = Some(OWNER);
    p.skill_environment.network_identity = Some(OWNER);
    p.runtime.controlling = !peer;
    p.objects.install_scene(OWNER, peer, [].into());
    let mut skills = LEVELS.to_vec();
    if job == 5 {
        skills.push([93, rank]);
    }
    p.install_skills(a, &skills)?;
    for (index, id) in [39, 62].into_iter().enumerate() {
        let slots = &mut p.runtime.skill_input.entries;
        let source = slots.iter().position(|v| *v == Some(id)).unwrap();
        slots.swap(index, source);
    }
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 从控制端送 05 和 1A，接收端不执行技能使用，不预测物件创建。
fn relay(
    local: &mut PlayerCharacter,
    peer: &mut PlayerCharacter,
) -> Result<Vec<SkillEffectPacket<1>>> {
    let mut out = Vec::new();
    local.apply_notifications(Some(&mut out))?;
    let mut effects = vec![];
    for msg in out {
        match msg.opcode {
            SET_STATE => {
                let state = SetStatePacket::decode_body(&msg.body)?;
                assert_eq!([state.network_id, state.object_id], OWNER);
                peer.receive_state(&StateRequest {
                    state: CharacterState::from_native(state.state.into()),
                    arguments: state.arguments,
                    priority: 0,
                    sent: true,
                })?;
            }
            CHANGE_SKILL_EFFECT => {
                let effect = SkillEffectPacket::<1>::decode_body(&msg.body)?;
                assert!(peer.receive_skill_effect(effect.clone())?);
                effects.push(effect);
            }
            _ => {}
        }
    }
    Ok(effects)
}

/// 触控和键盘最终都使用相同的角色绑定和按住键组。
fn advance(p: &mut PlayerCharacter, now: i32, input: &mut BindingInputContext) -> Result<()> {
    let held = p
        .skill_environment
        .bindings
        .sample(input, &mut p.runtime, true);
    p.update(now, &held, None)
}

/// 用实际 62 快捷键启动和完成施法，记录装配时刻而非按下时刻。
fn start_buff(p: &mut PlayerCharacter, mut peer: Option<&mut PlayerCharacter>) -> Result<i32> {
    let mut input = BindingInputContext::default();
    let shortcut = p.skill_environment.bindings.shortcuts[1];
    for now in (10..=2500).step_by(10) {
        input.primary.set_key(shortcut, now == 10);
        advance(p, now, &mut input)?;
        if let Some(q) = peer.as_deref_mut() {
            q.update(now, &Default::default(), None)?;
            relay(p, q)?;
        } else {
            p.apply_local_notifications()?;
        }
        if now == 10 {
            assert_eq!(p.runtime.action.state, CharacterState::Buff);
            assert!(p.runtime.skill_effects.launcher_equipment.is_none());
            let male = p.skill_environment.job == 2;
            assert_eq!(p.effects.launcher_buff.is_some(), male);
            if let Some(range) = p.effects.launcher_buff.clone() {
                for (layer, order) in p.effects.animations[range].iter().zip([-1, 1, 2]) {
                    assert_eq!(layer.layer, order);
                    assert_eq!(layer.animation.speed_percent, p.runtime.resources.animation_percent);
                }
            }
        }
        if p.runtime.common_skills.active(62) {
            return Ok(now);
        }
    }
    anyhow::bail!("未完成潜能爆发施法")
}

/// 通过 62 生效和失效比较 CPU 样本的全部七个正例与三个负例，PvP 不沿用副本表。
#[test]
fn at_launcher_overheat_original_rates() -> Result<()> {
    #[derive(serde::Deserialize)]
    struct Evidence {
        samples: Vec<(i32, u8, i32, u8, f64, f64, i32)>,
    }
    let samples = serde_json::from_str::<Evidence>(include_str!(
        "../../../../../../docs/pvf-script/evidence/at_launcher_overheat.json"
    ))?
    .samples;
    let a = archive()?;
    let mut checked = 0;
    for (mode, boost) in [(0, 0.), (1, 0.), (0, 0.25)] {
        let mut p = actor(&a, 5, 5, false)?;
        if mode == 1 {
            let pvp = Arc::new(
                dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
                    .pvp_equalization()?,
            );
            p.install_pvp_skills(&a, &pvp, &[])?;
        }
        if boost != 0. {
            p.runtime
                .skills
                .skills
                .get_mut(&62)
                .unwrap()
                .data
                .level_info[2][0] = 25;
            start_buff(&mut p, None)?;
        }
        for &(id, scene, level, sealed, add, rate, _) in &samples {
            if scene != mode || boost != add {
                continue;
            }
            let s = p.runtime.skills.skills.get_mut(&93).unwrap();
            s.level = level;
            s.sealed = sealed != 0;
            p.apply_local_notifications()?;
            let got = launcher::attack_rate(&p.runtime, &mut p.skill_environment.modifier, id);
            assert!(
                (got - rate).abs() < 1e-12,
                "id={id} mode={mode} level={level} got={got}, expected={rate}"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 50);
    Ok(())
}

/// 装备加等级、对列加值、技能功能封印、远端重复 1A 和错误字段。
#[test]
fn at_launcher_overheat_toggle_and_gear() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 5, 1, false)?;
    let mut q = actor(&a, 5, 1, true)?;
    let mut levels = LEVELS.to_vec();
    levels.push([93, 1]);
    for actor in [&mut p, &mut q] {
        actor.install_skills_with_equipment(
            &a,
            &levels,
            &[SkillLevelAdjustment {
                job: 5,
                skill: 93,
                amount: 4,
            }],
        )?;
        assert_eq!(actor.runtime.skills.skills[&93].level, 5);
        actor.skill_environment.modifier.slots[9]
            .equipment
            .push(SkillModification {
                job: 5,
                skill: 93,
                index: 1,
                source: SkillDataSource::LevelInfo,
                operation: 0,
                amount: 11,
                mode: 14,
            });
        assert_eq!(
            attack_bonus(&actor.runtime, &mut actor.skill_environment.modifier, 14),
            23. * f64::from(0.01_f32)
        );
    }
    let slot = p
        .runtime
        .skill_input
        .entries
        .iter()
        .position(|v| *v == Some(93))
        .unwrap() as u8;
    for sealed in [true, false] {
        assert_eq!(p.runtime.toggle_skill_command(slot, 93)?, Some(sealed));
        // +338 和 +3D18 在发送前可以不同，攻击倍率必须仍取上次收到的角色位。
        assert_eq!(attack_bonus(&p.runtime, &mut p.skill_environment.modifier, 14) > 0., sealed);
        let out = relay(&mut p, &mut q)?;
        assert_eq!(out.len(), 1);
        let packet = out[0].clone();
        assert_eq!((packet.skill, packet.data), (93, [u8::from(sealed)]));
        use crate::jobs::player::dispatch_character_effect;
        let wrong = SkillEffectPacket { identity: packet.identity, skill: packet.skill, data: [0, 0] };
        assert_eq!(dispatch_character_effect(&wrong.message().body, |_| Some(&mut q))?, Some(false));
        let other = SkillEffectPacket { identity: packet.identity, skill: packet.skill, data: [0; 4] };
        assert_eq!(dispatch_character_effect(&other.message().body, |_| panic!("未知四字节通知"))?, None);
        // 同为四字节，蓝拳机枪刺拳与枪手尼尔狙击共号，斗神挥击与空战机械也不能交叉解释。
        for skill in [
            crate::jobs::priest::monk::MACHINE_GUN_JAB,
            crate::jobs::mage::battle_mage::teana::TEANA,
            crate::jobs::mage::witch::broom::BLACK_MANTLE,
            crate::jobs::fighter::striker_combo::BEAT,
        ] {
            let foreign = SkillEffectPacket { skill: skill as u8, ..other };
            let mut calls = 0;
            assert_eq!(dispatch_character_effect(&foreign.message().body, |id| {
                calls += 1;
                assert_eq!(id, packet.identity);
                Some(&mut q)
            })?, Some(false));
            assert_eq!(calls, 1);
        }
        assert_eq!(dispatch_character_effect(&packet.message().body, |_| Some(&mut q))?, Some(true));
        assert!(!p.receive_skill_effect(packet.clone())?);
        assert!(!q.receive_skill_effect(SkillEffectPacket {
            identity: [0; 2],
            ..packet.clone()
        })?);
        assert!(!q.receive_skill_effect(SkillEffectPacket {
            data: [2],
            ..packet
        })?);
        assert_eq!(q.runtime.skill_effects.overheat_sealed, sealed);
        assert!(!q.runtime.skills.skills[&93].sealed);
        assert!(q.take_overheat_effect().is_none());
        assert!(relay(&mut p, &mut q)?.is_empty());
        if sealed {
            for actor in [&mut p, &mut q] {
                actor.leave_room_objects(10)?;
                assert!(!actor.runtime.skill_effects.overheat_sealed);
            }
            assert!(p.runtime.skills.skills[&93].sealed);
            let resent = relay(&mut p, &mut q)?;
            assert_eq!(resent.len(), 1);
            assert_eq!(resent[0].data, [1]);
            assert!(q.runtime.skill_effects.overheat_sealed);
        }
        for actor in [&mut p, &mut q] {
            assert_eq!(
                attack_bonus(&actor.runtime, &mut actor.skill_environment.modifier, 14) > 0.,
                !sealed
            );
        }
    }
    Ok(())
}

/// 通过原 EQU 注册表取得第 9 槽的有效穿戴物和耐久规则。
fn cannon(a: &Archive, id: u32) -> Result<crate::character::equipment::EquipmentBonuses> {
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(a)?;
    EquipmentRules::load(a)?.collect(
        a,
        &catalog,
        5,
        &[dnf_protocol::player::EquippedItem {
            id,
            slot: 9,
            durability: 5,
            additional: 0,
            attribute: 0,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        }],
    )
}

/// 真实手炮和 19 使用通知只采样一次。变动 L0、切换封印或交给远端后，检查第 9 槽磨损请求。
#[test]
fn at_launcher_overheat_weapon_wear() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 5, 1, false)?;
    let bonuses = cannon(&a, 32232)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&a, 5)?;
    bonuses.install_wear(&mut p.runtime, &doc)?;
    p.runtime.damage.clock = || 0;
    let use_skill = SkillUseNotification {
        skill: 12,
        level: 1,
        remaining_mp: 0,
        run_skill_hooks: false,
    };
    for (column, sealed, control, draw, wear) in [
        (200, false, true, 23, true),
        (200, false, true, 24, false),
        (200, true, true, 12, false),
        (300, false, true, 24, true),
        (300, false, false, 0, false),
    ] {
        p.runtime.controlling = control;
        let passive = p.runtime.skills.skills.get_mut(&93).unwrap();
        passive.sealed = sealed;
        passive.data.level_info[0][0] = column;
        p.apply_local_notifications()?;
        let seed = (0..)
            .find(|&seed| SeededRandom { seed }.next_value() % 1000 == draw)
            .unwrap();
        p.runtime.damage.random.borrow_mut().seed = seed;
        p.receive_skill_use(&use_skill)?;
        let mut expected = SeededRandom { seed };
        if control {
            expected.next_value();
        }
        assert_eq!(p.runtime.damage.random.borrow().seed, expected.seed);
        assert_eq!(
            std::mem::take(&mut p.runtime.resources.statuses.durability_requests),
            vec![9; usize::from(wear)],
            "draw={draw} column={column}"
        );
    }
    Ok(())
}

/// 男、女各自使用自己的 EQU。只有成功完成施法才将原始 2800 层挂接到穿戴表，过期时两席同步删除。
#[test]
fn at_launcher_overheat_buff_and_layer() -> Result<()> {
    let a = archive()?;
    for job in [5, 2] {
        let mut local = actor(&a, job, 1, false)?;
        let mut peer = actor(&a, job, 1, true)?;
        for p in [&mut local, &mut peer] {
            let s = p.runtime.skills.skills.get_mut(&62).unwrap();
            for (i, v) in [400, 47, 19].into_iter().enumerate() {
                s.data.level_info[i][0] = v;
            }
        }
        let t = start_buff(&mut local, Some(&mut peer))?;
        for p in [&mut local, &mut peer] {
            let r = &mut p.runtime;
            assert_eq!(r.common_skills.parameters(62), Some([47, 19]));
            let path = r.skill_effects.launcher_equipment.unwrap();
            assert_eq!(path.contains("/at_custom/"), job == 5);
            assert!(
                r.resources
                    .motions
                    .temporary_equipment
                    .layers_at("[waiting motion]", 0)
                    .any(|v| v.0 == 2800)
            );
            r.skills.skills.get_mut(&62).unwrap().data.level_info[2][0] = 73;
            assert_eq!(launcher::power_rate(r), 1. + 19. * 0.01);
            assert_eq!(launcher::accuracy(r), 47. * 0.1);
            p.leave_room_objects(t + 30)?;
            assert!(p.runtime.common_skills.active(62));
            assert!(p.runtime.skill_effects.launcher_equipment.is_some());
            p.update(t + 410, &Default::default(), None)?;
            assert_eq!(launcher::power_rate(&p.runtime), 1.);
            assert!(p.runtime.skill_effects.launcher_equipment.is_none());
            assert_eq!(
                p.runtime
                    .resources
                    .motions
                    .temporary_equipment
                    .layers_at("[waiting motion]", 0)
                    .count(),
                0
            );
        }
    }
    let mut interrupted = actor(&a, 5, 1, false)?;
    let mut input = BindingInputContext::default();
    input
        .primary
        .set_key(interrupted.skill_environment.bindings.shortcuts[1], true);
    advance(&mut interrupted, 10, &mut input)?;
    interrupted.apply_local_notifications()?;
    assert_eq!(interrupted.runtime.action.state, CharacterState::Buff);
    interrupted.receive_state(&StateRequest {
        state: CharacterState::Damage,
        arguments: vec![4, 2, 0, 0, 0],
        priority: 1,
        sent: true,
    })?;
    interrupted.update(1200, &Default::default(), None)?;
    assert!(
        interrupted
            .runtime
            .skill_effects
            .launcher_equipment
            .is_none()
    );
    Ok(())
}

/// 只看已挂到角色的层，确认男女两套目录不会通过预加载的空槽混用。
fn attached<'a>(
    p: &'a PlayerCharacter,
    suffix: &str,
) -> Option<&'a crate::jobs::player::EffectAnimation> {
    p.effects
        .animations
        .iter()
        .find(|v| v.attached && v.path.ends_with(suffix))
}

/// 17 与 15 保留同一身份；远端不自行销毁控制端创建的攻击物。
fn retire(local: &mut PlayerCharacter, peer: &mut PlayerCharacter) -> Result<usize> {
    let mut out = vec![];
    local.objects.publish_removals(&mut out)?;
    let mut removed = 0;
    for msg in out {
        if let Some(ObjectMessage::Destroy(id)) =
            ObjectMessage::decode(&msg, [0; 2], OWNER, |_| None)?
        {
            peer.objects.receive_destroy(id)?;
            removed += 1;
        }
    }
    Ok(removed)
}

/// 左向快捷键和右向原指令分别走提前松开与满蓄，并用改变的 39、41、93 读取结果核对物件攻击和框。
#[test]
fn at_launcher_laser_command_and_peer() -> Result<()> {
    let a = archive()?;
    let cannon = cannon(&a, 32239)?;
    let path = "map/lorien/s2.map";
    let map = crate::world::CNRDMap::load(&a, path, &dnf_pvf::town::Map::parse(&a.read(path)?)?)?;
    for (command, full, equip) in [
        (false, false, true),
        (true, true, false),
        (false, true, true),
    ] {
        let mut local = actor(&a, 5, 1, false)?;
        let mut peer = actor(&a, 5, 1, true)?;
        for p in [&mut local, &mut peer] {
            if equip {
                cannon.install_attacks(&mut p.runtime.resources);
                assert!(p.runtime.has_weapon_effect(32239));
            }
            p.runtime.resources.facing = if command {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            let skills = &mut p.runtime.skills.skills;
            let s = skills.get_mut(&39).unwrap();
            s.data.static_data[1] = 773;
            s.data.level_info[0][0] = 1441;
            s.data.level_info[1][0] = 131;
            let c = skills.get_mut(&41).unwrap();
            c.data.static_data[0] = 241;
            c.data.level_info[0][0] = 670;
            c.data.level_info[1][0] = 53;
            skills.get_mut(&93).unwrap().data.level_info[1][0] = 19;
        }
        let b = &local.skill_environment.bindings;
        let right = b.keys[&(LogicalKey::Right as i32)].key;
        let key = if command {
            b.keys[&(LogicalKey::Skill as i32)].key
        } else {
            b.shortcuts[0]
        };
        let mut input = BindingInputContext::default();
        let mut release = None;
        let mut progress = 0.;
        let mut flash = false;
        let mut draw = false;
        let mut glow = false;
        let mut recoil = false;
        let mut recoil_at = None;
        let mut stopped_at = None;
        let mut motion = None;
        peer.runtime.physics.locally_controlled = false;
        let mut retired = 0;
        for now in (10..=3200).step_by(10) {
            input
                .primary
                .set_key(right, command && matches!(now, 10 | 30));
            let end = if full { 1490 } else { 700 };
            input.primary.set_key(key, (50..end).contains(&now));
            peer.update(now, &Default::default(), None)?;
            advance(&mut local, now, &mut input)?;
            if local.runtime.action.state.job::<GunnerState>() == Some(GunnerState::SubWeaponRecoil) {
                let horizontal = local.runtime.physics.axes[0].velocity;
                let leaving = local.runtime.pending_request().is_some_and(|v| v.state == CharacterState::Standing);
                assert_eq!(leaving, horizontal.abs() <= 5., "t={now} vx={horizontal}");
                if leaving {
                    assert!(stopped_at.replace(now).is_none());
                }
            }
            relay(&mut local, &mut peer)?;
            let just_kicked = local.runtime.action.state.job::<GunnerState>() == Some(GunnerState::SubWeaponRecoil)
                && recoil_at.is_none();
            if just_kicked {
                let axis = &local.runtime.physics.axes[0];
                assert_eq!(axis.acceleration, if command { 500 } else { -500 });
                assert_eq!(local.runtime.movement.axes[0].parameters.diagonal_speed, 0);
                if full {
                    assert_eq!(axis.velocity.abs(), 400.);
                }
                recoil_at = Some((now, axis.acceleration_remaining_ms));
            }
            if just_kicked || command && now <= 50 || stopped_at == Some(now) {
                // 指令造成的走位与 30 的减速分别通过 04 送达，接收席不根据自身输入预测后坐。
                use dnf_protocol::peer::MotionPacket;
                let axes = local.runtime.physics.axes;
                let packet = MotionPacket {
                    owner: OWNER,
                    object: OWNER,
                    room: [0; 2],
                    position: axes.map(|v| v.position),
                    velocity: axes.map(|v| v.velocity),
                    acceleration: axes.map(|v| v.acceleration),
                    remaining: axes.map(|v| v.acceleration_remaining_ms),
                    direction: local.runtime.resources.facing as u8,
                };
                let received = MotionPacket::decode_body(&packet.encode_body())?;
                assert!(peer.receive_object(ObjectMessage::Motion(received), 1, &map, &mut motion)?);
                assert_eq!(local.runtime.position(), peer.runtime.position());
            }
            if let Some(layer) = attached(&local, "/laserrifleeffect/atfrontrapid1a.ani") {
                assert_eq!(layer.layer, 3000);
                assert_eq!(
                    attached(&peer, "/laserrifleeffect/atfrontrapid1b.ani")
                        .unwrap()
                        .layer,
                    -1
                );
                draw = true;
            }
            if let Some(layer) = attached(&local, "/atchargingeffect.ani") {
                assert_eq!(layer.layer, 3000);
                glow = true;
            }
            if let Some(layer) = attached(&local, "/laserriflefullcharge2.ani") {
                assert!(attached(&local, "/laserrifleeffect/atfrontrapid1a.ani").is_some());
                assert!(attached(&local, "/laserrifleeffect/atfrontrapid1b.ani").is_some());
                assert_eq!(layer.offset, [-25, 13]);
                assert_eq!(layer.animation.speed_percent, local.runtime.resources.animation_percent);
                assert!(!layer.animation.detach_on_finish);
                assert_eq!(
                    attached(&local, "/laserriflefullcharge1.ani")
                        .unwrap()
                        .offset,
                    [-25, 13]
                );
                flash = true;
            }
            if let Some(layer) = attached(&local, "/atfirechargeeffect.ani") {
                assert_eq!(layer.layer, 1);
                assert!(!layer.animation.detach_on_finish);
                recoil = true;
            }
            if now == 480 {
                progress = local.skill_hold(39).unwrap().progress;
                assert!(progress > 0. && progress < 1.);
                local.runtime.pause_for_hit(100)?;
                peer.runtime.pause_for_hit(100)?;
            } else if now == 580 {
                assert_eq!(local.skill_hold(39).unwrap().progress, progress);
            }
            let mut out = vec![];
            local.objects.publish_creations(1, &mut out)?;
            for msg in out {
                let packet = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                assert_eq!(packet.index, 22017);
                assert_eq!(attached(&local, "/atchargefulleffect.ani").is_some(), full);
                assert!(release.replace(now).is_none());
                assert_eq!(now, end);
                let [x, y, z] = local.runtime.position();
                let dx = if command { 270 } else { -270 };
                assert_eq!(packet.position.map(i32::from), [x + dx, y, z + 72]);
                assert_eq!(packet.parameter == 670, full);
                assert!(packet.parameter > 0);
                assert!(peer.objects.instances.is_empty());
                assert!(!peer.receive_gunner_stationary(packet.clone(), 2)?);
                assert!(peer.receive_gunner_stationary(packet.clone(), 1)?);
                assert!(!peer.receive_gunner_stationary(packet.clone(), 1)?);
                for p in [&local, &peer] {
                    let o = &p.objects.instances[0];
                    assert_eq!(o.network_identity(), Some(packet.identity));
                    let atk = o.attack.as_ref().unwrap();
                    let rate = 1. + 19. * f64::from(0.01_f32);
                    let fixed = (1100. * rate) as f32;
                    assert_eq!(atk.damage, if equip && full { fixed * 1.2 } else { fixed });
                    let bonus =
                        (53. * f64::from(0.01_f32) * f64::from(packet.parameter) / 670.) as f32;
                    assert_eq!(
                        atk.damage_bonus,
                        ((1. + f64::from(bonus)) * 155. - 100.) as i32
                    );
                    let bounds = &o.animation.as_ref().unwrap().clip.frames
                        [if full { 0 } else { 3 }]
                    .attack_boxes[0];
                    assert_eq!(bounds[0] + bounds[3], if full { 1014 } else { 773 });
                }
            }
            retired += retire(&mut local, &mut peer)?;
        }
        assert!(draw && glow && recoil);
        let (start, time) = recoil_at.unwrap();
        let elapsed = stopped_at.unwrap() - start;
        assert_eq!(elapsed, (time - 10 + 9) / 10 * 10);
        if full {
            assert_eq!(elapsed, 790);
        }
        assert_eq!(flash, full);
        assert!(release.is_some());
        assert_eq!(retired, 1);
        for p in [&local, &peer] {
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            assert!(p.objects.instances.is_empty());
            assert!(
                !p.effects
                    .animations
                    .iter()
                    .any(|v| v.attached && v.path.contains("/laserrifleeffect/"))
            );
        }
    }
    Ok(())
}

/// 未学蓄电自动出手，拔枪过程中被状态切换打断不允许再发 15。
#[test]
fn at_launcher_laser_interrupt() -> Result<()> {
    let a = archive()?;
    for learned in [true, false] {
        let mut p = actor(&a, 5, 1, false)?;
        if !learned {
            p.runtime.skills.skills.get_mut(&41).unwrap().level = 0;
        }
        let mut input = BindingInputContext::default();
        let mut args = None;
        for now in (10..=1000).step_by(10) {
            input
                .primary
                .set_key(p.skill_environment.bindings.shortcuts[0], now < 650);
            advance(&mut p, now, &mut input)?;
            if let Some(req) = p.runtime.pending_request()
                && req.state == CharacterState::for_job(GunnerState::SubWeapon)
                && req.arguments.starts_with(&[39, 1])
            {
                args = Some(req.arguments.clone());
            }
            p.apply_local_notifications()?;
            if now == 440 && learned {
                assert!(p.skill_hold(39).unwrap().active);
                p.receive_state(&StateRequest {
                    state: CharacterState::Standing,
                    arguments: vec![],
                    priority: 1,
                    sent: true,
                })?;
            }
        }
        assert_eq!(args, (!learned).then(|| vec![39, 1]));
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}

/// X-1 用控制端 15 创建原球，物件自身的 05 发射和停止，远端不接受同一波的第二次创建。
#[test]
fn at_launcher_extruder_charge_and_peer() -> Result<()> {
    let a = archive()?;
    let path = "map/lorien/s2.map";
    let map = crate::world::CNRDMap::load(&a, path, &dnf_pvf::town::Map::parse(&a.read(path)?)?)?;
    for full in [false, true] {
        let mut local = actor(&a, 5, 1, false)?;
        let mut peer = actor(&a, 5, 1, true)?;
        for p in [&mut local, &mut peer] {
            p.install_skills(&a, &[[4, 1], [71, 1], [93, 1]])?;
            p.runtime.skill_input.entries[0] = Some(71);
            p.particles.quality = 2;
            p.runtime.resources.facing = if full {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            let s = p.runtime.skills.skills.get_mut(&71).unwrap();
            for (i, v) in [
                (0, 460),
                (1, 320),
                (2, 410),
                (5, 27),
                (6, 71),
                (7, 113),
                (8, 104),
                (9, 151),
                (10, 444),
                (11, 311),
                (12, 188),
                (13, 91),
            ] {
                s.data.static_data[i] = v;
            }
            s.data.level_info[0][0] = 6111;
            s.data.level_info[1][0] = 9887;
        }
        local
            .skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 10,
                ..Default::default()
            });
        let mut input = BindingInputContext::default();
        let mut states = vec![];
        let mut created = false;
        let mut retired = 0;
        let mut ready = false;
        let mut charge = false;
        let mut shot = false;
        let up = local.skill_environment.bindings.keys[&(LogicalKey::Up as i32)].key;
        for now in (10..=4800).step_by(10) {
            input.primary.set_key(
                local.skill_environment.bindings.shortcuts[0],
                now < if full { 2500 } else { 80 },
            );
            input.primary.set_key(up, full && created);
            peer.update(now, &Default::default(), None)?;
            advance(&mut local, now, &mut input)?;
            let mut out = vec![];
            local.apply_notifications(Some(&mut out))?;
            for (name, seen) in [
                ("/bodyready1.ani", &mut ready),
                ("/bodyfullcharge.ani", &mut charge),
                ("/bodyshoot1.ani", &mut shot),
            ] {
                if let Some(layer) = attached(&local, name) {
                    assert_eq!(layer.layer, 1);
                    *seen = true;
                }
            }
            local.objects.publish_creations(1, &mut out)?;
            out.extend(local.objects.take_messages());
            for msg in out {
                if msg.opcode == SET_STATE {
                    let p = SetStatePacket::decode_body(&msg.body)?;
                    if [p.network_id, p.object_id] == OWNER {
                        peer.receive_state(&StateRequest {
                            state: CharacterState::from_native(p.state.into()),
                            arguments: p.arguments,
                            priority: 0,
                            sent: true,
                        })?;
                    } else {
                        states.push(p.state);
                        if p.state == 3 {
                            let expected = if full {
                                [113, 151, 410, 9887, 600, -27, 1]
                            } else {
                                [71, 104, 410, 6111, 400, 0, 0]
                            };
                            assert_eq!(p.arguments, expected);
                        }
                        // 先试错误席位与参数宽度，再核对同一 05 只能改变一次物件阶段。
                        let mut invalid = p.clone();
                        if p.state == 3 {
                            invalid.arguments.pop();
                        } else {
                            invalid.arguments.push(0);
                        }
                        let mut deliver = |packet, seat| {
                            peer.receive_object(ObjectMessage::State(packet), seat, &map, &mut None)
                        };
                        assert!(!deliver(p.clone(), 2)?);
                        assert!(!deliver(invalid, 1)?);
                        assert!(deliver(p.clone(), 1)?);
                        assert!(!deliver(p, 1)?);
                    }
                    continue;
                }
                if msg.opcode != dnf_protocol::peer::CREATE_PASSIVE_OBJECT {
                    continue;
                }
                let p = StationaryObjectPacket::<12>::decode_body(&msg.body)?;
                assert!(!created);
                created = true;
                assert_eq!(p.index, 22237);
                assert_eq!(p.parameter, 460);
                let [x, y, z] = local.runtime.position();
                assert_eq!(
                    p.position.map(i32::from),
                    [x + if full { 188 } else { -188 }, y, z + 71]
                );
                assert_eq!(
                    p.data,
                    [71u16, 113, 222, 311, 188, 91]
                        .map(u16::to_le_bytes)
                        .concat()
                        .as_slice()
                );
                assert!(!peer.receive_extruder(p.clone(), 2)?);
                assert!(peer.receive_extruder(p.clone(), 1)?);
                assert!(!peer.receive_extruder(p, 1)?);
                assert!(!peer.objects.instances[0].attack_enabled);
            }
            retired += retire(&mut local, &mut peer)?;
            assert!(peer.objects.take_messages().is_empty());
        }
        assert!(ready && shot && created);
        assert_eq!(charge, full);
        assert_eq!(states, [3, 4]);
        assert_eq!(retired, 1);
        assert!(local.objects.instances.is_empty() && peer.objects.instances.is_empty());
    }
    Ok(())
}

/// 核对 67B55F 的五种直击、67B020 重取的爆炸伤害，以及 70FAC8 先写母弹再传给子弹的百分比。
#[test]
fn at_launcher_overheat_projectiles() -> Result<()> {
    let a = archive()?;
    for (id, object) in [
        (12, 22200),
        (13, 22201),
        (14, 22217),
        (36, 22204),
        (40, 22203),
        (75, 22261),
    ] {
        let mut p = actor(&a, 5, 1, false)?;
        p.install_skills(&a, &[[4, 5], [id, 5], [93, 1]])?;
        let slot = p
            .runtime
            .skill_input
            .entries
            .iter()
            .position(|s| *s == Some(i32::from(id)))
            .unwrap();
        p.runtime.skill_input.entries.swap(0, slot);
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 10,
                ..Default::default()
            });
        p.runtime
            .skills
            .skills
            .get_mut(&93)
            .unwrap()
            .data
            .level_info[1][0] = 33;
        let mut input = BindingInputContext::default();
        let mut fired = false;
        let mut child = false;
        let mut parent = false;
        for now in (10..=3000).step_by(10) {
            input.primary.set_key(
                p.skill_environment.bindings.shortcuts[0],
                now == 10 || matches!(id, 13 | 36 | 75),
            );
            advance(&mut p, now, &mut input)?;
            p.apply_local_notifications()?;
            if id == 14 && now == 10 {
                p.grab_contact(
                    [0x211, 7],
                    crate::collision::CollisionBox {
                        origin: [0.; 3],
                        size: [0.; 3],
                    },
                );
                p.apply_local_notifications()?;
            }
            if id == 75
                && !parent
                && p.objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 22260)
            {
                parent = true;
                p.runtime
                    .skills
                    .skills
                    .get_mut(&93)
                    .unwrap()
                    .data
                    .level_info[1][0] = 48;
            }
            if !fired
                && let Some(o) = p
                    .objects
                    .instances
                    .iter_mut()
                    .find(|o| o.definition.index == object)
            {
                let s = &p.runtime.skills.skills[&i32::from(id)];
                let percent =
                    s.attack_percent(if id == 75 { 0 } else { s.static_data(2, None) }, None);
                let base = (s.fixed_damage(i32::from(id == 75), None) * 100 / percent) as f32;
                let rate = 1. + 33. * f64::from(0.01_f32);
                let attack = o.attack.as_ref().unwrap();
                assert_eq!(
                    attack.damage_bonus,
                    (f64::from(percent) * rate - 100.) as i32,
                    "skill={id}"
                );
                assert_eq!(
                    attack.damage,
                    if id == 75 { base } else { base * rate as f32 },
                    "skill={id}"
                );
                fired = true;
                if id != 40 {
                    break;
                }
                o.launcher_contact(
                    [0x111, 2000],
                    [460, 300, 0],
                    100,
                    crate::collision::CollisionBox {
                        origin: [460., 300., 38.],
                        size: [20., 10., 20.],
                    },
                    now,
                )?;
                p.runtime
                    .skills
                    .skills
                    .get_mut(&93)
                    .unwrap()
                    .data
                    .level_info[1][0] = 48;
            }
            if id == 40
                && let Some(o) = p
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 22262)
            {
                let s = &p.runtime.skills.skills[&40];
                let rate = 1. + 48. * f64::from(0.01_f32);
                let percent = s.attack_percent(4, None);
                assert_eq!(
                    o.level,
                    (f64::from(s.fixed_damage(1, None) * 100 / percent) * rate) as i32
                );
                assert_eq!(
                    o.attack.as_ref().unwrap().damage_bonus,
                    (f64::from(percent) * rate - 100.) as i32
                );
                child = true;
                break;
            }
        }
        assert!(fired, "missing skill {id} object {object}");
        assert_eq!(child, id == 40);
        assert_eq!(parent, id == 75);
    }
    Ok(())
}

/// 原版右、右、增益指令经过状态 14，确认 9A00B0 的死亡保留、公共驱散和新副本清场。
#[test]
fn at_launcher_overheat_buff_command() -> Result<()> {
    let a = archive()?;
    for clear in [false, true] {
        let mut p = actor(&a, 5, 1, false)?;
        let b = &p.skill_environment.bindings;
        let [right, buff] =
            [LogicalKey::Right, LogicalKey::Buff].map(|key| b.keys[&(key as i32)].key);
        let mut input = BindingInputContext::default();
        let mut casting = false;
        let mut attached = false;
        for now in (10..=2400).step_by(10) {
            input.primary.set_key(right, matches!(now, 10 | 30));
            input.primary.set_key(buff, now == 50);
            advance(&mut p, now, &mut input)?;
            p.apply_local_notifications()?;
            casting |= p.runtime.action.state == CharacterState::Buff;
            if !p.runtime.common_skills.active(62) {
                continue;
            }
            let s = &p.runtime.skills.skills[&62];
            let params =
                [1, 2].map(|i| s.level_data(i, s.level, Some(&mut p.skill_environment.modifier)));
            assert_eq!(p.runtime.common_skills.parameters(62), Some(params));
            let equipped = |r: &CharacterRuntime| {
                r.resources
                    .motions
                    .temporary_equipment
                    .layers_at("[waiting motion]", 0)
                    .any(|v| v.0 == 2800 && v.3.contains("/at_custom/skill_subweaponstuckdown/"))
            };
            assert!(equipped(&p.runtime));
            if clear {
                p.runtime.clear_object_effects()?;
            } else {
                p.runtime.hp.dead = true;
                p.runtime.hp.value = 0;
                p.receive_state(&StateRequest {
                    state: CharacterState::Dead,
                    arguments: vec![0],
                    priority: 3,
                    sent: false,
                })?;
                p.update(now + 10, &Default::default(), None)?;
                assert_eq!(p.runtime.common_skills.parameters(62), Some(params));
                assert!(equipped(&p.runtime));
                p.runtime.common_skills.disenchant();
                p.update(now + 20, &Default::default(), None)?;
            }
            assert!(!p.runtime.common_skills.active(62));
            assert!(p.runtime.skill_effects.launcher_equipment.is_none());
            assert!(!equipped(&p.runtime));
            attached = true;
            break;
        }
        assert!(casting && attached);
    }
    Ok(())
}
