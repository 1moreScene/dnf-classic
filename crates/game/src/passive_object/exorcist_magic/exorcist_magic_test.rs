//! 使用同版 PVF 和正式动作分派，分别建立控制者与观察者。
use super::*;
use crate::{
    character::{StateRequest, casting::Casting, state::CharacterState},
    jobs::{player::PlayerCharacter, priest::PriestState},
};
use dnf_protocol::peer::{
    CHANGE_SKILL_EFFECT, CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket,
};
const OWNER: Identity = [0x111, 10000];

/// 原技能 CHR、SKL、OBJ、ANI 和 PTL 保持同一资源版本。
fn archive() -> Result<Archive> {
    crate::test_archive()
}

/// 角色归属、网络标识和控制权独立设置，观察者不使用本地的输入。
fn player(a: &Archive, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 4, [700., 250., 0.], 0, 0, 60, 3)?;
    let owner = Candidate {
        key: Key::Character(OWNER),
        network: Some(OWNER),
        kind: Kind::Character(4),
        team: Some(0),
        position: p.runtime.position(),
        right: true,
        level: 60,
        hp: Some(500),
        max: Some(500),
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    };
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 73,
            id: 3037,
            additional: 99,
            ..Default::default()
        });
    p.runtime.resources.facing = MovementDirection::Right;
    p.objects.install_scene(OWNER, remote, [owner].into());
    p.install_skills(a, &[[38, 1], [47, 1], [48, 1], [93, 1], [100, 1], [101, 1]])?;
    Ok(p)
}

/// 组队和单机状态共用的职业动作入口。
fn enter(p: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 0,
        sent: false,
    })
}

/// 取当前技能的参数投影，绕过角色动画的测试只用于检查物件输入、命中与收包。
fn cast(p: &mut PlayerCharacter, id: i32, hot: Option<bool>) -> Result<()> {
    let m = &mut p.priest_actions.exorcist.as_mut().unwrap().magic.objects;
    m.expect(&p.runtime, &mut p.skill_environment, id, hot)?;
    m.cast(
        &p.runtime,
        &mut p.skill_environment,
        &mut p.objects,
        id,
        hot,
    )
}

/// 15 宽度、座位、所有者、重复投递、左右方向和变更阶段时使用真实编解码器。
#[test]
fn exorcist_magic_stationary_roundtrip() -> Result<()> {
    let a = archive()?;
    for (skill, index, width, hot) in [
        (38, NIRVANA, 19, None),
        (93, DRAGON, 7, Some(false)),
        (93, DRAGON, 7, Some(true)),
        (100, DARKNESS, 0, None),
        (101, SHIKIGAMI, 14, None),
    ] {
        let mut src = player(&a, false)?;
        let mut dst = player(&a, true)?;
        for p in [&mut src, &mut dst] {
            p.runtime.resources.facing = MovementDirection::Left;
            cast(p, skill, hot)?;
        }
        assert!(dst.objects.instances.is_empty());
        let mut messages = vec![];
        src.objects.publish_creations(0, &mut messages)?;
        let body = &messages
            .iter()
            .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            .context("missing creation")?
            .body;
        let (packet, data) = StationaryObjectPacket::<0>::decode_stationary_data(body)?;
        assert_eq!(
            (packet.index, packet.owner, data.len()),
            (index, Some(OWNER), width)
        );
        assert!(!dst.receive_exorcist_magic(body, 1, 0)?);
        assert!(!dst.receive_exorcist_magic(&body[..body.len() - 1], 0, 0)?);
        assert!(dst.receive_exorcist_magic(body, 0, 0)?);
        assert!(!dst.receive_exorcist_magic(body, 0, 0)?);
        let l = &src.objects.instances[0];
        let r = &dst.objects.instances[0];
        assert_eq!(
            (l.position(), l.peer_id, l.received_state),
            (r.position(), r.peer_id, Some(2))
        );
        assert_eq!(l.attached.len(), r.attached.len());
        assert!(!l.remote && r.remote && !r.motion.right);
        assert!(dst.objects.take_messages().is_empty());
        if let Some(physical) = hot {
            assert_eq!(l.attack.as_ref().unwrap().attack_type, i32::from(!physical));
        }
    }
    Ok(())
}

/// 774B51 的近身斩击先确定，767A9A 在后续帧创建物件时再取 L2。两端均在这两次读取之间换装。
#[test]
fn exorcist_magic_creation_level() -> Result<()> {
    let a = archive()?;
    let mut src = player(&a, false)?;
    let mut dst = player(&a, true)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&a, 4)?;
    let state = CharacterState::for_job(PriestState::CuttingDarkness);
    let s = &src.runtime.skills.skills[&100];
    let limit = s.static_data(0, None);
    let original = s.attack_percent(1, None) - 100;
    let wave = s.attack_percent(2, None) - 100;
    for p in [&mut src, &mut dst] {
        enter(p, state, &[0])?;
        enter(p, state, &[1, limit])?;
        assert_eq!(p.runtime.resources.motions.attack.damage_bonus, original);
        p.change_weapon(&a, &doc, 3)?;
        p.equipment_skill_level("priest", 100, 1);
    }
    cast(&mut src, 100, None)?;
    let mut packets = vec![];
    src.objects.publish_creations(0, &mut packets)?;
    let body = &packets[0].body;
    let (mut packet, _) = StationaryObjectPacket::<0>::decode_stationary_data(body)?;
    assert_ne!(packet.parameter, wave);
    let power = packet.parameter;
    packet.parameter = wave;
    assert!(!dst.receive_exorcist_magic(&packet.message().body, 0, 10)?);
    assert!(dst.receive_exorcist_magic(body, 0, 10)?);
    for player in [&mut src, &mut dst] {
        player.equipment_skill_level("priest", 100, -1);
        let atk = player.objects.instances[0].attack.as_ref().unwrap();
        assert_eq!(atk.damage_bonus, power);
    }
    Ok(())
}

/// 状态 14 实际退到站立才授予属性。脉轮不叠加，元素附加不多占一次驱散。
#[test]
fn exorcist_magic_chakra_and_weapon_switch() -> Result<()> {
    let a = archive()?;
    let mut p = player(&a, false)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&a, 4)?;
    enter(&mut p, CharacterState::Buff, &[47])?;
    enter(&mut p, CharacterState::Damage, &[4, 0, 0, 0, 0])?;
    assert!(!p.runtime.common_skills.active(47));
    enter(&mut p, CharacterState::Standing, &[])?;
    for (id, element, other) in [(47, 0, 48), (48, 1, 47)] {
        enter(&mut p, CharacterState::Buff, &[id])?;
        enter(&mut p, CharacterState::Standing, &[])?;
        assert!(p.runtime.common_skills.active(id) && !p.runtime.common_skills.active(other));
        assert_eq!(
            p.runtime
                .common_skills
                .dispellable_count(&p.runtime.resources.enchantments),
            1
        );
        let duration =
            p.runtime.skills.skills[&id].level_data(0, p.runtime.skills.skills[&id].level, None);
        let mut base = AttackInfo::default();
        base.hit_scale = 1.;
        let boost = if id == 47 {
            p.runtime.skills.skills[&id].level_data(3, p.runtime.skills.skills[&id].level, None)
                as f32
                * 0.01
        } else {
            0.
        };
        for weapon in [0, 1, 2, 3, 4, 0] {
            p.change_weapon(&a, &doc, weapon)?;
            for away in [false, true] {
                p.runtime.resources.motions.setCarryWeapon(!away);
                p.runtime.resources.install_attack(Some(&base));
                assert_eq!(
                    p.runtime.resources.motions.attack.hit_scale,
                    base.hit_scale + boost
                );
                let mut atk = AttackInfo::default();
                atk.weapon_damage_apply = true;
                for enchant in &p.runtime.resources.enchantments {
                    enchant.install(&mut atk, duration - 1);
                }
                assert_eq!(
                    atk.elemental_properties.into_iter().collect::<Vec<_>>(),
                    [element]
                );
            }
        }
        p.runtime.resources.motions.setCarryWeapon(true);
    }
    p.leave_room_objects(1)?;
    assert!(p.runtime.common_skills.active(48));
    assert!(
        p.runtime
            .common_skills
            .remove_one_dispellable(&mut p.runtime.resources.enchantments)
    );
    assert!(!p.runtime.common_skills.active(48));
    Ok(())
}

/// 774B51 插值上限取 SKL。末帧触发的满蓄剑气有自己的一份真实性判定框。
#[test]
fn exorcist_magic_charge_and_dragon() -> Result<()> {
    let a = archive()?;
    let mut p = player(&a, false)?;
    let state = CharacterState::for_job(PriestState::CuttingDarkness);
    let s = &p.runtime.skills.skills[&100];
    let limit = s.static_data(0, None);
    let lo = s.attack_percent(0, None);
    let hi = s.attack_percent(1, None);
    for (elapsed, power) in [(0, lo), (limit, hi), (limit + 1, hi)] {
        enter(&mut p, state, &[0])?;
        enter(&mut p, state, &[1, elapsed])?;
        assert_eq!(p.runtime.resources.motions.attack.damage_bonus, power - 100);
        enter(&mut p, CharacterState::Standing, &[])?;
    }
    for branch in [0, 1] {
        let state = CharacterState::for_job(PriestState::BlueDragon);
        enter(&mut p, CharacterState::Buff, &[47 + branch])?;
        enter(&mut p, CharacterState::Standing, &[])?;
        enter(&mut p, state, &[0, branch])?;
        assert_eq!(p.runtime.resources.motions.attack.attack_type, branch);
        assert!(!p.runtime.hit_pause_enabled);
        enter(&mut p, state, &[1])?;
        assert!(p.runtime.hit_pause_enabled);
        assert_eq!(
            p.runtime.position()[2],
            p.runtime.skills.skills[&93].static_data(0, None)
        );
        enter(&mut p, state, &[2])?;
        enter(&mut p, CharacterState::Standing, &[])?;
    }
    Ok(())
}

/// 实际推进对象，命中必须来自脚本动作。观察者只应用来自控制者的切段及方向消息。
#[test]
fn exorcist_magic_object_timeline() -> Result<()> {
    let a = archive()?;
    for (skill, hot) in [(38, None), (93, Some(false)), (100, None), (101, None)] {
        let mut src = player(&a, false)?;
        let mut dst = player(&a, true)?;
        for p in [&mut src, &mut dst] {
            if skill == 101 {
                let delay =
                    p.runtime.skills.skills[&101].casting_time(&mut p.skill_environment.modifier);
                enter(
                    p,
                    CharacterState::Casting,
                    &Casting::arguments(101, delay, -1, 2),
                )?;
                enter(p, CharacterState::Casting, &[1])?;
            } else {
                cast(p, skill, hot)?;
            }
        }
        let mut wire = vec![];
        src.objects.publish_creations(0, &mut wire)?;
        assert!(dst.receive_exorcist_magic(&wire[0].body, 0, 0)?);
        let mut hits = vec![];
        let mut stages = vec![];
        let mut screens = vec![];
        let mut removed = 0;
        let mut max_particles = [0; 2];
        src.particles.set_effect_rate(2);
        dst.particles.set_effect_rate(2);
        let mut effects = vec![];
        for t in (10..12000).step_by(10) {
            src.priest_actions.exorcist.as_mut().unwrap().magic.objects.input(
                &mut src.objects,
                t < 100,
                100,
                MovementDirection::Up,
            );
            for (i, p) in [&mut src, &mut dst].into_iter().enumerate() {
                p.objects.advance(t, p.runtime.position(), true)?;
                p.runtime.resources.now_ms = t;
                p.advance_particles(&a)?;
                max_particles[i] = max_particles[i].max(p.particles.particles.len());
                p.priest_actions.exorcist.as_mut().unwrap().magic.objects.feedback(
                    &mut p.objects,
                    &mut p.effects,
                    t,
                );
                if let Some(flash) = p
                    .effects
                    .visible_flashes(|_| true)
                    .find(|f| f.sample(t).is_some())
                {
                    assert!(p.runtime.controlling);
                    let step = (flash.spans, flash.rgba);
                    if screens.last() != Some(&step) {
                        screens.push(step);
                    }
                }
            }
            let mut out = vec![];
            src.objects.publish_creations(0, &mut out)?;
            out.extend(src.objects.take_messages());
            src.objects.publish_removals(&mut out)?;
            for m in out {
                match m.opcode {
                    SET_STATE => {
                        let p = SetStatePacket::decode_body(&m.body)?;
                        assert_eq!(
                            dst.objects.instances[0].accepts_priest_magic_state(p.state, &[1]),
                            Some(false)
                        );
                        assert_eq!(
                            dst.objects.instances[0]
                                .accepts_priest_magic_state(p.state, &p.arguments),
                            Some(true)
                        );
                        dst.objects.receive_object_state(&p, t)?;
                        assert_eq!(
                            dst.objects.instances[0]
                                .accepts_priest_magic_state(p.state, &p.arguments),
                            Some(false)
                        );
                        stages.push(p.state);
                    }
                    DESTROY_OBJECT => {
                        let id = DestroyObjectPacket::decode_body(&m.body)?.0;
                        assert!(dst.objects.receive_registered_removal(id)?);
                        assert!(!dst.objects.receive_registered_removal(id)?);
                        removed += 1;
                    }
                    CHANGE_SKILL_EFFECT => {
                        let p = SkillEffectPacket::<1>::decode_body(&m.body)?;
                        assert!(
                            !dst.objects
                                .receive_shikigami(SkillEffectPacket { data: [255], ..p }, t)?
                        );
                        assert!(dst.objects.receive_shikigami(p, t)?);
                        effects.push((p.skill, p.data[0]));
                    }
                    _ => {}
                }
            }
            let Some(o) = src.objects.instances.first().filter(|o| !o.dead) else {
                break;
            };
            let remote = &dst.objects.instances[0];
            assert_eq!(
                (o.position(), o.received_state),
                (remote.position(), remote.received_state)
            );
            if skill == 101 {
                let expected = matches!(o.received_state, Some(3 | 4)).then_some((10000, None));
                assert_eq!(o.motion_sound_group, expected);
                assert_eq!(remote.motion_sound_group, expected);
            }
            if o.attack_enabled && !o.attack_box_slice().is_empty() {
                hits.push(o.received_state.unwrap());
                assert_eq!(o.attack_box_slice(), remote.attack_box_slice());
            }
        }
        if matches!(skill, 93 | 101) {
            assert!(
                max_particles.iter().all(|&n| n > 0),
                "PTL {skill}: {max_particles:?}"
            );
        }
        assert_eq!(removed, 1, "removal {skill}");
        assert!(dst.objects.instances.iter().all(|o| o.dead));
        assert!(
            !hits.is_empty(),
            "no attack boxes {skill}, stages {stages:?}"
        );
        if skill == 101 {
            assert_eq!(stages, [3, 4, 5]);
            assert_eq!(
                screens,
                [
                    ([160, 60000, 0], [0, 0, 0, 100]),
                    ([0, 10000, 0], [255, 255, 255, 200]),
                    ([0, 10000, 0], [0, 0, 0, 150]),
                    ([0, 0, 240], [255, 255, 255, 150])
                ]
            );
            assert!(effects.contains(&(0, 100)) && effects.contains(&(1, 2)));
            assert!(hits.contains(&3) && hits.contains(&5));
        } else if skill != 100 {
            assert_eq!(stages, [3]);
        }
        assert!(
            src.objects.instances.iter().all(|o| o.dead),
            "lingering {skill}"
        );
        assert!(dst.objects.take_messages().is_empty());
    }
    Ok(())
}

/// 命中种族只调整这一击，恢复使用当时的技能表且收包端不会再次扣加。
#[test]
fn exorcist_magic_nirvana_contact() -> Result<()> {
    let a = archive()?;
    let mut p = player(&a, false)?;
    cast(&mut p, 38, None)?;
    let obj = &p.objects.instances[0];
    let s = &p.runtime.skills.skills[&38];
    let base = obj.attack.as_ref().unwrap();
    let bonus = s.static_data(1, None) as f32 * 0.01;
    for (categories, scale) in [
        (&[0][..], 1.),
        (&[7], bonus),
        (&[8], bonus),
        (&[9], bonus),
        (&[7, 8, 9], bonus),
    ] {
        let mut attack = base.clone();
        obj.nirvana_category_attack(&mut attack, categories);
        assert_eq!(attack.damage_rate_percent, base.damage_rate_percent * scale);
    }
    let duration = s.static_data(2, None);
    let gain = [6, 7].map(|i| s.level_data(i, s.level, None));
    let receipt = p.nirvana_kill()?.unwrap();
    assert_eq!(p.effects.recovery.len(), 2);
    assert!(p.effects.recovery[0].effect.path.ends_with("/heal.ani"));
    assert!(p.effects.recovery[1].effect.path.ends_with("/mpup.ani"));
    p.leave_room_objects(1)?;
    p.place_in_scene(1, 2, [700, 250])?;
    assert_eq!(p.runtime.damage.delayed.len(), 2);
    assert_eq!((receipt.identity, receipt.skill), (OWNER, 38));
    for (n, effect) in p
        .runtime
        .damage
        .delayed
        .iter_mut()
        .rev()
        .take(2)
        .enumerate()
    {
        assert!(effect.attached);
        assert_eq!(effect.hp, n == 1);
        assert_eq!(effect.hit_change(duration, true), gain[1 - n]);
        assert!(!effect.active(duration));
        assert_eq!(effect.hit_change(duration + 10, true), 0);
    }
    p.runtime.clear_object_effects()?;
    assert!(p.runtime.damage.delayed.is_empty());
    Ok(())
}

/// 真实装备切换、插地标志、技能等级临时修正和决斗场重装均沿用同一张当前表。
#[test]
fn exorcist_magic_weapons_and_arena() -> Result<()> {
    use crate::character::equipment::EquipmentRules;
    use dnf_pvf::{character::Document, equipment::Catalog, parameter::EtcParameterDocument};
    let a = archive()?;
    let mut p = player(&a, false)?;
    let (_, doc) = Document::for_job(&a, 4)?;
    let empty = EquipmentRules::load(&a)?.collect(&a, &Catalog::load_runtime(&a)?, 4, &[])?;
    let table = Arc::new(
        EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?.pvp_equalization()?,
    );
    p.equipment_skill_level("priest", 100, 1);
    assert_eq!(p.runtime.skills.skills[&100].level, 2);
    for arena in [false, true] {
        if arena {
            p.install_pvp_skills(&a, &table, &[])?;
        }
        for kind in (0..5).chain([empty.weapon_index()?]) {
            p.change_weapon(&a, &doc, kind)?;
            for away in [false, true] {
                p.runtime.resources.motions.setCarryWeapon(!away);
                for id in [38, 93, 100, 101] {
                    let d = p.priest_actions.exorcist.as_ref().unwrap().magic.objects.delivery(
                        &p.runtime,
                        &mut p.skill_environment,
                        id,
                        Some(true),
                    )?;
                    let s = &p.runtime.skills.skills[&id];
                    let m = &mut p.skill_environment.modifier;
                    let damage = match id {
                        38 => s.attack_percent(0, Some(m)) - 100,
                        93 => s.fixed_damage(1, Some(m)),
                        100 => s.attack_percent(2, Some(m)) - 100,
                        101 => s.fixed_damage(0, Some(m)),
                        _ => unreachable!(),
                    };
                    assert_eq!(d.packet.parameter, damage);
                }
            }
        }
    }
    Ok(())
}

/// 触控和桌面映射至同一快捷格。经公共采样、技能消费和通知入口进入，而非直接构造动作。
fn tick(
    p: &mut PlayerCharacter,
    buttons: &mut crate::input::BindingInputContext,
    now: i32,
    slot: bool,
    attack: bool,
) -> Result<()> {
    let b = &mut p.skill_environment.bindings;
    buttons.primary.set_key(b.shortcuts[0], slot);
    buttons.primary.set_key(b.keys[&5].key, attack);
    let held = b.sample(buttons, &mut p.runtime, true);
    p.update(now, &held, None)?;
    p.apply_local_notifications()?;
    p.objects.advance(now, p.runtime.position(), true)
}

/// 脉轮检查先于觉醒消耗。实际保持快捷键到蓄力完成后再松开，对照提前松开的剑气。
#[test]
fn exorcist_magic_hotbar() -> Result<()> {
    let a = archive()?;
    for (id, full, with_chakra, expected) in [
        (47, false, false, None),
        (48, false, false, None),
        (93, false, false, None),
        (93, false, true, Some(DRAGON)),
        (100, false, false, None),
        (100, true, false, Some(DARKNESS)),
        (101, false, false, Some(SHIKIGAMI)),
    ] {
        let mut p = player(&a, false)?;
        p.runtime.skill_input.entries[0] = Some(id);
        let mut d = crate::input::BindingInputContext::default();
        tick(&mut p, &mut d, 0, false, false)?;
        if with_chakra {
            enter(&mut p, CharacterState::Buff, &[48])?;
            enter(&mut p, CharacterState::Standing, &[])?;
        }
        tick(&mut p, &mut d, 1, true, false)?;
        if id == 93 && !with_chakra {
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            continue;
        }
        assert_ne!(
            p.runtime.action.state,
            CharacterState::Standing,
            "not started {id}"
        );
        let mut seen = None;
        let mut gate = false;
        let mut head = false;
        let mut holding = full;
        for now in (11..=15001).step_by(10) {
            tick(&mut p, &mut d, now, holding, id == 101 && now % 150 == 11)?;
            if holding
                && p.priest_actions.exorcist
                    .as_ref()
                    .unwrap()
                    .magic
                    .hold(&p.runtime)
                    .is_some_and(|h| h.progress >= 1.)
            {
                holding = false;
            }
            for o in &p.objects.instances {
                seen = Some(o.definition.index as u16);
            }
            if id == 93 {
                gate |= p
                    .objects
                    .effects
                    .iter()
                    .any(|f| f.path.ends_with("/dragongate.ani"));
                head |= p
                    .objects
                    .effects
                    .iter()
                    .any(|f| f.path.contains("dragonhead"));
            }
            if p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        assert_eq!(seen, expected, "object {id},full={full}");
        if id == 93 {
            assert!(head && gate);
        }
        assert!(!holding);
        assert_eq!(
            p.runtime.action.state,
            CharacterState::Standing,
            "stuck {id}"
        );
        if matches!(id, 47 | 48) {
            assert!(p.runtime.common_skills.active(id));
        }
        let now = p.runtime.resources.now_ms;
        p.leave_room_objects(now)?;
        p.place_in_scene(1, now + 1, [700, 250])?;
        assert!(p.objects.instances.is_empty(), "stale {id}");
        if matches!(id, 47 | 48) {
            assert!(p.runtime.common_skills.active(id));
        }
    }
    Ok(())
}

/// 左、右、技能的每个逻辑键分别按下与抬起，最后保留技能键实际按住到满蓄。
#[test]
fn exorcist_magic_command_charge() -> Result<()> {
    use crate::character::input::LogicalKey::{Left, Right, Skill};
    let a = archive()?;
    let mut p = player(&a, false)?;
    let mut devices = crate::input::BindingInputContext::default();
    let mut now = 0;
    tick(&mut p, &mut devices, now, false, false)?;
    for (key, active) in [
        (Left, true),
        (Left, false),
        (Right, true),
        (Right, false),
        (Skill, true),
    ] {
        now += 20;
        let code = p.skill_environment.bindings.keys[&(key as i32)].key;
        devices.primary.set_key(code, active);
        tick(&mut p, &mut devices, now, false, false)?;
    }
    assert_eq!(
        p.runtime.action.state.job::<PriestState>(),
        Some(PriestState::CuttingDarkness)
    );
    for _ in 0..300 {
        now += 10;
        tick(&mut p, &mut devices, now, false, false)?;
        let h = p
            .priest_actions.exorcist
            .as_ref()
            .unwrap()
            .magic
            .hold(&p.runtime)
            .context("released too early")?;
        if h.progress == 1. {
            break;
        }
    }
    let key = p.skill_environment.bindings.keys[&(Skill as i32)].key;
    devices.primary.set_key(key, false);
    for _ in 0..300 {
        now += 10;
        tick(&mut p, &mut devices, now, false, false)?;
        if p.objects
            .instances
            .iter()
            .any(|o| o.definition.index == u32::from(DARKNESS))
        {
            return Ok(());
        }
    }
    anyhow::bail!("no charged object after command release")
}

/// 76AA36 两席朝向相反时，水平距离仍按各自正面与反面取列，纵向由摇杆独立决定。
#[test]
fn exorcist_magic_dragon_destination() -> Result<()> {
    use MovementDirection::{Down, Left, Right, Stopped, Up};
    let a = archive()?;
    let mut p = player(&a, false)?;
    for (face, sign) in [(Left, -1), (Right, 1)] {
        p.runtime.resources.facing = face;
        for (x, col) in [(face, 3), (face.opposite(), 2), (Stopped, 1)] {
            for (y, dy) in [(Up, -1), (Down, 1), (Stopped, 0)] {
                p.runtime.resources.input_directions = [x, y];
                let s = &p.runtime.skills.skills[&93];
                let [px, py, _] = p.runtime.position();
                let out = p.priest_actions.exorcist.as_ref().unwrap().magic.objects.delivery(
                    &p.runtime,
                    &mut p.skill_environment,
                    93,
                    Some(false),
                )?;
                let target = [
                    px + sign * s.static_data(col, None),
                    py + dy * s.static_data(4, None),
                    0,
                ];
                assert_eq!(out.packet.position, target.map(|n| n as i16));
            }
        }
    }
    Ok(())
}

/// 6AF510 的施法身份在准备和连击中途都可能消失。已进场的式神走收尾，换房不向新场景重播。
#[test]
fn exorcist_magic_interrupt() -> Result<()> {
    let a = archive()?;
    for (phase, die, leave) in [
        (2, false, false),
        (3, false, false),
        (3, true, false),
        (3, false, true),
    ] {
        let mut p = player(&a, false)?;
        let delay = p.runtime.skills.skills[&101].casting_time(&mut p.skill_environment.modifier);
        enter(
            &mut p,
            CharacterState::Casting,
            &Casting::arguments(101, delay, -1, 2),
        )?;
        enter(&mut p, CharacterState::Casting, &[1])?;
        let mut t = 0;
        while t < 5000 && p.objects.instances[0].received_state != Some(phase) {
            t += 10;
            p.objects.advance(t, p.runtime.position(), true)?;
        }
        assert_eq!(p.objects.instances[0].received_state, Some(phase));
        p.runtime.resources.now_ms = t;
        if leave {
            p.leave_room_objects(t)?;
            p.place_in_scene(7, t + 1, [200, 240])?;
            assert!(p.objects.instances.is_empty());
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            continue;
        }
        if die {
            enter(&mut p, CharacterState::Dead, &[0])?;
        } else {
            enter(&mut p, CharacterState::Damage, &[4, 0, 0, 0, 0])?;
        }
        let mut stages = std::collections::BTreeSet::new();
        for now in (t + 10..t + 8000).step_by(10) {
            p.objects.advance(now, p.runtime.position(), !die)?;
            let Some(o) = p.objects.instances.first().filter(|o| !o.dead) else {
                break;
            };
            stages.insert(o.received_state.unwrap());
        }
        if !die {
            assert!(!stages.contains(&3) && stages.contains(&4) && stages.contains(&5));
        }
        assert!(p.objects.instances.iter().all(|o| o.dead));
    }
    let mut p = player(&a, false)?;
    enter(
        &mut p,
        CharacterState::for_job(PriestState::CuttingDarkness),
        &[0],
    )?;
    assert!(
        p.priest_actions.exorcist
            .as_ref()
            .unwrap()
            .magic
            .hold(&p.runtime)
            .is_some()
    );
    enter(&mut p, CharacterState::Damage, &[4, 0, 0, 0, 0])?;
    assert!(
        p.priest_actions.exorcist
            .as_ref()
            .unwrap()
            .magic
            .hold(&p.runtime)
            .is_none()
    );
    assert!(p.objects.instances.is_empty());
    enter(&mut p, CharacterState::Standing, &[])?;
    enter(&mut p, CharacterState::Buff, &[47])?;
    enter(&mut p, CharacterState::Standing, &[])?;
    enter(
        &mut p,
        CharacterState::for_job(PriestState::BlueDragon),
        &[0, 0],
    )?;
    assert!(!p.runtime.hit_pause_enabled);
    enter(&mut p, CharacterState::Dead, &[0])?;
    assert!(p.runtime.hit_pause_enabled);
    assert!(p.objects.instances.is_empty());
    Ok(())
}
