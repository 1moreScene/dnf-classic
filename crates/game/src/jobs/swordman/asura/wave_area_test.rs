//! 地面阵的技能请求、状态通知、选敌、拘束和两端独立物件时钟。
use super::*;
use crate::{
    action::{Candidate, Key, Kind},
    passive_object::HoldTarget,
};
use dnf_protocol::peer::{
    CHANGE_SKILL_EFFECT, CREATE_PASSIVE_OBJECT, SET_STATE, SetStatePacket, WaveSpinEffect,
};
const HERO: [u16; 2] = [0x111, 22];
const FOE: [u16; 2] = [0x211, 7];

/// 同一场景包括同队成员、超出高度、超出半径和一个允许拘束的敌人。
fn setup(
    a: &Archive,
    skill: i32,
    marks: i32,
    remote: bool,
    right: bool,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 0, [600., 200., 0.], 0, 0, 60, 4)?;
    p.runtime.network_identity = Some(HERO);
    p.runtime.controlling = !remote;
    p.runtime.resources.facing = if right {
        Direction::Right
    } else {
        Direction::Left
    };
    p.install_skills(a, &[[47, 1], [57, 1], [74, 1]])?;
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            id: 3037,
            slot: 169,
            additional: 3,
            ..Default::default()
        });
    let keys = &mut p.runtime.skill_input.entries;
    let slot = keys
        .iter()
        .position(|s| *s == Some(skill))
        .context("missing shortcut")?;
    keys.swap(slot, 0);
    for _ in 0..marks {
        asura::grant_mark(&mut p.runtime, &mut p.skill_environment.modifier, 0)?;
    }
    assert_eq!(p.runtime.common_skills.wave_mark_count(), marks);
    let me = Candidate {
        key: Key::Character(HERO),
        network: Some(HERO),
        kind: Kind::Character(1),
        team: Some(0),
        position: [600, 200, 0],
        right,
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
    let victim = Candidate {
        key: Key::Monster(FOE),
        network: Some(FOE),
        kind: Kind::Monster(1),
        team: Some(100),
        position: [if right { 725 } else { 475 }, 200, 0],
        ..me
    };
    let allies = Candidate {
        key: Key::Character([0x111, 23]),
        network: Some([0x111, 23]),
        kind: Kind::Character(2),
        position: victim.position,
        ..me
    };
    let far = Candidate {
        key: Key::Monster([0x211, 8]),
        network: Some([0x211, 8]),
        position: [1500, 200, 0],
        ..victim
    };
    let high = Candidate {
        key: Key::Monster([0x211, 9]),
        network: Some([0x211, 9]),
        position: [victim.position[0], 200, 600],
        ..victim
    };
    let scene = [me, victim, allies, far, high];
    p.objects.hold_targets = scene
        .iter()
        .map(|c| HoldTarget {
            key: c.key,
            height: 100,
            hittable: true,
            grabbable: true,
            grabbable_without_flag: true,
        })
        .collect();
    p.objects.install_scene(HERO, remote, scene.into());
    Ok(p)
}

/// 注册真实按键，保留技能消耗和状态变化的原始顺序。
fn step(
    p: &mut PlayerCharacter,
    input: &mut crate::input::BindingInputContext,
    now: i32,
) -> Result<Vec<dnf_protocol::nudp::PeerMessage>> {
    input
        .primary
        .set_key(p.skill_environment.bindings.shortcuts[0], now == 10);
    let keys = p
        .skill_environment
        .bindings
        .sample(input, &mut p.runtime, true);
    p.update(now, &keys, None)?;
    let mut out = vec![];
    p.apply_notifications(Some(&mut out))?;
    p.objects.publish_creations(1, &mut out)?;
    Ok(out)
}

/// 原 78CFF7 没有刻印时不进入施法，不扣除无色小晶块。
#[test]
fn requires_wave_mark() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = setup(&a, 74, 0, false, true)?;
    step(&mut p, &mut Default::default(), 10)?;
    assert!(p.runtime.casting.is_none());
    assert!(p.skill_environment.inventory.take_request().is_none());
    Ok(())
}

/// 模拟外部位移校正，两端分别更新目标的三个坐标，保留场景中其余对象。
fn move_target(player: &mut PlayerCharacter, position: [i32; 3]) {
    let mut scene = player.objects.action_scene().to_vec();
    scene
        .iter_mut()
        .find(|c| c.network == Some(FOE))
        .unwrap()
        .position = position;
    player
        .objects
        .install_scene(HERO, !player.runtime.controlling, scene.into());
}

/// 同一施法从快捷栏到结束，接收者只认 05、15、1A，不再自行选敌。
fn replay(skill: i32, marks: i32) -> Result<()> {
    let a = crate::test_archive()?;
    for right in [false, true] {
        let mut p = setup(&a, skill, marks, false, right)?;
        let mut peer = setup(&a, skill, marks, true, right)?;
        let mut input = crate::input::BindingInputContext::default();
        let attack_key = p.skill_environment.bindings.keys[&(LogicalKey::Attack as i32)].key;
        let mut accelerated = false;
        let mut states = vec![];
        let (mut creates, mut hits, mut bound, mut flight, mut burst, mut loops) =
            (0, 0, false, false, false, 0);
        let mut moved = false;
        let mut released = false;
        let bound_at = [if right { 733 } else { 468 }, 206, 12];
        let mut verify_release = false;
        for now in (10..=8500).step_by(10) {
            if skill == 57 && !moved && p.wave_hold(FOE).is_some() {
                for side in [&mut p, &mut peer] {
                    move_target(side, bound_at);
                }
                moved = true;
            }
            peer.update(now, &BTreeSet::new(), None)?;
            // 78D1C7 右向时连续按 X，左向时不按键。两端的状态序列应相同。
            input.primary.set_key(attack_key, skill == 74 && right
                && matches!(p.runtime.action.state.native_code(), 10 | 41) && now % 80 == 0);
            let out = step(&mut p, &mut input, now)?;
            for msg in out {
                match msg.opcode {
                    SET_STATE => {
                        let packet = SetStatePacket::decode_body(&msg.body)?;
                        states.push(packet.state);
                        let state = p.runtime.action.state;
                        assert_eq!(state.native_code(), i32::from(packet.state));
                        enter(&mut peer, state, &packet.arguments)?;
                    }
                    CHANGE_SKILL_EFFECT if msg.body.get(4) == Some(&74) => {
                        let fx = WaveSpinEffect::decode_body(&msg.body)?;
                        if let dnf_protocol::peer::WaveSpinChange::Speed(rate) = &fx.effect {
                            accelerated |= *rate > 1.;
                        }
                        assert!(peer.receive_wave_spin_effect(fx)?);
                        loops += 1;
                    }
                    CREATE_PASSIVE_OBJECT => {
                        assert!(!peer.receive_mastery_object(&msg.body, 2, now)?);
                        assert!(peer.receive_mastery_object(&msg.body, 1, now)?);
                        assert!(!peer.receive_mastery_object(&msg.body, 1, now)?);
                        creates += 1;
                    }
                    _ => {}
                }
            }
            if skill == 74 {
                for side in [&p, &peer] {
                    let r = &side.runtime;
                    let spinning = r.casting.is_some_and(|c| c.phase == crate::character::state::CastingPhase::Casting);
                    assert_eq!(r.resources.motions.object_damage_type(), spinning.then_some(1),
                        "now={now} state={:?}", r.action.state);
                    assert_eq!(r.skill_effects.ungrabbable, spinning || r.action.state.native_code() == 41);
                }
            }
            if moved && !released {
                for side in [&p, &peer] {
                    let orb = side
                        .objects
                        .instances
                        .iter()
                        .find(|o| o.definition.index == 20021)
                        .context("missing shock wave orb")?;
                    assert_eq!(orb.position(), [bound_at[0], bound_at[1] + 1, bound_at[2]]);
                }
                if verify_release {
                    released = true;
                } else if p.wave_hold(FOE).is_none() {
                    // 终结动作起始后，再次移动不得改变爆炸中心。
                    for side in [&mut p, &mut peer] {
                        move_target(side, [700, 196, 0]);
                    }
                    verify_release = true;
                }
            }
            if let Some(pos) = p.wave_hold(FOE) {
                bound = true;
                assert_eq!(peer.wave_hold(FOE), Some(pos));
                if let Some([_, _, 80]) = pos {
                    flight = true;
                }
            }
            for o in &p.objects.instances {
                if skill == 57
                    && o.attack_enabled
                    && o.shock_contact(FOE, [600, 200, 0], 100).is_some()
                    && o.shock_hold(FOE)
                {
                    hits += 1;
                }
                if o.definition.index == 20038 {
                    if o.attached.is_empty() {
                        burst = true;
                    } else {
                        assert_eq!(o.attached.len(), 3);
                    }
                }
            }
        }
        assert!(
            bound,
            "no hold skill={skill} states={states:?} created={creates}"
        );
        assert_eq!(creates, marks.max(1));
        assert!(p.objects.instances.is_empty() && peer.objects.instances.is_empty());
        assert!(p.wave_hold(FOE).is_none() && peer.wave_hold(FOE).is_none());
        assert!(p.wave_visuals().next().is_none());
        assert_eq!(p.runtime.action.state, Action::Standing);
        if skill == 57 {
            for player in [&p, &peer] {
                for name in ["SM_JAKYEOL_WAVE_01", "SM_JAKYEOL_WAVE_02", "JAKYEOL_FLASH",
                    "JAKYEOL_SWING", "JAKYEOL_LAND", "BUDD_LIGHTBALL", "R_GHOSTRUN_HIT"] {
                    check_sound(player, name, 1);
                }
            }
            assert!(moved && released);
            assert_eq!(states, [31, 31, 0]);
            assert_eq!(hits, 5);
        } else {
            assert_eq!(states, [10, 10, 41, 0]);
            for player in [&p, &peer] {
                for name in ["SM_BOODONG_START", "SM_BOODONG_EXLPOSION", "BOODONG_CIRCLE_LOOP"] {
                    check_sound(player, name, 1);
                }
                check_sound(player, "BOODONG_EXPLOSION", marks as usize);
                check_sound(player, "WAVE_CARVING_END", 0);
            }
            assert_eq!(accelerated, right);
            assert!(loops > 1 && flight && burst);
            assert_eq!(p.runtime.common_skills.wave_mark_count(), 0);
        }
    }
    Ok(())
}

/// 64B98D 取主体高度瞄准；783914 另查受击资格，4EA368 还要检查抓取资格。
#[test]
fn wave_target_height() -> Result<()> {
    use crate::passive_object::wave_eye::Parameters;
    let a = crate::test_archive()?;
    let params = Parameters::load(&a)?;
    for right in [true, false] {
        let mut p = setup(&a, 57, 0, false, right)?;
        let sign = if right { 1 } else { -1 };
        let origin = [600, 200, 0];
        let target = [600 + sign * 400, 205, 12];
        move_target(&mut p, target);
        let mut foe = *p.objects.hold_targets.iter().find(|v| v.key == Key::Monster(FOE)).unwrap();
        foe.height = 95;
        for (hittable, grabbable) in [(false, false), (true, false), (true, true)] {
            foe.hittable = hittable;
            foe.grabbable = grabbable;
            p.objects.hold_targets = [foe].into();
            assert_eq!(p.objects.eye_target(&params, origin, sign), [target[0], 205, 59]);
            for grab in [false, true] {
                let found = p.objects.wave_targets(HERO, target, 100, 50, grab);
                assert_eq!(found.len(), usize::from(hittable && (!grab || grabbable)));
                if let Some((_, height)) = found.first() {
                    assert_eq!(*height, 95);
                }
            }
        }
        p.runtime.height = 95;
        p.runtime.damage_box_enabled = false;
        let actor = HoldTarget::character(&p.runtime).unwrap();
        assert!(!actor.hittable);
        assert_eq!(actor.height, 95);
    }
    Ok(())
}

/// 57 固定点五次伤害、解控和退场。
#[test]
fn shock_wave_area() -> Result<()> {
    replay(57, 0)
}
/// 74 三枚焰珠分方向出手、移位、爆炸及解除。
#[test]
fn wave_spin_area() -> Result<()> {
    replay(74, 3)
}

/// 普攻仍扣血但不请求硬直。破霸体和致死攻击仍可中断，退出同时解除目标、焰珠和抓取门。
#[test]
fn wave_spin_area_hit() -> Result<()> {
    use crate::combat::defense_response::DefenseResponse;
    let pvf = crate::test_archive()?;
    let mut attacker = setup(&pvf, 74, 0, false, true)?;
    enter(&mut attacker, Action::NormalAttack, &[0])?;
    let normal = attacker.runtime.resources.motions.attack.clone();
    assert!(normal.reacts_to_hit(true) && normal.ignore_super_armor == 0);
    let defense = DefenseResponse { kind: 0, damage_percent: 100 };
    for fatal in [false, true] {
        let mut p = setup(&pvf, 74, 1, false, false)?;
        let mut peer = setup(&pvf, 74, 1, true, false)?;
        let mut input = Default::default();
        for now in (10..=3500).step_by(10) {
            peer.update(now, &BTreeSet::new(), None)?;
            for msg in step(&mut p, &mut input, now)? {
                match msg.opcode {
                    SET_STATE => {
                        let state = SetStatePacket::decode_body(&msg.body)?;
                        enter(&mut peer, p.runtime.action.state, &state.arguments)?;
                    }
                    CHANGE_SKILL_EFFECT if msg.body.get(4) == Some(&74) => {
                        assert!(peer.receive_wave_spin_effect(WaveSpinEffect::decode_body(&msg.body)?)?);
                    }
                    CREATE_PASSIVE_OBJECT => assert!(peer.receive_mastery_object(&msg.body, 1, now)?),
                    _ => {}
                }
            }
            if matches!(p.wave_hold(FOE), Some(Some([_, _, 80])))
                && p.objects.instances.iter().any(|o| o.definition.index == 20038)
            {
                break;
            }
        }
        assert_eq!(p.wave_hold(FOE).flatten().map(|v| v[2]), Some(80));
        assert_eq!(p.wave_hold(FOE), peer.wave_hold(FOE));
        assert!(p.objects.instances.iter().any(|o| o.definition.index == 20038));
        let r = &mut p.runtime;
        let hp = r.hp.value;
        r.apply_hit_damage(&normal, 1)?;
        r.receive_hit_reaction(&normal, defense, Direction::Left, 0, false)?;
        assert_eq!(r.hp.value, hp - 1);
        assert!(r.queue.pending.is_none());
        let mut breaker = normal.clone();
        if fatal {
            r.apply_hit_damage(&breaker, r.hp.value)?;
            assert!(r.hp.dead);
        } else {
            breaker.ignore_super_armor = 1;
        }
        r.receive_hit_reaction(&breaker, defense, Direction::Left, 0, false)?;
        let interrupt = r.queue.pending.clone().context("missing hit reaction")?;
        assert!(matches!(interrupt.state, Action::Damage | Action::Knockback));
        let mut out = vec![];
        p.apply_notifications(Some(&mut out))?;
        let msg = out.iter().find(|m| m.opcode == SET_STATE).context("missing interrupt packet")?;
        let packet = SetStatePacket::decode_body(&msg.body)?;
        assert_eq!(i32::from(packet.state), interrupt.state.native_code());
        enter(&mut peer, interrupt.state, &packet.arguments)?;
        for side in [&p, &peer] {
            assert!(side.wave_hold(FOE).is_none() && side.wave_visuals().next().is_none());
            assert!(side.objects.instances.iter().all(|o| o.definition.index != 20038 || o.dead));
            assert!(!side.runtime.skill_effects.ungrabbable);
            assert_eq!(side.runtime.resources.motions.object_damage_type(), None);
        }
    }
    Ok(())
}

/// 79F0C1 首轮只建立基准，跨过两个周期也只在当前帧发一次，并从当前帧开始下一轮。
#[test]
fn swordman_wave_spin_timer() -> Result<()> {
    let pvf = crate::test_archive()?;
    for late in [false, true] {
        let mut p = setup(&pvf, 74, 3, false, true)?;
        let mut input = crate::input::BindingInputContext::default();
        let mut speeds = Vec::new();
        let mut start = None;
        for now in (10..=5000).step_by(10) {
            let spinning = p.runtime.casting.is_some_and(|c| {
                c.phase == crate::character::state::CastingPhase::Casting
            });
            if spinning {
                let elapsed = now - *start.get_or_insert(now);
                if late && (260..900).contains(&elapsed) {
                    continue;
                }
                if elapsed > 1200 {
                    break;
                }
            }
            for msg in step(&mut p, &mut input, now)? {
                if msg.opcode == CHANGE_SKILL_EFFECT && msg.body.get(4) == Some(&74)
                    && let dnf_protocol::peer::WaveSpinChange::Speed(rate) = WaveSpinEffect::decode_body(&msg.body)?.effect
                {
                    assert_eq!(rate, 1.);
                    speeds.push(now - start.context("出手前收到调速通知")?);
                }
            }
        }
        let expected = if late { vec![250, 900, 1150] } else { vec![250, 500, 750, 1000] };
        assert_eq!(speeds, expected);
    }
    Ok(())
}
