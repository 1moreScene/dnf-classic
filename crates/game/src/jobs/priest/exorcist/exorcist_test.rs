//! 真实 CHR、SKL、OBJ、PTL 从技能栏到角色、命中和远端对象世界。
#[path = "tests/exchange_test.rs"]
mod exchange;
use super::*;
use crate::{character::StateRequest, input::BindingInputContext, jobs::player::PlayerCharacter};
use dnf_protocol::peer::SkillEffectPacket;
use dnf_pvf::character::Document;

const OWNER: [u16; 2] = [0x111, 10000];

/// 同一次测试只打开一次原包。
fn archive() -> Result<Archive> {
    crate::test_archive()
}
/// 从正式职业入口装入有效等级，给背包提供 SKL 所需的无色小晶块。
fn actor(a: &Archive, local: bool, levels: &[[u8; 2]]) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 4, [300., 300., 0.], 0, 0, 60, 3)?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = local;
    p.runtime.physics.locally_controlled = local;
    p.objects.install_scene(OWNER, !local, [].into());
    p.install_skills(a, levels)?;
    p.runtime.skill_input.entries[0] = Some(levels[0][0].into());
    p.runtime.resources.facing = MovementDirection::Right;
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 73,
            id: 3037,
            additional: 99,
            ..Default::default()
        });
    tick(&mut p, 0)?;
    Ok(p)
}
/// 按键与物件经过同一个角色时钟，接收者不自行发起状态。
fn tick(p: &mut PlayerCharacter, now: i32) -> Result<()> {
    p.update(now, &Default::default(), None)?;
    p.apply_local_notifications()?;
    p.objects.advance(now, p.runtime.position(), true)
}
/// 连按、松开与方向输入按当前角色键位处理。
fn press(
    p: &mut PlayerCharacter,
    d: &mut BindingInputContext,
    now: i32,
    slot: bool,
    attack: bool,
) -> Result<Vec<dnf_protocol::nudp::PeerMessage>> {
    let b = &mut p.skill_environment.bindings;
    d.primary.set_key(b.shortcuts[0], slot);
    d.primary.set_key(b.keys[&5].key, attack);
    let held = b.sample(d, &mut p.runtime, true);
    p.update(now, &held, None)?;
    let mut out = Vec::new();
    p.apply_notifications(Some(&mut out))?;
    p.objects.advance(now, p.runtime.position(), true)?;
    Ok(out)
}
/// 直接投递 05 走真实接收入口。
fn receive(p: &mut PlayerCharacter, action: CharacterState, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state: action,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}
/// 所有手持武器各做一轮动作切换。精通只在相应武器和接触条件生效，不替换技能自己的百分比。
#[test]
fn weapons_switch_attack_and_exit() -> Result<()> {
    let a = archive()?;
    let (_, chr) = Document::for_job(&a, 4)?;
    let mut p = actor(
        &a,
        false,
        &[[5, 3], [49, 4], [85, 2], [50, 3], [88, 3], [82, 1], [83, 1]],
    )?;
    for i in 0..5 {
        p.change_weapon(&a, &chr, i)?;
        for (id, job, first, second) in [
            (5, State::GiantSwing, &[0][..], &[1][..]),
            (49, State::RepeatedSmash, &[0], &[1, 0]),
            (85, State::GaleSmash, &[0], &[1]),
            (50, State::ThrowWeapon, &[0], &[3, 0]),
            (88, State::AtomicSmash, &[], &[]),
        ] {
            receive(&mut p, state(job), first)?;
            if !second.is_empty() {
                receive(&mut p, state(job), second)?;
            }
            let s = &p.runtime.skills.skills[&id];
            let attack = &p.runtime.resources.motions.attack;
            assert_eq!(
                attack.damage_bonus,
                s.attack_percent(i32::from(matches!(id, 49 | 85)), None) - 100,
                "{id} weapon {i}"
            );
            if id == 85 {
                let stun = attack
                    .active_status
                    .iter()
                    .find(|s| {
                        s.status == crate::character::active_status::ActiveStatus::Stun as i32
                    })
                    .context("no GaleSmash stun")?;
                assert_eq!(stun.duration, s.level_data(4, s.level, None));
                assert_eq!(stun.level, s.level_data(3, s.level, None));
            }
            if matches!(id, 5 | 49 | 85 | 88) {
                assert_eq!(attack.hit_wav, p.runtime.resources.weapon_sound(1));
            }
            if id == 5 {
                assert!(
                    p.effects
                        .animations
                        .iter()
                        .any(|e| e.attached && e.scale == [0.86, 0.76, 0.95, 1.02, 1.][i])
                );
            }
            receive(&mut p, CharacterState::Standing, &[])?;
            for index in p.priest_actions.exorcist.as_ref().unwrap().layers.values() {
                assert!(!p.effects.animations[*index].attached, "{id} residue");
            }
        }
    }
    Ok(())
}
/// 触发一个快捷格，持续推进动作直到收招，不能只进入状态后就算通过。
#[test]
fn shortcuts_release_and_complete() -> Result<()> {
    let a = archive()?;
    for (id, job) in [
        (5, State::GiantSwing),
        (41, State::HomeRun),
        (49, State::RepeatedSmash),
        (50, State::ThrowWeapon),
        (85, State::GaleSmash),
        (88, State::AtomicSmash),
        (38, State::ThrowTalisman),
        (39, State::ThrowTalisman),
        (40, State::ThrowTalisman),
    ] {
        let mut p = actor(&a, true, &[[id, 1]])?;
        let mut keys = BindingInputContext::default();
        press(&mut p, &mut keys, 1, true, false)?;
        assert_eq!(p.runtime.action.state, state(job), "shortcut {id}");
        let mut seen = BTreeSet::new();
        for now in (11..=15000).step_by(10) {
            press(&mut p, &mut keys, now, false, false)?;
            seen.extend(p.objects.instances.iter().map(|o| o.definition.index));
            if p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        assert_eq!(
            p.runtime.action.state,
            CharacterState::Standing,
            "stuck {id}"
        );
        if let Some(obj) = match id {
            49 => Some(24015),
            50 => Some(24014),
            38 => Some(24009),
            39 => Some(24010),
            40 => Some(24011),
            _ => None,
        } {
            assert!(
                seen.contains(&obj),
                "{id} missing object {obj} found {seen:?}"
            );
        }
        p.leave_room_objects(p.runtime.resources.now_ms)?;
        // place_in_room 在旧场景登记随行对象后才移交，不应在第一次回调后检查新场景。
        p.objects.reset_with_followers(OWNER, [300, 300]);
        assert!(
            p.objects
                .instances
                .iter()
                .all(|o| o.dead || o.definition.index != 24014)
        );
    }
    Ok(())
}
/// 05 抓取只可确认一个目标，正常收招和打断均解除。无双击 1A 允许不同目标，拒绝重放。
#[test]
fn home_run_atomic_grab_and_interrupt() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, false, &[[41, 2], [88, 1]])?;
    let id = [0x111, 23];
    let key = (u32::from(id[0]) << 16) | u32::from(id[1]);
    for interrupt in [true, false] {
        receive(&mut p, state(State::HomeRun), &[0])?;
        assert!(p.probing_grab());
        assert!(p.bind_peer_grab(id, 35));
        assert!(!p.bind_peer_grab([0x111, 24], 35));
        receive(&mut p, state(State::HomeRun), &[1, key as i32, 0])?;
        assert_eq!(p.grab_target(), Some(key));
        if !interrupt {
            let now = p.runtime.resources.now_ms;
            tick(&mut p, now + 1000)?;
            for (name, flip) in [("homerun/grab1.ani", 1), ("homerun/grab4.ani", 3)] {
                let layer = p
                    .effects
                    .animations
                    .iter()
                    .find(|a| a.path.ends_with(name))
                    .unwrap();
                assert_eq!(layer.animation.flip_type, Some(flip));
            }
            let n = p.runtime.skills.skills[&41].static_data(0, None);
            receive(&mut p, state(State::HomeRun), &[2, n])?;
            let skill = &p.runtime.skills.skills[&41];
            assert_eq!(
                p.runtime.resources.motions.attack.damage_bonus,
                skill.attack_percent(2, None) - 100
            );
            tick(&mut p, now + 2000)?;
            assert_eq!(p.grab_target(), None);
            assert_eq!(
                p.objects
                    .effects
                    .iter()
                    .filter(|v| v.path.ends_with("homerun/hit1.ani"))
                    .next()
                    .unwrap()
                    .attached
                    .len(),
                4
            );
        }
        receive(&mut p, CharacterState::Standing, &[])?;
        assert!(p.runtime.attack_enabled && p.runtime.hit_enabled);
        assert!(!p.holds_target(key));
    }
    receive(&mut p, state(State::AtomicSmash), &[])?;
    for victim in [key, key + 1] {
        let packet = SkillEffectPacket {
            identity: OWNER,
            skill: 88,
            data: victim.to_le_bytes(),
        }
        .message();
        assert!(!p.receive_exorcist_effect(&packet.body)?);
        p.grab_contact(
            [(victim >> 16) as u16, victim as u16],
            crate::collision::CollisionBox {
                origin: [0.; 3],
                size: [1.; 3],
            },
        );
        assert!(p.receive_exorcist_effect(&packet.body)?);
        assert!(!p.receive_exorcist_effect(&packet.body)?);
        assert!(p.holds_target(victim));
    }
    let at = p.runtime.resources.now_ms
        + p.runtime
            .resources
            .motions
            .getCurrentAnimation()
            .unwrap()
            .1
            .GetFrameStartTime(13)
        + 1;
    tick(&mut p, at)?;
    assert!(p.holds_target(key) && p.holds_target(key + 1));
    let m = p.runtime.resources.motions.getCurrentAnimation().unwrap().1;
    let end = at + m.GetFrameStartTime(15) - m.GetFrameStartTime(13);
    tick(&mut p, end)?;
    assert!(!p.holds_target(key) && !p.holds_target(key + 1));
    for victim in [key, key + 1] {
        let [x, y, z] = p.grab_landing(victim).unwrap();
        let [cx, cy, cz] = p.runtime.position();
        assert!((125..=165).contains(&(x - cx).abs()));
        assert_eq!([y, z], [cy - 1, cz]);
    }
    assert!(p.grab_landing(key + 2).is_none());
    Ok(())
}
/// 潜龙短按、长按与远端蓄力。装备有效等级不能被客户端从按住时间重新猜测。
#[test]
fn latent_dragon_shortcut_and_peer() -> Result<()> {
    let a = archive()?;
    for id in [1, 50] {
        for hold in [false, true] {
            let levels = [[id, 3], [66, 1]];
            let mut p = actor(&a, true, &levels)?;
            let mut keys = BindingInputContext::default();
            let mut emitted = BTreeSet::new();
            let mut notices = vec![];
            let mut extra_swing = false;
            for now in (1..6000).step_by(10) {
                notices.extend(press(
                    &mut p,
                    &mut keys,
                    now,
                    now == 1 || hold && now < 1800,
                    false,
                )?);
                if now == 1 {
                    assert_ne!(
                        p.runtime.action.state,
                        CharacterState::Standing,
                        "skill {id}"
                    );
                }
                extra_swing |= p.priest_actions.exorcist.as_ref().is_some_and(|x| x.phase == 2);
                emitted.extend(p.objects.instances.iter().map(|o| o.definition.index));
                if p.runtime.action.state == CharacterState::Standing {
                    break;
                }
            }
            assert_eq!(
                p.runtime.action.state,
                CharacterState::Standing,
                "stuck {id}"
            );
            if id == 1 {
                let packet = notices
                    .iter()
                    .find(|n| {
                        n.opcode == 0x1a
                            && SkillEffectPacket::<1>::decode_body(&n.body)
                                .is_ok_and(|v| v.skill == 1)
                    })
                    .context("missing AntiairUpper release")?;
                let mut peer = actor(&a, false, &levels)?;
                receive(&mut peer, state(State::AntiairUpper), &[])?;
                assert!(peer.receive_exorcist_effect(&packet.body)?);
                assert!(!peer.receive_exorcist_effect(&packet.body)?);
                assert_eq!(emitted.contains(&24017), hold);
                assert_eq!(emitted.contains(&24018), hold);
            } else {
                assert_eq!(extra_swing, hold);
                assert!(emitted.contains(&24014));
            }
        }
    }
    Ok(())
}

/// 索引只用于选择 CHR 列。原档技能分别标注物理、魔法或不吃武器倍率，不按技能说明或所在技能树推测。
#[test]
fn weapon_costs_equipment_and_pvp() -> Result<()> {
    use crate::{character::character_entry::SkillLevelAdjustment, skill::WeaponEffectType};
    let a = archive()?;
    let (_, chr) = Document::for_job(&a, 4)?;
    let levels: Vec<_> = WEAPON_SKILLS
        .iter()
        .chain(SPELLS)
        .map(|id| [*id as u8, 1])
        .chain([[66, 1]])
        .collect();
    let mut p = actor(&a, true, &levels)?;
    let gear = [SkillLevelAdjustment {
        job: 4,
        skill: 49,
        amount: 1,
    }];
    p.install_skills_with_equipment(&a, &levels, &gear)?;
    assert_eq!(p.runtime.skills.skills[&49].level, 2);
    let table = std::sync::Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    let base = p.runtime.skills.skills[&66].static_data(15, None);
    for duel in [false, true] {
        if duel {
            p.install_pvp_skills(&a, &table, &gear)?;
            assert_ne!(p.runtime.skills.skills[&66].static_data(15, None), base);
        }
        for kind in 0..5 {
            p.change_weapon(&a, &chr, kind)?;
            let rates = chr.weapon_skill_info.as_ref().unwrap()[kind]
                .parameters
                .map(|v| v as f32);
            assert_eq!(p.skill_environment.weapon_multipliers, rates);
            for &id in WEAPON_SKILLS.iter().chain(SPELLS) {
                let s = &p.runtime.skills.skills[&id];
                let [cost, cool] = match s.data.weapon_effect_type {
                    WeaponEffectType::Physical => [rates[0], rates[1]],
                    WeaponEffectType::Magical => [rates[2], rates[3]],
                    WeaponEffectType::None => [1., 1.],
                };
                let mut owner = p.skill_environment.owner();
                let raw = s.mp_cost(-1, None)?;
                let want = (f64::from(raw)
                    * f64::from(owner.skill_mp_multiplier * s.mp_cost_rate * cost))
                    as i32;
                assert_eq!(
                    s.mp_cost(-1, Some(&mut owner))?,
                    want,
                    "MP {id} weapon {kind} duel={duel}"
                );
                if !s.data.cool_time.is_empty() {
                    let ms = (f64::from(s.cool_time(-1, None)?) * f64::from(cool)) as i32;
                    let want = (f64::from(ms) * f64::from(owner.cool_time_multiplier)) as i32;
                    assert_eq!(
                        s.cool_time(-1, Some(&mut owner))?,
                        want,
                        "cool {id} weapon {kind} duel={duel}"
                    );
                }
            }
        }
    }
    Ok(())
}

/// 附加区先于观察席命中帧到达，核验错误席位、重放、参数变更和 4BA080 的真实附层数量。
#[test]
fn weapon_objects_before_observer_frame() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, StationaryObjectPacket};
    let a = archive()?;
    for (id, job, args, frame) in [
        (49, State::RepeatedSmash, [1, 1], 9),
        (50, State::ThrowWeapon, [3, 0], 3),
    ] {
        let mut p = actor(&a, true, &[[id, 2]])?;
        let mut peer = actor(&a, false, &[[id, 2]])?;
        for c in [&mut p, &mut peer] {
            receive(c, state(job), &[0])?;
            receive(c, state(job), &args)?;
        }
        let time = p
            .runtime
            .resources
            .motions
            .getCurrentAnimation()
            .unwrap()
            .1
            .GetFrameStartTime(frame)
            + 1;
        tick(&mut p, time)?;
        let mut out = vec![];
        p.objects.publish_creations(0, &mut out)?;
        let msg = out
            .iter()
            .find(|p| p.opcode == CREATE_PASSIVE_OBJECT)
            .context("missing 15")?;
        if id == 50 {
            // 这个角色只装入技能，尚未调用装备入口，+1DD4 相当于空指针。
            use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket};
            let data = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?.data;
            assert_eq!(data.len(), 6);
        }
        if id == 49 {
            let mut bad = StationaryObjectPacket::<12>::decode_body(&msg.body)?;
            bad.data[2] ^= 1;
            assert!(!peer.receive_exorcist_weapon(&bad.message().body, 0, time)?);
        }
        assert!(!peer.receive_exorcist_weapon(&msg.body, 1, time)?);
        assert!(peer.receive_exorcist_weapon(&msg.body, 0, time)?);
        assert!(!peer.receive_exorcist_weapon(&msg.body, 0, time)?);
        assert_eq!(peer.objects.instances.len(), 1);
        let o = &peer.objects.instances[0];
        let local = &p.objects.instances[0];
        assert_eq!(o.peer_id, local.peer_id);
        assert_eq!(o.position(), local.position());
        if id == 49 {
            assert_eq!(o.attached.len(), 7);
            assert_eq!(o.animation.as_ref().unwrap().flip_type, Some(1));
            for (i, layer) in o.attached.iter().enumerate() {
                assert_eq!(layer.clock.flip_type, (i < 5).then_some(1));
                assert_eq!(layer.scale, o.body_scale());
            }
        }
        tick(&mut peer, time)?;
        assert!(!peer.receive_exorcist_weapon(&msg.body, 0, time)?);
        if id == 50 {
            use dnf_protocol::peer::{DESTROY_OBJECT, DestroyObjectPacket};
            // 模拟观察席先播完消失动画。+170(0) 不得越过控制权自行注销。
            let mut removed = vec![];
            for at in (time + 10..time + 10000).step_by(10) {
                tick(&mut peer, at)?;
                tick(&mut p, at)?;
                p.objects.publish_removals(&mut removed)?;
                if !removed.is_empty() {
                    tick(&mut peer, at + 100)?;
                    break;
                }
            }
            assert_eq!(removed.len(), 1);
            assert_eq!(removed[0].opcode, DESTROY_OBJECT);
            let key = DestroyObjectPacket::decode_body(&removed[0].body)?.0;
            assert!(peer.objects.receive_registered_removal(key)?);
            assert!(!peer.objects.receive_registered_removal(key)?);
        }
    }
    Ok(())
}

/// 真实绑定键连打和转身。首次、循环和终结分开选择附层，1A 重启不能再扣一次技能。
#[test]
fn repeat_input_and_direction() -> Result<()> {
    let a = archive()?;
    for (id, job) in [(5, State::GiantSwing), (49, State::RepeatedSmash)] {
        let levels = [[id, 1]];
        let mut p = actor(&a, true, &levels)?;
        let mut q = actor(&a, false, &levels)?;
        let mut keys = BindingInputContext::default();
        let mut first = false;
        let mut messages = 0;
        let mut final_stage = false;
        receive(&mut q, state(job), &[0])?;
        for now in (1..10000).step_by(10) {
            keys.primary
                .set_key(p.skill_environment.bindings.keys[&2].key, now > 50);
            let out = press(&mut p, &mut keys, now, now == 1, now > 80 && now % 100 < 50)?;
            let x = p.priest_actions.exorcist.as_ref().unwrap();
            if id == 5 && x.phase == 1 && !first {
                assert!(p.effects.animations[x.layers[physical::LAYERS[0].0]].attached);
                receive(&mut q, state(job), &[1])?;
                first = true;
            }
            for m in out.iter().filter(|m| m.opcode == 0x1a) {
                q.runtime.resources.now_ms = now;
                assert!(q.receive_exorcist_effect(&m.body)?);
                assert_eq!(x.hits, q.priest_actions.exorcist.as_ref().unwrap().hits);
                if id == 5 {
                    assert!(p.effects.animations[x.layers[physical::LAYERS[1].0]].attached);
                    assert!(!p.effects.animations[x.layers[physical::LAYERS[0].0]].attached);
                } else {
                    assert_eq!(p.runtime.resources.facing, MovementDirection::Left);
                    assert_eq!(q.runtime.resources.facing, p.runtime.resources.facing);
                }
                messages += 1;
            }
            final_stage |= x.phase == if id == 5 { 2 } else { 1 };
            if p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        assert!(messages > 0 && final_stage, "{id}, {messages}");
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}

/// 疾风打只在副本和实际技能列允许时打开起手覆盖。跨过末击第一帧及中断均应释放。
#[test]
fn gale_armor_window() -> Result<()> {
    let a = archive()?;
    let table = std::sync::Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for duel in [false, true] {
        let mut p = actor(&a, false, &[[85, 1]])?;
        if duel {
            p.install_pvp_skills(&a, &table, &[])?;
        }
        let armor = p.runtime.skills.skills[&85].static_data(2, None) == 1;
        assert_eq!(armor, !duel);
        for interrupted in [true, false] {
            receive(&mut p, state(State::GaleSmash), &[0])?;
            assert_eq!(
                p.runtime.resources.motions.object_damage_type() == Some(1),
                armor
            );
            if !interrupted {
                receive(&mut p, state(State::GaleSmash), &[1])?;
                assert_eq!(
                    p.runtime.resources.motions.object_damage_type() == Some(1),
                    armor
                );
                let deadline = p.runtime.resources.now_ms
                    + p.runtime
                        .resources
                        .motions
                        .getCurrentAnimation()
                        .unwrap()
                        .1
                        .GetFrameStartTime(1)
                    + 1;
                tick(&mut p, deadline)?;
                assert_ne!(p.runtime.resources.motions.object_damage_type(), Some(1));
            }
            receive(&mut p, CharacterState::Standing, &[])?;
            assert_ne!(p.runtime.resources.motions.object_damage_type(), Some(1));
        }
    }
    Ok(())
}

/// 从技能指令进入蓄力，故意在蓄气帧触发命中停顿。停顿不丢发动键，满蓄只送一次。
#[test]
fn command_hold_and_hit_pause() -> Result<()> {
    use crate::character::input::LogicalKey::{Right, Skill, Up};
    let a = archive()?;
    for id in [1, 50] {
        let mut p = actor(&a, true, &[[id, 1], [66, 1]])?;
        let mut d = BindingInputContext::default();
        let mut now = 0;
        if id == 50 {
            for (key, down) in [(Up, true), (Up, false), (Right, true), (Right, false)] {
                now += 20;
                d.primary
                    .set_key(p.skill_environment.bindings.keys[&(key as i32)].key, down);
                press(&mut p, &mut d, now, false, false)?;
            }
        }
        let key = p.skill_environment.bindings.keys[&(Skill as i32)].key;
        d.primary.set_key(key, true);
        let limit = p.runtime.skills.skills[&66].static_data(if id == 1 { 4 } else { 10 }, None);
        let mut start = None;
        let mut count = 0;
        let mut full_swing = false;
        let mut result = Vec::new();
        for _ in 0..1000 {
            now += 10;
            if start.is_some_and(|s| now - s >= limit + 150) {
                d.primary.set_key(key, false);
            }
            let messages = press(&mut p, &mut d, now, false, false)?;
            let x = p.priest_actions.exorcist.as_ref().unwrap();
            if start.is_none()
                && x.hold(&p.runtime, id.into())
                    .is_some_and(|v| v.progress > 0.)
            {
                start = Some(now);
                p.runtime.pause_for_hit(100)?;
            }
            if x.phase == 2 && id == 50 {
                full_swing = true;
            }
            for m in messages.into_iter().filter(|m| m.opcode == 0x1a) {
                let n = SkillEffectPacket::<1>::decode_body(&m.body)?;
                if n.skill == 1 {
                    result.push(n.data[0]);
                }
            }
            count += 1;
            if p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        assert!(count < 1000 && start.is_some(), "skill {id}");
        if id == 1 {
            assert_eq!(result, [100]);
        } else {
            assert!(full_swing);
        }
    }
    Ok(())
}

/// 驱魔震慑末击在攻击键持续按下时触发潜龙，真实 1A 后才允许另一席收到 24016。
#[test]
fn force_finisher_charged_quake() -> Result<()> {
    use dnf_protocol::peer::CREATE_PASSIVE_OBJECT;
    let a = archive()?;
    let levels = [[67, 1], [66, 1]];
    let mut p = actor(&a, true, &levels)?;
    let mut q = actor(&a, false, &levels)?;
    let mut d = BindingInputContext::default();
    for c in [&mut p, &mut q] {
        receive(c, CharacterState::NormalAttack, &[2])?;
    }
    let mut count = 0;
    let mut confirmed = false;
    let deadline = p.runtime.skills.skills[&66].static_data(0, None) + 500;
    for now in (10..4000).step_by(10) {
        tick(&mut q, now)?;
        let mut out = press(&mut p, &mut d, now, false, now < deadline)?;
        p.objects.publish_creations(0, &mut out)?;
        for m in out {
            if m.opcode == 0x1a {
                let packet = SkillEffectPacket::<1>::decode_body(&m.body)?;
                assert_eq!((packet.skill, packet.data), (66, [100]));
                assert!(q.receive_exorcist_effect(&m.body)?);
                assert_eq!(p.runtime.resources.motions.object_damage_type(), Some(1));
                confirmed = true;
            }
            if m.opcode == CREATE_PASSIVE_OBJECT {
                assert!(confirmed);
                assert!(q.receive_exorcist_weapon(&m.body, 0, now)?);
                let o = q
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 24016)
                    .unwrap();
                assert_eq!(
                    o.attack.as_ref().unwrap().damage_bonus,
                    p.runtime.skills.skills[&66].static_data(3, None)
                );
                count += 1;
            }
        }
        if p.runtime.action.state == CharacterState::Standing {
            break;
        }
    }
    assert_eq!(count, 1);
    assert_eq!(p.runtime.resources.motions.object_damage_type(), None);
    Ok(())
}

/// 公共普攻末段、空斩打和巨旋风的暂留帧换房后都须解开。残局不能继续在新房间创建冲击波。
#[test]
fn charge_room_cleanup() -> Result<()> {
    let a = archive()?;
    for id in [1, 50, 66] {
        let mut p = actor(&a, true, &[[if id == 66 { 67 } else { id }, 1], [66, 1]])?;
        if id == 66 {
            receive(&mut p, CharacterState::NormalAttack, &[2])?;
        }
        let mut d = BindingInputContext::default();
        let mut paused = false;
        for now in (10..2500).step_by(10) {
            press(&mut p, &mut d, now, id != 66, id == 66)?;
            let x = p.priest_actions.exorcist.as_ref().unwrap();
            if x.dragon.source == i32::from(id)
                && (if id == 66 {
                    p.runtime.resources.motions.getCurrentAnimation().unwrap().1.IsPause()
                } else {
                    x.hold(&p.runtime, id.into())
                        .is_some_and(|v| v.progress > 0.)
                })
            {
                paused = true;
                p.leave_room_objects(now)?;
                assert_eq!(p.runtime.action.state, CharacterState::Standing);
                assert_eq!(p.priest_actions.exorcist.as_ref().unwrap().dragon.source, 0);
                assert!(!p.runtime.resources.motions.getCurrentAnimation().unwrap().1.IsPause());
                tick(&mut p, now + 500)?;
                assert!(p.objects.instances.is_empty());
                break;
            }
        }
        assert!(paused, "skill {id}");
    }
    Ok(())
}

/// 跳跃中断受 5 的 S6 和 49 的 S3 控制，起手、转身和重复攻击不能绕过同一次收招。
#[test]
fn repeated_jump_exit() -> Result<()> {
    let a = archive()?;
    for (id, col) in [(5, 6), (49, 3)] {
        let mut p = actor(&a, true, &[[id, 1]])?;
        let mut d = BindingInputContext::default();
        let key = p.skill_environment.bindings.keys[&6].key;
        let enabled = p.runtime.skills.skills[&i32::from(id)].static_data(col, None) == 1;
        for now in (10..=100).step_by(10) {
            d.primary.set_key(key, now == 100);
            press(&mut p, &mut d, now, now == 10, false)?;
            assert_eq!(
                p.runtime.action.state == CharacterState::Standing,
                enabled && now == 100,
                "{id} @ {now}"
            );
        }
        assert_eq!(p.priest_actions.exorcist.as_ref().unwrap().skill == 0, enabled);
    }
    Ok(())
}

/// 05h 和发射帧之间更换第九槽，同时覆盖 15h 早到、穿戴通知晚到及发射后再次换装。
#[test]
fn exorcist_throw_switch() -> Result<()> {
    use crate::character::equipment::EquipmentRules;
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, ParticleMovement, PassiveObjectPacket};
    use dnf_protocol::player::EquippedItem;
    let a = archive()?;
    let (_, chr) = Document::for_job(&a, 4)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let wear = |c: &mut PlayerCharacter, id: u32, attribute: u8, enhance_type: u8| -> Result<()> {
        let equipped = [EquippedItem {
            slot: 9,
            id,
            durability: 1,
            look: id,
            additional: 0,
            attribute,
            enchant: 0,
            enhance_type,
            enhance_value: 0,
            avatar_sockets: vec![],
        }];
        let worn = if id == 0 { &[][..] } else { &equipped[..] };
        let item = if id == 0 {
            dnf_protocol::default_weapon(4)?
        } else {
            id
        };
        let kind = catalog
            .get(item)?
            .parameters
            .as_deref()
            .unwrap()
            .sub_type
            .unwrap();
        c.change_weapon(&a, &chr, kind.try_into()?)?;
        // 对照组额外修改第九槽的静态列和等级列，必须在安装装备后核对，不可只替换武器编号。
        let modifiers = &mut c.skill_environment.modifier.slots[9].equipment;
        modifiers.clear();
        if (id, attribute, enhance_type) == (36200, 11, 3) {
            use crate::skill::{SkillDataSource, SkillModification};
            for (source, index) in [
                (SkillDataSource::StaticData, 0),
                (SkillDataSource::LevelInfo, 1),
            ] {
                modifiers.push(SkillModification {
                    job: 4,
                    skill: 50,
                    index,
                    operation: 0,
                    amount: 17,
                    source,
                    mode: 3,
                });
            }
        }
        EquipmentRules::install_worn_weapon_data(&catalog, worn, c)?;
        Ok(())
    };
    for (next, attribute, amp) in [
        (35001, 0, 0),
        (35300, 0, 0),
        (35600, 0, 0),
        (35900, 0, 0),
        (36200, 0, 0),
        (0, 0, 0),
        (35001, 0x8d, 2),
        (36200, 11, 3),
    ] {
        let start = |c: &mut PlayerCharacter| -> Result<()> {
            wear(c, 35001, 0, 0)?;
            receive(c, state(State::ThrowWeapon), &[0])?;
            receive(c, state(State::ThrowWeapon), &[3, 0])?;
            assert!(c.can_change_equipment(9));
            Ok(())
        };
        let mut p = actor(&a, true, &[[50, 2]])?;
        start(&mut p)?;
        wear(&mut p, next, attribute, amp)?;
        let time = p
            .runtime
            .resources
            .motions
            .getCurrentAnimation()
            .unwrap()
            .1
            .GetFrameStartTime(3)
            + 1;
        tick(&mut p, time)?;
        let mut out = vec![];
        p.objects.publish_creations(0, &mut out)?;
        let body = &out
            .iter()
            .find(|p| p.opcode == CREATE_PASSIVE_OBJECT)
            .unwrap()
            .body;
        let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(body)?;
        let item = p.objects.instances[0]
            .thrown_weapon()
            .context("missing thrown weapon")?;
        assert_eq!(
            item.0,
            if next == 0 {
                dnf_protocol::default_weapon(4)?
            } else {
                next
            }
        );
        assert_eq!((item.1, item.2), (attribute & 31, amp));
        assert_eq!(&packet.data[6..10], item.0.to_le_bytes().as_slice());
        assert_eq!(&packet.data[10..], &[item.1, item.2]);
        wear(&mut p, 35600, 0, 0)?;
        assert_eq!(p.objects.instances[0].thrown_weapon(), Some(item));
        if amp == 3 {
            let mut q = actor(&a, false, &[[50, 2]])?;
            start(&mut q)?;
            let mut illegal = packet.clone();
            illegal.parameter += 1;
            assert!(!q.receive_exorcist_weapon(&illegal.encode_particle()?, 0, time)?);
            assert_eq!(q.pending_throw_identity(), Some(packet.identity));
            wear(&mut q, next, attribute, amp)?;
            assert!(q.objects.instances.is_empty() && q.pending_throw_identity().is_none());
            assert!(q.receive_exorcist_weapon(body, 0, time)?);
            let mut q = actor(&a, false, &[[50, 2]])?;
            start(&mut q)?;
            assert!(!q.receive_exorcist_weapon(body, 0, time)?);
            assert_eq!(q.pending_throw_identity(), Some(packet.identity));
            receive(&mut q, CharacterState::Standing, &[])?;
            assert!(!q.receive_exorcist_weapon(body, 0, time)?);
            wear(&mut q, next, attribute, amp)?;
            assert!(q.pending_throw_identity().is_none());
            assert_eq!(q.objects.instances.len(), 1);
            assert_eq!(
                q.objects.instances[0].network_identity(),
                Some(packet.identity)
            );
            let mut cancelled = actor(&a, false, &[[50, 2]])?;
            start(&mut cancelled)?;
            assert!(!cancelled.receive_exorcist_weapon(body, 0, time)?);
            receive(&mut cancelled, CharacterState::Damage, &[4, 0, 0, 0, 0])?;
            wear(&mut cancelled, next, attribute, amp)?;
            assert!(
                cancelled.pending_throw_identity().is_none()
                    && cancelled.objects.instances.is_empty()
            );
        }
        for (late_wear, after_frame) in [(false, false), (false, true), (true, false)] {
            let mut q = actor(&a, false, &[[50, 2]])?;
            assert!(!q.receive_exorcist_weapon(body, 0, time)?);
            start(&mut q)?;
            if !late_wear {
                wear(&mut q, next, attribute, amp)?;
            }
            if after_frame {
                tick(&mut q, time)?;
                wear(&mut q, 35600, 0, 0)?;
            }
            assert!(!q.receive_exorcist_weapon(body, 1, time)?);
            let mut invalid = body.clone();
            invalid[19..21].fill(255);
            assert!(!q.receive_exorcist_weapon(&invalid, 0, time)?);
            for i in 0..9 {
                let mut bad = packet.clone();
                match i {
                    0 => bad.owner[1] ^= 1,
                    1 => bad.secondary[1] ^= 1,
                    2 => bad.identity[0] ^= 1,
                    3 => bad.parameter += 1,
                    4 => bad.motion.life += 1,
                    5 => bad.data[0] ^= 1,
                    6 => bad.data[10] = 255,
                    7 => bad.data[11] = crate::inventory::UNPURIFIED,
                    _ => bad.data[6..10].fill(0),
                }
                assert!(
                    !q.receive_exorcist_weapon(&bad.encode_particle()?, 0, time)?,
                    "variant {i}"
                );
            }
            assert!(q.objects.instances.is_empty());
            let accepted = q.receive_exorcist_weapon(body, 0, time)?;
            if late_wear && (next, attribute, amp) != (35001, 0, 0) {
                assert!(!accepted && q.objects.instances.is_empty());
                assert!(!q.receive_exorcist_weapon(body, 0, time)?);
                wear(&mut q, next, attribute, amp)?;
            } else {
                assert!(accepted);
            }
            if !after_frame {
                tick(&mut q, time)?;
            }
            assert_eq!(q.objects.instances.len(), 1);
            assert_eq!(q.objects.instances[0].thrown_weapon(), Some(item));
            assert!(!q.receive_exorcist_weapon(body, 0, time)?);
            let mut replay = packet.clone();
            replay.identity[1] += 1;
            assert!(!q.receive_exorcist_weapon(&replay.encode_particle()?, 0, time)?);
        }
    }
    Ok(())
}
