//! 真实 CHR 和 SKL 运行踏射。只在明确注明的地方注入首次接触，后续时钟和对象均由职业入口推进。
use super::*;
use crate::{
    action::Key, collision::CollisionBox, input::BindingInputContext, jobs::player::PlayerCharacter, world::CNRDMap,
};

const TARGET: [u16; 2] = [0x211, 7];
const KEY: u32 = 0x2110007;

mod cancel;
mod spriggan;

/// 通过角色换武器、快捷栏、原动作和发射器逐一核对五种枪。给非手炮也设置相同精通以检出误乘。
#[test]
fn gunner_punisher_five_weapons() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let (_, chr) = dnf_pvf::character::Document::for_job(&a, 2)?;
    for (kind, draw, index, name) in [
        (0, 1050, 22001, "revolver"),
        (1, 1120, 22004, "automatic"),
        (2, 970, 22007, "musket"),
        (3, 880, 22010, "handcannon"),
        (4, 1025, 22013, "bowgun"),
    ] {
        let mut p = actor(&a)?;
        p.change_weapon(&a, &chr, kind)?;
        p.runtime.resources.attributes.attack_speed = 1000;
        p.runtime.resources.weapon_mastery.draw_rate = Some(1.25);
        start(&mut p, true)?;
        assert_eq!(
            p.runtime.movement.animation_rate,
            if kind == 3 { draw * 5 / 4 } else { draw },
            "{name}"
        );
        let mut shots = 0;
        let mut grounded = false;
        let flash = format!("/tread{name}.ani");
        for now in (11..4001).step_by(10) {
            step(&mut p, now, false)?;
            if let Some([_, _, z]) = p.grab_position(TARGET, [0; 3], 0) {
                let frame = p.grab_frame().unwrap();
                assert!(!frame.accepts_ground_contact(-2.));
                if z < 0 {
                    assert_eq!(z, -1);
                    assert!(frame.accepts_ground_contact(z as f32));
                    grounded = true;
                }
            }
            for o in &mut p.objects.instances {
                if o.take_creation(0x111).is_none() {
                    continue;
                }
                assert_eq!(o.definition.index, index, "{name}");
                assert_eq!(o.piercing_power, Some(1000));
                assert!(o.animation.is_none() && o.collision.is_none());
                assert!(
                    p.effects
                        .following
                        .iter()
                        .any(|e| e.variation == [0, 4] && e.path.ends_with(&flash)),
                    "{name}"
                );
                o.finish_move_collision()?;
                assert!(!o.dead);
                assert!(o.take_native_contact_for(Key::Monster(TARGET)).is_some());
                o.finish_native_contact_attempt()?;
                assert!(o.dead);
                shots += 1;
            }
        }
        assert!(grounded, "{name}");
        assert_eq!(
            shots,
            p.runtime.skills.skills[&ID].static_data(0, None),
            "{name}"
        );
        assert!(p.objects.instances.is_empty() && p.effects.following.is_empty());
    }
    Ok(())
}

/// 浮空弹在拔枪后选择方向。手炮没有弹体附层，弩箭依方向移位，脱手后切换枪械不改写旧对象。
#[test]
fn gunner_lift_shot_five_weapons() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let (_, chr) = dnf_pvf::character::Document::for_job(&a, 2)?;
    for (kind, index, power) in [
        (0, 22001, 25),
        (1, 22004, 25),
        (2, 22007, 50),
        (3, 22010, 1000),
        (4, 22013, 15),
    ] {
        for down in [0, 1] {
            let mut p = actor(&a)?;
            p.change_weapon(&a, &chr, kind)?;
            p.install_skills(&a, &[[47, 5]])?;
            p.runtime.skill_input.entries[0] = Some(47);
            step(&mut p, 1, true)?;
            assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
            p.receive_state(&StateRequest {
                state: CharacterState::NormalAttack,
                arguments: vec![1, down],
                priority: 0,
                sent: true,
            })?;
            for now in (11..1001).step_by(10) {
                step(&mut p, now, false)?;
                if !p.objects.instances.is_empty() {
                    break;
                }
            }
            assert_eq!(p.objects.instances.len(), 1, "{kind}/{down}");
            p.change_weapon(&a, &chr, (kind + 1) % 5)?;
            let o = &p.objects.instances[0];
            assert_eq!(o.definition.index, index + down as u32);
            assert_eq!(o.piercing_power, Some(power));
            assert_eq!(o.collision.is_some(), kind < 3);
            assert_eq!(o.attack.as_ref().unwrap().damage_reaction, 2);
            let offset = o
                .attached
                .iter()
                .find(|e| e.path.ends_with("/liftshot.ani"))
                .map(|e| e.offset);
            assert_eq!(
                offset,
                match kind {
                    3 => None,
                    4 => Some([-15, -8 * down]),
                    _ => Some([0, 0]),
                },
                "{kind}/{down}"
            );
        }
    }
    Ok(())
}

/// 三种踢技与起身回旋不从武器射击表发弹。逐次换枪后通过真实按键检查职业状态和结束。
#[test]
fn gunner_common_melee_weapons() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let (_, chr) = dnf_pvf::character::Document::for_job(&a, 2)?;
    for kind in 0..5 {
        let mut p = actor(&a)?;
        p.change_weapon(&a, &chr, kind)?;
        p.install_skills(&a, &[[3, 5], [4, 5], [7, 5], [8, 1]])?;
        let mut now = 1;
        for (id, state) in [
            (3, GunnerState::Windmill),
            (4, GunnerState::AerialKnee),
            (7, GunnerState::FastKnee),
        ] {
            p.runtime.skill_input.entries[0] = Some(id);
            step(&mut p, now, true)?;
            assert_eq!(
                p.runtime.action.state.job::<GunnerState>(),
                Some(state),
                "{kind}/{id}"
            );
            let start = now;
            while now - start < 3000 && p.runtime.action.state != CharacterState::Standing {
                now += 20;
                step(&mut p, now, false)?;
                assert!(p.objects.instances.is_empty());
            }
            assert_eq!(
                p.runtime.action.state,
                CharacterState::Standing,
                "{kind}/{id}"
            );
            now += 20;
        }
        // 等待上一轮回旋冷却，倒地恢复段按下回旋快捷键。
        now += 10000;
        step(&mut p, now, false)?;
        p.receive_state(&StateRequest {
            state: CharacterState::Damage,
            arguments: vec![4, 2, 0, 0, 0],
            priority: 0,
            sent: false,
        })?;
        p.runtime.skill_input.entries[0] = Some(3);
        for t in (now + 1..=now + 1000).step_by(10) {
            step(&mut p, t, false)?;
            if p.runtime.action.state != CharacterState::Damage {
                break;
            }
            if p.runtime.skills.skills[&3].enabled_for_state {
                step(&mut p, t, true)?;
                break;
            }
        }
        assert_eq!(
            p.runtime.action.state.job::<GunnerState>(),
            Some(GunnerState::Windmill),
            "{kind}"
        );
    }
    Ok(())
}

/// 未转职列全部同时安装，逐项核对七种普通攻击取消及没有相应通用强制技能的分支。
#[test]
fn gunner_common_availability() -> Result<()> {
    use crate::character::skill_availability::SkillAvailabilityContext;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let active = [3, 4, 6, 7, 12, 13, 14, 27, 30, 33, 37, 47, 56];
    let cancel = [
        (3, 86),
        (4, 84),
        (6, 19),
        (7, 18),
        (12, 16),
        (14, 25),
        (47, 85),
    ];
    for learned in [false, true] {
        let mut p = PlayerCharacter::load_job(&a, 2, [300., 300., 0.], 0, 0, 60, 0)?;
        let mut rows = active.map(|i| [i, 1]).to_vec();
        rows.push([8, 1]);
        if learned {
            rows.extend(cancel.map(|(_, id)| [id, 1]));
        }
        p.install_skills(&a, &rows)?;
        p.update(0, &Default::default(), None)?;
        let r = &mut p.runtime;
        let entries = active.map(|n| Some(i32::from(n)));
        for state in [
            CharacterState::Standing,
            CharacterState::NormalAttack,
            CharacterState::Jump,
            CharacterState::Running,
        ] {
            let mut availability = r.availability_state();
            availability.state = state;
            availability.refresh(
                &super::super::CNGunner,
                &mut SkillAvailabilityContext {
                    skills: &mut r.skills,
                    entries: &entries,
                    checker: &mut r.checker,
                    bindings: &mut r.bindings,
                    modifier: Some(&mut p.skill_environment.modifier),
                },
            )?;
            for skill in active {
                let enabled = matches!(state, CharacterState::Standing | CharacterState::Running)
                    || state == CharacterState::NormalAttack
                        && learned
                        && cancel.iter().any(|&(n, _)| n == skill);
                assert_eq!(
                    r.skills.skills[&i32::from(skill)].enabled_for_state,
                    enabled,
                    "{skill} {state:?} learned={learned}"
                );
            }
        }
    }
    Ok(())
}

/// 05 确认之前不接受射击，远端只接收控制席已发出的子弹和目标，一次 17 回收该物件。
#[test]
fn gunner_punisher_peer() -> Result<()> {
    use dnf_protocol::peer::{HitPacket, passive_network};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut local = actor(&a)?;
    let mut peer = actor(&a)?;
    peer.runtime.controlling = false;
    peer.objects.install_scene([0x111, 10000], true, [].into());
    let phase = |state, args| StateRequest {
        state: CharacterState::for_job(state),
        arguments: args,
        priority: 0,
        sent: true,
    };
    let shot = phase(GunnerState::TreadShoot, vec![1]);
    let grab = phase(GunnerState::TreadShoot, vec![0, KEY as i32]);
    assert!(peer.receive_state(&shot).is_err());
    peer.receive_state(&phase(GunnerState::TryTread, vec![]))?;
    assert!(peer.receive_state(&grab).is_err());
    assert!(peer.bind_peer_grab(TARGET, 22));
    peer.receive_state(&grab)?;
    assert!(peer.receive_state(&grab).is_err());
    start(&mut local, true)?;
    let mut count = 0;
    for now in (11..3501).step_by(10) {
        step(&mut local, now, false)?;
        for o in &mut local.objects.instances {
            let Some(packet) = o.take_creation(passive_network(1)) else {
                continue;
            };
            peer.receive_state(&shot)?;
            if count == 1 {
                // 接收席在 05 与 15 之间先失去受体，不能丢掉这一发或再接一次 05。
                peer.check_grab_target(&[]);
                assert_eq!(peer.grab_target(), None);
                assert!(peer.receive_state(&shot).is_err());
            }
            let id = packet.identity;
            peer.receive_passive(packet.clone())?;
            assert!(peer.receive_passive(packet).is_err());
            let copy = peer.objects.instances.last_mut().unwrap();
            assert!(!copy.pending_single_contact(TARGET));
            assert_eq!(copy.network_identity(), Some(id));
            let (bounds, _) = o.take_native_contact_for(Key::Monster(TARGET)).unwrap();
            let (x, rest) = crate::combat::hit_dispatch::quantize_hit_contact(bounds);
            let mut hit = HitPacket {
                attacker: id,
                target: [0x211, 8],
                contact_x_bits: x,
                contact_remaining: rest,
                stuck: false,
                random_seed: 0,
            };
            assert!(!copy.accept_single_contact(&hit));
            hit.target = TARGET;
            assert!(copy.accept_single_contact(&hit));
            assert!(!copy.accept_single_contact(&hit));
            o.finish_native_contact_attempt()?;
            peer.objects.receive_destroy(id)?;
            peer.objects.advance(now, peer.runtime.position(), true)?;
            assert!(peer.objects.instances.is_empty());
            count += 1;
        }
    }
    assert_eq!(count, 5);
    assert!(peer.receive_state(&shot).is_err());
    Ok(())
}

/// 使用实际学习表注册职业允许表、技能指令以及快捷栏。
fn actor(a: &Archive) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 2, [300., 300., 0.], 0, 0, 60, 1)?;
    p.runtime.network_identity = Some([0x111, 10000]);
    p.objects.install_scene([0x111, 10000], false, [].into());
    p.install_skills(a, &[[4, 5], [6, 5], [19, 1]])?;
    p.runtime.skill_input.entries[0] = Some(ID);
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 每次只取当前时刻输入，状态通过公共通知接收，物件由同一时钟回收。
fn step(p: &mut PlayerCharacter, t: i32, down: bool) -> Result<()> {
    let mut keys = BindingInputContext::default();
    keys.primary
        .set_key(p.skill_environment.bindings.shortcuts[0], down);
    let held = p
        .skill_environment
        .bindings
        .sample(&mut keys, &mut p.runtime, true);
    p.update(t, &held, None)?;
    p.apply_local_notifications()
}

/// 受击确认之前不得进入状态 22，只有第一次成功接触才可确定受体。
fn start(p: &mut PlayerCharacter, confirm: bool) -> Result<()> {
    let mp = p.usage.mp.value;
    step(p, 1, true)?;
    assert_eq!(
        p.runtime.action.state.job::<GunnerState>(),
        Some(GunnerState::TryTread)
    );
    assert!(p.usage.mp.value < mp);
    assert!(p.grab_target().is_none());
    if confirm {
        p.grab_contact(TARGET, CollisionBox::from_bounds([1; 6]));
        p.grab_contact([0x211, 8], CollisionBox::from_bounds([1; 6]));
        let pending = p.runtime.pending_request().unwrap();
        assert_eq!(pending.arguments, [0, KEY as i32]);
        assert_eq!(pending.priority, 4);
        p.apply_local_notifications()?;
        assert_eq!(p.grab_target(), Some(KEY));
        // 5D4F72 在 CNTrodden 更新时分流。怪物受体和角色受体共用同一开关。
        assert_eq!(p.tread_step_sounds(), p.skill_environment.job == 2);
    }
    Ok(())
}

/// 直接接触不会同时走普通判交，冲击波单独存在并排除被踩者。另测未提交受击的回收分支。
#[test]
fn gunner_punisher_lifecycle() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for (confirm, consume) in [(false, false), (true, true), (true, false)] {
        let mut p = actor(&a)?;
        start(&mut p, confirm)?;
        let mut bullets = 0;
        let mut shock = None;
        let mut elapsed = None;
        for now in (11..5001).step_by(10) {
            step(&mut p, now, false)?;
            for o in &mut p.objects.instances {
                if o.definition.index == u32::from(SHOCK) {
                    assert!(o.excludes_target(TARGET));
                    assert!(!o.excludes_target([0x211, 8]));
                    assert_eq!(*shock.get_or_insert((o.id, now)), (o.id, o.motion.spawn.at));
                    continue;
                }
                if o.take_creation(0x111).is_none() {
                    continue;
                }
                bullets += 1;
                assert!(o.animation.is_none() && o.attack_boxes().is_empty());
                assert!(o.has_native_contact_for(Key::Monster(TARGET)));
                assert!(!o.accepts_native_contact(Key::Monster([0x211, 8])));
                if consume {
                    let (contact, flags) = o.take_native_contact_for(Key::Monster(TARGET)).unwrap();
                    assert_eq!(flags, [1, 1]);
                    assert_eq!(contact.origin[2], 16.);
                    assert!(o.take_native_contact_for(Key::Monster(TARGET)).is_none());
                    o.finish_native_contact_attempt()?;
                    assert!(o.dead);
                }
            }
            if let Some((id, born)) = shock
                && !crate::global::object::IsExistObject(&p.objects, id)
            {
                elapsed.get_or_insert(now - born);
            }
        }
        assert_eq!(elapsed, confirm.then_some(300));
        assert_eq!(
            bullets,
            if confirm {
                p.runtime.skills.skills[&ID].static_data(0, None)
            } else {
                0
            }
        );
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(p.objects.instances.is_empty());
        assert!(p.grab_target().is_none());
        assert!(
            !p.effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.contains("tread"))
        );
    }
    Ok(())
}

/// 控制端先绑定角色，目标死亡、角色打断及换房均不能遗留受体或继续发射。
#[test]
fn gunner_punisher_release() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let map = CNRDMap {
        tiles: vec![vec![[0; 14]; 80]; 30],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    for mode in 0..5 {
        let mut p = actor(&a)?;
        let mut foe = actor(&a)?;
        foe.runtime.network_identity = Some(TARGET);
        start(&mut p, true)?;
        p.sync_target(&mut foe, KEY, &map)?;
        assert_eq!(foe.runtime.action.state, CharacterState::Down);
        assert_eq!(foe.runtime.position(), point(&p.runtime, 0));
        match mode {
            0 => foe.runtime.hp.dead = true,
            1 => p.receive_state(&StateRequest {
                state: CharacterState::Standing,
                arguments: vec![],
                priority: 1,
                sent: true,
            })?,
            2 => p.leave_room_objects(1)?,
            _ => p.check_grab_target(&[]),
        }
        if mode == 4 {
            // 场景已经移除旧角色，此后没有旧角色的同步回调。下一次踏射仍须绑定新角色。
            for now in (11..2501).step_by(10) {
                step(&mut p, now, false)?;
            }
            step(&mut p, 10_000, false)?;
            step(&mut p, 20_000, true)?;
            let mut next = actor(&a)?;
            let id = [0x211, 8];
            next.runtime.network_identity = Some(id);
            p.grab_contact(id, CollisionBox::from_bounds([1; 6]));
            p.apply_local_notifications()?;
            assert_eq!(p.grab_target(), Some(KEY + 1));
            p.sync_target(&mut next, KEY + 1, &map)?;
            assert_eq!(next.runtime.action.state, CharacterState::Down);
            continue;
        }
        p.sync_target(&mut foe, KEY, &map)?;
        assert_eq!(p.grab_target(), None);
        if mode != 2 {
            assert_ne!(foe.runtime.action.state, CharacterState::Down);
        }
        for now in (11..2501).step_by(10) {
            step(&mut p, now, false)?;
            assert!(p.objects.instances.is_empty());
        }
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}
