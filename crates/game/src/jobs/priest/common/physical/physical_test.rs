//! 同版真实 SKL、CHR、ANI、OBJ，经过控制角色和接收角色的状态入口。
use super::*;
use crate::{character::StateRequest, input::BindingInputContext, jobs::player::PlayerCharacter};

const OWNER: [u16; 2] = [0x111, 10000];

/// 只使用正在交付的完整原包。
fn archive() -> Result<Archive> {
    crate::test_archive()
}

/// 同一动作可分别经本机输入或对等状态通知进入。
fn actor(a: &Archive, skills: &[[u8; 2]], peer: bool, grow: u8) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 4, [300., 300., 0.], 0, 0, 60, grow)?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !peer;
    p.objects.install_scene(OWNER, peer, [].into());
    p.install_skills(a, skills)?;
    p.runtime.resources.facing = Direction::Right;
    tick(&mut p, 0)?;
    Ok(p)
}

/// 正常帧收取本机提交的状态。
fn tick(p: &mut PlayerCharacter, now: i32) -> Result<()> {
    p.update(now, &Default::default(), None)?;
    p.apply_local_notifications()?;
    Ok(())
}

/// 收取职业原状态，阶段转移和前一状态校验仍走 PlayerCharacter。
fn state(p: &mut PlayerCharacter, state: Action, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 普攻、技能快捷格通过公共逻辑键的按下沿触发。
fn press(
    p: &mut PlayerCharacter,
    keys: &mut BindingInputContext,
    now: i32,
    x: bool,
    shortcut: bool,
) -> Result<()> {
    let b = &mut p.skill_environment.bindings;
    keys.primary.set_key(b.keys[&5].key, x);
    keys.primary.set_key(b.shortcuts[0], shortcut);
    let held = b.sample(keys, &mut p.runtime, true);
    p.update(now, &held, None)?;
    p.apply_local_notifications()?;
    Ok(())
}

/// 1/6、8/9、11/12、61/62 的允许表必须同时检查主动和对应强制，空手插地只限制用武器的动作。
#[test]
fn cancel_from_normal_attack() -> Result<()> {
    let a = archive()?;
    for (id, passive, grow, next) in [
        (1, 6, 0, State::AntiairUpper),
        (8, 9, 0, State::Smasher),
        (11, 12, 3, State::QuakeArea),
        (61, 62, 2, State::LuckyStraight),
    ] {
        for (learn, placed) in [(false, false), (true, false), (true, true)] {
            let mut skills = vec![[id, 5]];
            if learn {
                skills.push([passive, 1]);
            }
            let mut p = actor(&a, &skills, false, grow)?;
            p.runtime.resources.motions.setCarryWeapon(!placed);
            p.runtime.skill_input.entries[0] = Some(i32::from(id));
            let mut keys = BindingInputContext::default();
            press(&mut p, &mut keys, 1, true, false)?;
            press(&mut p, &mut keys, 11, false, false)?;
            assert_eq!(p.runtime.action.state, Action::NormalAttack);
            press(&mut p, &mut keys, 21, false, true)?;
            let allowed = learn && !(placed && matches!(id, 1 | 11));
            let expected = if allowed {
                Action::for_job(next)
            } else {
                Action::NormalAttack
            };
            assert_eq!(
                p.runtime.action.state, expected,
                "{id} learned {learn} placed {placed}"
            );
        }
    }
    Ok(())
}

/// 空斩打在第 3 帧按实装武器缩放两张图层，改装后下次动作即生效。
#[test]
fn antiair_weapon_change_and_armor() -> Result<()> {
    let a = archive()?;
    let (_, chr) = dnf_pvf::character::Document::for_job(&a, 4)?;
    let mut p = actor(&a, &[[1, 4], [6, 1]], false, 0)?;
    for (i, scale) in [0.84, 0.74, 0.85, 0.89, 0.86].into_iter().enumerate() {
        p.change_weapon(&a, &chr, i)?;
        state(&mut p, Action::for_job(State::AntiairUpper), &[])?;
        let r = &p.runtime;
        let attack = &r.resources.motions.attack;
        assert_eq!(attack.hit_wav, r.resources.weapon_sound(1));
        assert_eq!(attack.lift_up, r.skills.skills[&1].level_data(1, 4, None));
        assert_eq!(r.resources.motions.damage_type(), 1);
        let now = r.resources.now_ms;
        let delay = r.resources.motions.getCurrentAnimation().unwrap().1.GetFrameStartTime(3);
        tick(&mut p, now + delay + 1)?;
        let layers: Vec<_> = p
            .effects
            .animations
            .iter()
            .filter(|e| e.attached && e.path.contains("antiairupper/"))
            .collect();
        assert_eq!(layers.len(), 2, "weapon {i}");
        assert!(layers.iter().all(|e| e.scale == scale));
        state(&mut p, Action::Standing, &[])?;
        assert!(
            !p.effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.contains("antiairupper/"))
        );
    }
    Ok(())
}

/// 从 CHR 引用的真实武器 ANI 中获取落凤锤第 4 帧最低攻击点，不把武器类别当作像素表。
fn install_quake_weapon(a: &Archive, p: &mut PlayerCharacter, kind: usize) -> Result<i32> {
    let (_, chr) = dnf_pvf::character::Document::for_job(a, 4)?;
    let names = ["cross", "rosary", "totem", "scythe", "axe"];
    let mut layers = vec![];
    let mut z = -200;
    if let Some(name) = names.get(kind) {
        p.change_weapon(a, &chr, kind)?;
        let path = format!("equipment/character/priest/weapon/{name}/{name}c/quakearea.ani");
        let clip = AnimationClip::from_animation(&Animation::parse(&a.read(&path)?)?)?;
        z = clip.frames[4]
            .attack_boxes
            .iter()
            .fold(z, |z, b| z.max(-b[2]));
        assert_ne!(z, -200);
        layers.push(Arc::new(clip));
    }
    p.runtime.resources.motions.install_weapon_bodies(
        BodyMotion {
            action: ActionMotion::Extra,
            index: 11,
        },
        layers,
    )?;
    Ok(z)
}

/// 五把武器和无图层、左右方向、不同等级、着地前后附层、实际 15h、重发与假席位。
#[test]
fn quake_landing_and_wave_peer() -> Result<()> {
    let a = archive()?;
    for kind in 0..=5 {
        let skills = [[11, kind as u8 + 1]];
        let mut local = actor(&a, &skills, false, 0)?;
        let mut peer = actor(&a, &skills, true, 0)?;
        let z = install_quake_weapon(&a, &mut local, kind)?;
        let right = kind % 2 == 0;
        for p in [&mut local, &mut peer] {
            p.runtime.resources.facing = if right {
                Direction::Right
            } else {
                Direction::Left
            };
            state(p, Action::for_job(State::QuakeArea), &[])?;
        }
        let mut seen = false;
        for now in (10..=2000).step_by(10) {
            tick(&mut local, now)?;
            tick(&mut peer, now)?;
            if let Some(layer) = local
                .effects
                .animations
                .iter()
                .find(|e| e.path == FX[0] && e.attached)
            {
                assert_eq!(layer.offset, [0, z]);
                seen = true;
            }
            if !local.objects.instances.is_empty() {
                break;
            }
        }
        assert!(seen, "missing weapon layer {kind}");
        assert_eq!(local.objects.instances.len(), 1);
        let now = local.runtime.resources.now_ms;
        assert!(peer.objects.instances.is_empty());
        let mut msgs = vec![];
        local.objects.publish_creations(1, &mut msgs)?;
        local.objects.publish_creations(1, &mut msgs)?;
        assert_eq!(msgs.len(), 1);
        let packet = StationaryObjectPacket::<2>::decode_body(&msgs[0].body)?;
        assert_eq!(packet.index, WAVE);
        assert_eq!(
            packet.position[0] as i32,
            local.runtime.position()[0] + if right { 38 } else { -38 }
        );
        assert!(!peer.receive_skill_object(packet.clone(), 2, now)?);
        let mut bad = packet.clone();
        bad.data[0] ^= 1;
        assert!(!peer.receive_skill_object(bad, 1, now)?);
        bad = packet.clone();
        bad.parameter += 1;
        assert!(!peer.receive_skill_object(bad, 1, now)?);
        bad = packet.clone();
        bad.owner = None;
        assert!(!peer.receive_skill_object(bad, 1, now)?);
        assert!(peer.receive_skill_object(packet.clone(), 1, now)?);
        assert!(!peer.receive_skill_object(packet.clone(), 1, now)?);
        bad = packet;
        bad.identity[1] += 1;
        assert!(!peer.receive_skill_object(bad, 1, now)?);
        let mut echo = vec![];
        peer.objects.publish_creations(1, &mut echo)?;
        assert!(echo.is_empty());
        for p in [&mut local, &mut peer] {
            let s = &p.runtime.skills.skills[&QUAKE];
            let o = &p.objects.instances[0];
            assert_eq!(o.position()[2], 0);
            assert_eq!(
                o.attack.as_ref().unwrap().damage,
                s.fixed_damage(1, None) as f32
            );
            assert!(
                (o.body_scale() - s.level_data(2, s.level, None) as f32 / 280.).abs() < 0.00001
            );
            assert_eq!(o.animation.as_ref().unwrap().flip_type, Some(3));
            assert_eq!(o.attached.len(), 2);
            assert!(o.attached.iter().all(|e| e.layer == -2 && e.scale == 1.));
            assert!(
                p.effects
                    .animations
                    .iter()
                    .any(|e| e.path == FX[1] && e.attached)
            );
            let protection = s.static_data(3, None);
            state(p, Action::Standing, &[])?;
            assert!(!p.runtime.damage_box_enabled);
            tick(p, now + protection)?;
            assert!(p.runtime.damage_box_enabled);
        }
    }
    Ok(())
}

/// 前冲第 4 帧切换速度，第 5 帧换 ATK，达到原 SD 门槛后才能进入勾拳。拳气不替换动作时长。
#[test]
fn dash_upper_extended_and_reset() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, &[[63, 4]], false, 2)?;
    let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/priest.sd")?)?;
    for extended in [false, true, false] {
        let mut skills = vec![[63, 4]];
        if extended {
            skills.push([29, 1]);
        }
        p.install_skills(&a, &skills)?;
        p.runtime.skill_input.entries[0] = Some(63);
        state(&mut p, Action::DashAttack, &[])?;
        let mut keys = BindingInputContext::default();
        let begin = p.runtime.resources.now_ms;
        let threshold = sd.int("sp start frame index")?;
        let orig = PunchFrames::load(
            &a,
            p.runtime.resources.motions.getCurrentAnimation().unwrap().0,
            "dashattack",
        )?;
        let dash = p.runtime.resources.motions.getCurrentAnimation().unwrap().1;
        for (i, frame) in dash.clip.frames.iter().enumerate() {
            assert_eq!(frame.delay_ms, orig.frames[0].frames[i].delay_ms);
            assert_eq!(
                frame.attack_boxes,
                orig.frames[usize::from(extended)].frames[i].attack_boxes
            );
        }
        for now in (begin + 5..begin + 1500).step_by(5) {
            let frame = p.runtime.resources.motions.motion_snapshot().unwrap().frame;
            let open = frame >= threshold;
            press(&mut p, &mut keys, now, open && extended, open && !extended)?;
            if open {
                break;
            }
        }
        let upper = &p.runtime.skills.skills[&UPPER];
        assert_eq!(
            p.runtime.action.state,
            Action::for_job(State::SecondUpper),
            "extended {extended} begin {begin} level {} enabled {} frame {:?} cooldown_end {}",
            upper.level,
            upper.enabled_for_state,
            p.runtime
                .resources
                .motions
                .motion_snapshot()
                .map(|m| m.frame),
            upper.cool_time_end_ms
        );
        assert_eq!(
            p.runtime.resources.motions.frame_damage_type(),
            i16::from(extended)
        );
        assert_eq!(
            p.runtime.resources.motions.attack.lift_up,
            p.runtime.skills.skills[&UPPER].level_data(1, 4, None)
        );
        assert!(
            p.effects
                .animations
                .iter()
                .any(|e| e.path == FX[3] && e.attached)
        );
        state(&mut p, Action::Standing, &[])?;
        // 洗点和重装技能表保留冷却。下轮按本次真正的技能冷却截止时间推进。
        let next = (p.runtime.resources.now_ms + 10)
            .max(p.runtime.skills.skills[&UPPER].cool_time_end_ms + 1);
        press(&mut p, &mut keys, next, false, false)?;
    }
    Ok(())
}

/// 每轮只清一次命中历史，末轮重查技能表的攻击、暴击和浮空力。
#[test]
fn straight_last_hit() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, &[[61, 7]], false, 0)?;
    state(&mut p, Action::for_job(State::LuckyStraight), &[])?;
    // 对已安装的攻击副本增加一项可辨认的暴击修正，验证末击沿用原值。
    p.runtime.resources.motions.attack.critical_hit += 7.;
    let base_critical = p.runtime.resources.motions.attack.critical_hit;
    let mut hits = 1;
    let mut glove = false;
    let key = 100;
    p.runtime.resources.motions.hit_history.objects.insert(key);
    for now in (5..1200).step_by(5) {
        tick(&mut p, now)?;
        let r = &mut p.runtime;
        if r.action.state == Action::Standing {
            break;
        }
        if p.effects
            .animations
            .iter()
            .any(|e| e.path == FX[2] && e.attached)
        {
            glove = true;
        }
        if r.resources.motions.hit_history.objects.insert(key) {
            hits += 1;
        }
        let s = &r.skills.skills[&STRAIGHT];
        let last = hits == s.level_data(2, s.level, None);
        let attack = &r.resources.motions.attack;
        assert_eq!(
            attack.damage_bonus,
            s.attack_percent(i32::from(last), None) - 100
        );
        if last {
            assert_eq!(
                attack.critical_hit,
                base_critical + s.level_data(3, s.level, None) as f32 * 0.1
            );
            assert_eq!(attack.lift_up, s.static_data(3, None));
            assert_eq!(attack.push_aside, s.static_data(2, None));
        }
    }
    assert!(glove);
    assert_eq!(
        hits,
        p.runtime.skills.skills[&STRAIGHT].level_data(2, 7, None)
    );
    assert_eq!(p.runtime.action.state, Action::Standing);
    Ok(())
}

/// 独立卸下虎袭，空斩打和落凤锤仍需武器，勾拳追击仍需前冲。直拳冲击过房仍复位。
#[test]
fn phase10_priest_physical_without_smasher() -> Result<()> {
    let a = archive()?;
    for peer in [false, true] {
        let mut p = actor(&a, &[[1, 1], [11, 1], [61, 1], [63, 1]], peer, 2)?;
        p.priest_actions.smasher = None;
        assert!(p.priest_actions.physical.is_some());
        p.runtime.resources.motions.setCarryWeapon(false);
        for action in [State::AntiairUpper, State::QuakeArea, State::SecondUpper] {
            assert!(state(&mut p, Action::for_job(action), &[]).is_err());
            assert_eq!(p.runtime.action.state, Action::Standing);
        }
        let straight = Action::for_job(State::LuckyStraight);
        state(&mut p, straight, &[])?;
        assert_eq!(p.runtime.action.state, straight);
        p.leave_room_objects(1)?;
        assert_eq!(p.runtime.action.state, Action::Standing);
        assert!(p.runtime.pending_request().is_none());
    }
    Ok(())
}
