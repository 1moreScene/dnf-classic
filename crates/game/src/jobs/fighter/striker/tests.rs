//! 散打真实技能表、装备、05/15h 与控制端回归。
use super::*;
use crate::{
    character::{StateRequest, equipment::EquipmentRules},
    combat::{character_hit::HitCharacter, hit_receive::HitCallback},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::{
    peer::{CREATE_PASSIVE_OBJECT, DESTROY_OBJECT},
    player::EquippedItem,
};
use dnf_pvf::{character::Document, equipment::Catalog};

const OWNER: [u16; 2] = [0x111, 7];
const TARGET: [u16; 2] = [0x112, 8];

/// 从正式运行目录装入脚本。
fn archive() -> Result<Archive> {
    Ok(Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?)
}
/// 角色和接收端均有转职、资源、消耗品和相同网络身份。
fn actor(pvf: &Archive, remote: bool) -> Result<PlayerCharacter> {
    let mut a = PlayerCharacter::load_job(pvf, 1, [400., 230., 0.], 0, 0, 60, 2)?;
    a.install_skills(pvf, &[[1, 1], [4, 1], [19, 1], [34, 1]])?;
    a.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 50,
            ..Default::default()
        });
    a.runtime.network_identity = Some(OWNER);
    a.runtime.controlling = !remote;
    a.runtime.physics.locally_controlled = !remote;
    a.runtime.resources.facing = Direction::Right;
    a.objects.install_scene(OWNER, remote, [].into());
    a.update(0, &Default::default(), None)?;
    Ok(a)
}
/// 使用角色的正式 05 接收分派，保留离开回调。
fn enter(a: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    a.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: false,
    })?;
    Ok(())
}
/// 按角色实际绑定的快捷键，消费本机产生的技能和状态请求。
fn press(a: &mut PlayerCharacter, id: i32, now: i32) -> Result<()> {
    let slots = &mut a.runtime.skill_input.entries;
    let slot = slots
        .iter()
        .position(|s| *s == Some(id))
        .context("未登记技能")?;
    slots.swap(slot, 0);
    let mut keys = crate::input::BindingInputContext::default();
    keys.primary
        .set_key(a.skill_environment.bindings.shortcuts[0], true);
    let held = a
        .skill_environment
        .bindings
        .sample(&mut keys, &mut a.runtime, true);
    a.update(now, &held, None)?;
    a.apply_local_notifications()
}
/// 6DF460 取相交框中心。使用固定世界坐标，以便独立核对物件的偏移。
fn contact(
    a: &mut PlayerCharacter,
    stage: HitCallback,
    dx: i32,
    stuck: bool,
    controlled: bool,
) -> Result<()> {
    a.body_hit_callback(
        stage,
        TARGET,
        [400 + dx, 230, 0],
        CollisionBox::from_bounds([410, 225, 32, 30, 10, 8]),
        stuck,
        Some(TARGET[1]),
        controlled,
    )
}
/// 三个入口走真实按键与扣费，逐个检查主体、百分比、减速、接触和打断。
#[test]
fn fighter_striker_shortcuts() -> Result<()> {
    let pvf = archive()?;
    for (id, state, motion, bonus) in [
        (1, State::ShoulderCharge, 41, 330),
        (4, State::DamageLowKick, 1, 280),
        (19, State::ClosePunch, 15, 750),
    ] {
        let mut a = actor(&pvf, false)?;
        let mp = a.usage.mp.value;
        press(&mut a, id, 10)?;
        assert_eq!(a.runtime.action.state.job::<State>(), Some(state), "{id}");
        assert!(a.usage.mp.value < mp);
        assert!(a.runtime.skills.skills[&id].isInCoolTime(10));
        let m = &a.runtime.resources.motions;
        assert_eq!(m.getCurrentAnimation().unwrap().0.index, motion);
        assert_eq!(m.attack.damage_bonus, bonus);
        if id == 1 {
            for (d, expected) in [(0, 373), (25, 351), (50, 330), (100, 330)] {
                contact(&mut a, HitCallback::Attacker, d, false, true)?;
                assert_eq!(a.runtime.resources.motions.attack.damage_bonus, expected);
            }
        } else if id == 4 {
            let slow = &m.attack.active_status[0];
            assert_eq!(
                (slow.probability, slow.level, slow.duration),
                (50., 26, 10000)
            );
            assert_eq!(slow.parameters, [30, 10]);
            let n = a.objects.effects.len();
            contact(&mut a, HitCallback::Attacker, 0, true, true)?;
            assert_eq!(a.objects.effects.len(), n);
            contact(&mut a, HitCallback::Attacker, 0, false, true)?;
            assert_eq!(a.objects.effects.len(), n + 1);
            assert_eq!(a.objects.effects.last().unwrap().attached.len(), 1);
        } else {
            for (now, pause) in [(10, 500), (59, 451), (490, 50)] {
                a.runtime.resources.now_ms = now;
                contact(&mut a, HitCallback::AttackerBefore, 0, false, true)?;
                assert_eq!(a.runtime.resources.motions.attack.hit_integer, pause);
            }
        }
        enter(&mut a, CharacterState::Standing, &[])?;
        a.update(2000, &Default::default(), None)?;
        assert!(a.objects.effects.is_empty());
        assert!(!a.effects.animations.iter().any(|e| e.attached));
    }
    Ok(())
}

/// 受体控制端持有远程施放者，攻击者本机只接收该次 15h。检查重放、伪造参数及物件独立回收。
#[test]
fn fighter_striker_target_controller() -> Result<()> {
    let pvf = archive()?;
    let mut source = actor(&pvf, true)?;
    let mut peer = actor(&pvf, false)?;
    for a in [&mut source, &mut peer] {
        enter(a, CharacterState::for_job(State::ClosePunch), &[])?;
        let controller = !a.runtime.controlling;
        contact(a, HitCallback::Attacker, 20, true, controller)?;
        assert!(a.objects.instances.is_empty());
        for _ in 0..2 {
            contact(a, HitCallback::Attacker, 20, false, controller)?;
        }
        assert!(a.objects.instances.is_empty());
        assert_eq!(a.objects.effects.len(), 1);
        for (t, alpha) in [(0, 255), (499, 255), (500, 150), (549, 150)] {
            a.runtime.resources.now_ms = t;
            assert_eq!(
                a.body_contact_overlays().collect::<Vec<_>>(),
                [(TARGET, [200, 100, 0, alpha])]
            );
        }
        a.runtime.resources.now_ms = 550;
        assert!(a.body_contact_overlays().next().is_none());
    }
    let mut out = Vec::new();
    let mut allocator = ObjectWorld::default();
    for _ in 0..2 {
        source.objects.send_contact_children(
            TARGET[1],
            dnf_protocol::peer::passive_network(2),
            &mut allocator,
            550,
            &mut out,
        )?;
    }
    assert_eq!(source.objects.instances.len(), 1);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].opcode, CREATE_PASSIVE_OBJECT);
    let p = StationaryObjectPacket::<0>::decode_body(&out[0].body)?;
    assert_eq!(
        (p.owner, p.index, p.parameter, p.position),
        (Some(OWNER), 21009, 325, [425, 229, 35])
    );
    let mut forged = p.clone();
    forged.parameter += 1;
    assert!(!peer.objects.receive_body_contact(TARGET[1], &forged, 550)?);
    assert!(!peer.objects.receive_body_contact(OWNER[1], &p, 550)?);
    assert!(peer.objects.receive_body_contact(TARGET[1], &p, 550)?);
    assert!(!peer.objects.receive_body_contact(TARGET[1], &p, 550)?);
    for a in [&mut source, &mut peer] {
        assert_eq!(a.objects.instances.len(), 1);
        let o = &a.objects.instances[0];
        assert!(o.excludes_target(TARGET));
        assert!(!o.excludes_target([0x112, 9]));
        enter(a, CharacterState::Standing, &[])?;
        assert_eq!(a.objects.instances.len(), 1);
        a.update(2000, &Default::default(), None)?;
        assert!(a.objects.effects.is_empty());
    }
    assert!(peer.objects.instances.is_empty());
    let mut local = actor(&pvf, false)?;
    enter(&mut local, CharacterState::for_job(State::ClosePunch), &[])?;
    contact(&mut local, HitCallback::Attacker, 20, false, true)?;
    out.clear();
    local.objects.publish_creations(1, &mut out)?;
    assert_eq!(out.len(), 1);
    local.update(2000, &Default::default(), None)?;
    out.clear();
    local.objects.publish_removals(&mut out)?;
    assert_eq!(
        out.iter().map(|m| m.opcode).collect::<Vec<_>>(),
        [DESTROY_OBJECT]
    );
    peer.leave_room_objects(2000)?;
    peer.objects.reset_for_room();
    assert!(peer.objects.instances.is_empty());
    Ok(())
}

/// 6E0813 在 4FA3A0 之后仍可登记受体，64DEE0 绑定时复制全部直击目标且只生成一次。
#[test]
fn fighter_striker_multiple_direct_contacts() -> Result<()> {
    let pvf = archive()?;
    let mut local = actor(&pvf, false)?;
    let mut sender = actor(&pvf, true)?;
    let mut recipient = actor(&pvf, false)?;
    let other = [0x112, 9];
    let late = [0x112, 10];
    let hit = |a: &mut PlayerCharacter, id, controlled| {
        a.body_hit_callback(
            HitCallback::Attacker,
            id,
            [420, 232, 0],
            CollisionBox::from_bounds([415, 225, 32, 30, 10, 8]),
            false,
            Some(TARGET[1]),
            controlled,
        )
    };
    for (a, controlled) in [
        (&mut local, true),
        (&mut sender, true),
        (&mut recipient, false),
    ] {
        enter(a, CharacterState::for_job(State::ClosePunch), &[])?;
        contact(a, HitCallback::Attacker, 20, false, controlled)?;
        for _ in 0..2 {
            hit(a, other, controlled)?;
        }
        assert_eq!(
            a.body_contact_overlays().map(|x| x.0).collect::<Vec<_>>(),
            [TARGET, other]
        );
        assert_eq!(a.objects.effects.len(), 1);
    }
    let mut out = vec![];
    local.objects.publish_creations(1, &mut out)?;
    assert_eq!(out.len(), 1);
    out.clear();
    sender.objects.send_contact_children(
        TARGET[1],
        dnf_protocol::peer::passive_network(2),
        &mut ObjectWorld::default(),
        0,
        &mut out,
    )?;
    assert_eq!(out.len(), 1);
    let p = StationaryObjectPacket::<0>::decode_body(&out[0].body)?;
    assert_eq!(p.position, [425, 229, 35]);
    assert!(recipient.objects.receive_body_contact(TARGET[1], &p, 0)?);
    for (a, controlled) in [
        (&mut local, true),
        (&mut sender, true),
        (&mut recipient, false),
    ] {
        hit(a, late, controlled)?;
        assert_eq!(a.body_contact_overlays().count(), 3);
        enter(a, CharacterState::Standing, &[])?;
        assert_eq!(a.body_contact_overlays().count(), 0);
        assert_eq!(a.objects.instances.len(), 1);
        let o = &a.objects.instances[0];
        assert!(o.excludes_target(TARGET));
        assert!(o.excludes_target(other));
        assert!(!o.excludes_target(late));
    }
    Ok(())
}

/// 同时装入成长列可学的 37 项职业技能。4E24F0 的 56 优先于 172，5BE160 合计五槽再截断。
#[test]
fn fighter_striker_light_armor() -> Result<()> {
    let pvf = archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let mut a = actor(&pvf, false)?;
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../docs/pvf-script/evidence/striker.json"
    ))?;
    let learned: Vec<_> = fixture["skills"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| {
            matches!(
                r["group"].as_str(),
                Some("转职前" | "共享" | "散打" | "觉醒")
            )
        })
        .map(|r| [r["id"].as_u64().unwrap() as u8, 1])
        .collect();
    assert_eq!(learned.len(), 37);
    a.install_skills(&pvf, &learned)?;
    for [id, level] in learned {
        assert_eq!(
            a.runtime.skills.skills[&i32::from(id)].level,
            i32::from(level)
        );
    }
    let armor: Vec<_> = [10800, 14800, 12800, 18800, 16800]
        .into_iter()
        .enumerate()
        .map(|(i, id)| EquippedItem {
            slot: (11 + i) as u8,
            id,
            additional: 0,
            attribute: 0,
            durability: 1,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        })
        .collect();
    let mut eq = rules.collect(&pvf, &catalog, 1, &armor)?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&pvf.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for arena in [false, true] {
        let mut sample = |rows: &[[u8; 2]]| -> Result<_> {
            a.install_skills(&pvf, rows)?;
            if arena {
                a.install_pvp_skills(&pvf, &table, &[])?;
            }
            eq.refresh_mastery(&mut a)?;
            let mut stats = a.runtime.growth_attributes(&pvf, 60, 2)?;
            eq.apply(&mut stats)?;
            Ok((
                stats.integer("[physical attack]")?,
                stats.integer("[hit recovery]")?,
                stats.critical_hit,
            ))
        };
        let base = sample(&[])?;
        let common = sample(&[[172, 1]])?;
        let striker = sample(&[[56, 1]])?;
        assert_eq!(sample(&[[172, 1], [56, 1]])?, striker);
        assert_eq!(striker.0 - base.0, 42);
        assert_eq!(common.0 - base.0, 21);
        assert_eq!(striker.1 - base.1, if arena { 100 } else { 200 });
        assert_eq!(striker.2[0] - base.2[0], 5.);
        assert_eq!(striker.2[1], base.2[1]);
        assert_eq!(sample(&[])?, base);
    }
    Ok(())
}

/// 通过实际 EQU 判断拳套资格，并在同一角色反复换武器验证主体 ATK、攻击框、消耗和速率。
#[test]
fn fighter_striker_weapons() -> Result<()> {
    let pvf = archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let (_, doc) = Document::for_job(&pvf, 1)?;
    let mut a = actor(&pvf, false)?;
    let mut values = Vec::new();
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../docs/pvf-script/evidence/striker.json"
    ))?;
    for (id, kind) in [
        (0, 0),
        (29018, 0),
        (29320, 1),
        (29640, 2),
        (29938, 5),
        (30212, 3),
        (0, 0),
    ] {
        let worn = EquippedItem {
            slot: 9,
            id,
            additional: 0,
            attribute: 0,
            durability: 1,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        };
        if id != 0 {
            let equ = &catalog.0[&id];
            assert_eq!(equ.required_skill(), (kind == 3).then_some(34));
            for level in [None, Some(0), Some(1)] {
                assert_eq!(
                    crate::inventory::meets_equip_requirements(equ, 1, |i| {
                        assert_eq!(i, 34);
                        Ok(level)
                    })?,
                    kind != 3 || level == Some(1)
                );
            }
        }
        let mut eq = rules.collect(
            &pvf,
            &catalog,
            1,
            if id == 0 {
                &[]
            } else {
                std::slice::from_ref(&worn)
            },
        )?;
        // 6F0129 使用固定速率来源，换装当下只替换武器层，动作时钟和本次速率不重启。
        enter(&mut a, CharacterState::for_job(State::ClosePunch), &[])?;
        let now = a.runtime.resources.now_ms + 32;
        for at in [now - 16, now] {
            a.update(at, &Default::default(), None)?;
            a.apply_local_notifications()?;
        }
        let clock = a.runtime.resources.current_motion().unwrap().1;
        let progress = clock.frame_start_ms + clock.frame_elapsed_ms();
        assert!(progress > 0);
        let before = a.runtime.movement.animation_rate;
        let started = a.runtime.resources.state_started_ms;
        a.change_weapon(&pvf, &doc, eq.weapon_index()?)?;
        assert_eq!(a.getWeaponSubType(), kind);
        a.runtime.attributes = a.runtime.growth_attributes(&pvf, 60, 2)?;
        eq.install_modifiers(&mut a.skill_environment.modifier);
        a.install_skills_with_equipment(
            &pvf,
            &[[1, 1], [4, 1], [19, 1], [34, 1], [56, 1]],
            &eq.common.skills,
        )?;
        eq.install_motion_layers(&pvf, &catalog, &mut a.runtime.resources)?;
        eq.refresh_mastery(&mut a)?;
        eq.install_attacks(&mut a.runtime.resources);
        eq.apply(&mut a.runtime.attributes)?;
        a.on_attributes_changed(true, false)?;
        let speed = a.runtime.resources.attributes.attack_speed;
        assert_eq!(
            a.runtime.action.state.job::<State>(),
            Some(State::ClosePunch)
        );
        assert_eq!(a.runtime.resources.state_started_ms, started);
        let clock = a.runtime.resources.current_motion().unwrap().1;
        assert_eq!(
            clock.frame_start_ms + clock.frame_elapsed_ms(),
            progress,
            "装备 {id}"
        );
        assert_eq!(a.runtime.movement.animation_rate, before);
        let motion = a.runtime.resources.current_motion().unwrap().0;
        assert_eq!(
            a.runtime
                .resources
                .motions
                .weapon_attack_extent(motion, 1, false),
            if kind == 3 { 40 } else { 45 }
        );
        enter(&mut a, CharacterState::Standing, &[])?;
        // fighter.chr 的物理 MP/CD 和默认命中倍率。
        let (mp_factor, cd_factor, scale) = match kind {
            0 => (0.95_f32, 0.9_f32, 1.),
            1 => (1.2, 1.1, 1.4),
            2 => (1., 1., 1.),
            3 => (1.05, 0.9, 1.),
            5 => (0.95, 1., 1.07),
            _ => unreachable!(),
        };
        for (s, args, key, percent) in [
            (State::ShoulderCharge, &[][..], 41, 430),
            (State::DamageLowKick, &[4][..], 1, 380),
            (State::ClosePunch, &[][..], 15, 850),
        ] {
            enter(&mut a, CharacterState::for_job(s), args)?;
            let r = &a.runtime;
            let (motion, ani) = r.resources.current_motion().unwrap();
            assert_eq!(motion.index, key);
            assert!(ani.clip.frames.iter().any(|f| !f.attack_boxes.is_empty()));
            let original = fixture["weapons"]["samples"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["id"] == eq.weapon_id)
                .unwrap();
            let reach = original["extents"][key.to_string()].as_array().unwrap();
            assert_eq!(reach.len(), ani.clip.frames.len());
            for (i, expected) in reach.iter().enumerate() {
                assert_eq!(
                    r.resources.motions.weapon_attack_extent(motion, i, false),
                    expected.as_i64().unwrap() as i32,
                    "装备 {id} 动作 {key} 帧 {i}"
                );
            }
            assert_eq!(r.movement.animation_rate, speed);
            assert_eq!(r.resources.motions.attack.damage_bonus + 100, percent);
            let (index, raw_mp, raw_cd, pause, mult, wav) = match key {
                41 => (1, 20., 7000., 100, scale, "SHOULDER_HIT"),
                1 => (4, 20., 7000., 200, 3., "BONE_CRUSHER_HIT"),
                15 => (19, 46., 20000., 500, 1., "ONE_INCH_PUNCH_HIT"),
                _ => unreachable!(),
            };
            let skill = &r.skills.skills[&index];
            let mp = skill.mp_cost(-1, Some(&mut a.skill_environment.owner()))?;
            let cd = skill.cool_time(-1, Some(&mut a.skill_environment.owner()))?;
            let atk = &r.resources.motions.attack;
            assert_eq!(mp, (raw_mp * f64::from(mp_factor)) as i32);
            assert_eq!(cd, (raw_cd * f64::from(cd_factor)) as i32);
            assert_eq!(
                (atk.hit_integer, atk.hit_scale, atk.hit_wav.as_str()),
                (pause, mult, wav)
            );
            if key == 15 {
                values.push((speed, mp, cd, atk.hit_wav.clone()));
            }
            enter(&mut a, CharacterState::Standing, &[])?;
        }
    }
    assert_eq!(values.first(), values.last());
    assert!(
        values[1].1 < values[2].1 && values[1].2 < values[2].2,
        "{values:?}"
    );
    assert!(values[1].0 > values[2].0, "{values:?}");
    eprintln!("寸拳 {values:?}");
    Ok(())
}

/// DCEC58 的五个转职强制被动控制六项主动技能。普攻与追击走相同快捷键，不借柔化许可。
#[test]
fn fighter_striker_forced_skills() -> Result<()> {
    let pvf = archive()?;
    for (id, cancel, state) in [
        (1, 94, State::ShoulderCharge),
        (4, 24, State::DamageLowKick),
        (6, 24, State::DamageLowKick),
        (19, 26, State::ClosePunch),
        (58, 59, State::WhirlwindKick),
        (80, 93, State::DashPunch),
    ] {
        for chase in [false, true] {
            for learned in [false, true] {
                let mut a = actor(&pvf, false)?;
                a.install_skills(&pvf, &[[84, 1], [id, 1], [cancel, u8::from(learned)]])?;
                if chase {
                    enter(&mut a, CharacterState::DashAttack, &[])?;
                    enter(&mut a, CharacterState::for_job(State::DashAfterDash), &[0])?;
                } else {
                    enter(&mut a, CharacterState::NormalAttack, &[0])?;
                }
                let before = a.runtime.action.state;
                let mp = a.usage.mp.value;
                let id = i32::from(id);
                assert_eq!(
                    a.runtime.skills.skills[&id].enabled_for_state, learned,
                    "技能 {id} 追击 {chase}"
                );
                press(&mut a, id, 10)?;
                let expected = if learned {
                    CharacterState::for_job(state)
                } else {
                    before
                };
                assert_eq!(
                    a.runtime.action.state, expected,
                    "技能 {id} 追击 {chase} 强制 {learned}"
                );
                assert_eq!(a.usage.mp.value < mp, learned);
                assert_eq!(a.runtime.skills.skills[&id].isInCoolTime(10), learned);
            }
        }
    }
    Ok(())
}

/// 6EA901 空中柔化允许没有普通起跳准备的角色发动鹰踏。05 观察端共用同一计数比较。
#[test]
fn fighter_striker_air_cancel() -> Result<()> {
    let pvf = archive()?;
    for remote in [false, true] {
        let mut p = actor(&pvf, remote)?;
        p.install_skills(&pvf, &[[17, 1], [83, 1], [91, 1]])?;
        p.runtime
            .common_skills
            .counted_effect(91, 1, [0; 2], 49, true, 0, 0)?;
        let rising = CharacterState::for_job(State::RisingUpper);
        enter(&mut p, rising, &[0])?;
        enter(&mut p, rising, &[1])?;
        if remote {
            enter(&mut p, CharacterState::for_job(State::Stomp), &[])?;
        } else {
            press(&mut p, 17, 10)?;
        }
        assert_eq!(p.runtime.action.state.job::<State>(), Some(State::Stomp));
        assert_eq!(
            p.runtime.resources.motions.attack.damage_bonus + 100,
            p.runtime.skills.skills[&17].attack_percent(0, None)
        );
    }
    Ok(())
}

/// 通过真实指令匹配器，检查连按方向和配套技能键。
#[test]
fn fighter_striker_commands() -> Result<()> {
    use crate::character::input::LogicalKey::{Down, Left, Right, Skill};
    let pvf = archive()?;
    for (id, state, keys) in [
        (1, State::ShoulderCharge, vec![Right, Right, Skill]),
        (4, State::DamageLowKick, vec![Right, Down, Skill]),
        (19, State::ClosePunch, vec![Left, Down, Right, Skill]),
    ] {
        let mut a = actor(&pvf, false)?;
        let before = a.usage.mp.value;
        let mut input = crate::input::BindingInputContext::default();
        let mut time = 0;
        for key in keys {
            let code = a.skill_environment.bindings.keys[&(key as i32)].key;
            for down in [true, false] {
                time += 20;
                input.primary.set_key(code, down);
                let held = a
                    .skill_environment
                    .bindings
                    .sample(&mut input, &mut a.runtime, true);
                a.update(time, &held, None)?;
                a.apply_local_notifications()?;
            }
        }
        assert_eq!(
            a.runtime.action.state.job::<State>(),
            Some(state),
            "技能 {id}"
        );
        assert!(a.runtime.skills.skills[&id].isInCoolTime(time));
        assert!(before > a.usage.mp.value);
    }
    Ok(())
}

/// 两次 [pvp] 声明应合并读取，不能用首个空段覆盖碎骨的实际数值。
#[test]
fn fighter_striker_pvp() -> Result<()> {
    let pvf = archive()?;
    let mut a = actor(&pvf, false)?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&pvf.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    a.install_pvp_skills(&pvf, &table, &[])?;
    // 562760 在六十级按可达等级 18、18、13 及上限 20 两次舍入，单列缓速参数保持原值。
    assert_eq!(table.skill_damage_rate, 0.75);
    for (id, state, args, raw, percent) in [
        (1, State::ShoulderCharge, &[][..], 200, 166),
        (4, State::DamageLowKick, &[4][..], 180, 149),
        (19, State::ClosePunch, &[][..], 400, 410),
    ] {
        assert_eq!(
            a.runtime.skills.skills[&id].level_data(i32::from(id == 4), 1, None),
            raw
        );
        enter(&mut a, CharacterState::for_job(state), args)?;
        let atk = &a.runtime.resources.motions.attack;
        assert_eq!(atk.damage_bonus + 100, percent);
        if state == State::DamageLowKick {
            let slow = &atk.active_status[0];
            assert_eq!((slow.duration, slow.level), (5000, 26));
            assert_eq!(slow.parameters, [10, 3]);
        } else if state == State::ClosePunch {
            contact(&mut a, HitCallback::Attacker, 30, false, true)?;
            assert_eq!(a.objects.instances.len(), 1);
            assert_eq!(
                a.objects.instances[0].attack.as_ref().unwrap().damage_bonus + 100,
                206
            );
        }
        enter(&mut a, CharacterState::Standing, &[])?;
    }
    Ok(())
}

/// 强拳与霸体从公共 14 施放成功。实测不同 ATK 的倍率、寸拳首次 +264 和到期后重新装入的 ATK。
#[test]
fn fighter_striker_buff_contacts() -> Result<()> {
    let pvf = archive()?;
    let mut a = actor(&pvf, false)?;
    a.install_skills(&pvf, &[[1, 1], [4, 1], [19, 1], [20, 1], [37, 1]])?;
    let actions = [
        (State::ShoulderCharge, &[][..]),
        (State::DamageLowKick, &[4][..]),
        (State::ClosePunch, &[][..]),
    ];
    let mut scales = Vec::new();
    for (state, args) in actions {
        enter(&mut a, CharacterState::for_job(state), args)?;
        scales.push(a.runtime.resources.motions.attack.hit_scale);
        enter(&mut a, CharacterState::Standing, &[])?;
    }
    for id in [37, 20] {
        enter(&mut a, CharacterState::Buff, &[id])?;
        enter(&mut a, CharacterState::Standing, &[])?;
        assert!(a.runtime.common_skills.active(id));
    }
    let boost = a.runtime.resources.class_hit_scale;
    assert_eq!(boost, 1.3);
    for ((state, args), scale) in actions.into_iter().zip(&scales) {
        enter(&mut a, CharacterState::for_job(state), args)?;
        let atk = &a.runtime.resources.motions.attack;
        assert!((atk.hit_scale - scale * boost).abs() < 1e-6);
        if state == State::ClosePunch {
            contact(&mut a, HitCallback::AttackerBefore, 20, false, true)?;
            assert_eq!(a.runtime.resources.motions.attack.hit_integer, 500);
        }
        enter(&mut a, CharacterState::Standing, &[])?;
    }
    for (t, fist) in [(15000, true), (30000, false)] {
        a.update(t, &Default::default(), None)?;
        a.apply_local_notifications()?;
        assert!(!a.runtime.common_skills.active(20));
        assert_eq!(a.runtime.common_skills.active(37), fist);
    }
    for ((state, args), scale) in actions.into_iter().zip(scales) {
        enter(&mut a, CharacterState::for_job(state), args)?;
        assert_eq!(a.runtime.resources.motions.attack.hit_scale, scale);
        enter(&mut a, CharacterState::Standing, &[])?;
    }
    Ok(())
}

/// 共用镜头处理选项、插值、重复命中续时、无限维持、显式回程和换房。
#[test]
fn fighter_striker_camera() -> Result<()> {
    let mut a = actor(&archive()?, false)?;
    let fx = &mut a.effects;
    let center = [420, 230, 60];
    fx.zoom(0, 1.5, 100, 600, center, [true, false, true]);
    assert!(fx.zoom_frame(50).is_none());
    fx.zoom(0, 1.5, 100, 600, center, [true; 3]);
    for (time, scale) in [(0, 1.), (50, 1.25), (100, 1.5), (700, 1.5), (750, 1.25)] {
        assert_eq!(fx.zoom_frame(time).unwrap().scale, scale);
    }
    assert!(fx.zoom_frame(800).is_none());
    fx.zoom(900, 1.5, 100, 600, center, [true; 3]);
    fx.zoom(1100, 1.5, 100, 600, [0; 3], [true; 3]);
    assert_eq!(fx.zoom_frame(1700).unwrap().center, center);
    assert!(fx.zoom_frame(1800).is_none());
    fx.zoom(1900, 1.5, 100, -1, center, [true; 3]);
    assert_eq!(fx.zoom_frame(5000).unwrap().scale, 1.5);
    fx.zoom(5000, 1.5, 100, 0, center, [false, true, true]);
    assert_eq!(fx.zoom_frame(5050).unwrap().scale, 1.25);
    fx.zoom(5050, 1.5, 100, 0, center, [false, true, true]);
    assert!(fx.zoom_frame(5100).is_none());
    fx.zoom(5200, 1.5, 100, -1, center, [true; 3]);
    a.leave_room_objects(5300)?;
    assert!(a.effects.zoom_frame(5300).is_none());
    Ok(())
}
