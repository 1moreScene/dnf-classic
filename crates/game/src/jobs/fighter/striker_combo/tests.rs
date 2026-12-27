//! 从本地 PVF 走按键、05、1A、本体接触和离房。原始数值另见 test_striker_combo.py。
use super::*;
use crate::character::equipment::EquipmentRules;
use crate::{
    action::{Candidate, Key, Kind},
    character::StateRequest,
    input::BindingInputContext,
    passive_object::HoldTarget,
};
use dnf_protocol::peer::{ObjectMessage, SkillEffectPacket};
use dnf_protocol::player::EquippedItem;
use dnf_pvf::{character::Document, equipment::Catalog};

const OWNER: [u16; 2] = [0x111, 22];
const FIRST: [u16; 2] = [0x211, 7];
const SECOND: [u16; 2] = [0x211, 8];

/// 与桌面客户端共用增量打包的宽屏 PVF。
fn archive() -> Result<Archive> {
    Archive::open(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )
}

/// 同一场景装入自己和两个可以被攻击、不可抓取的敌人。
fn actor(a: &Archive, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 1, [400., 230., 0.], 0, 0, 60, 2)?;
    p.install_skills(a, &[[68, 1], [82, 1], [83, 1]])?;
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 5,
            ..Default::default()
        });
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.runtime.resources.facing = Direction::Right;
    let me = Candidate {
        key: Key::Character(OWNER),
        network: Some(OWNER),
        kind: Kind::Character(1),
        team: Some(0),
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
    let enemy = |id, pos| Candidate {
        key: Key::Monster(id),
        network: Some(id),
        kind: Kind::Monster(1),
        team: Some(100),
        position: pos,
        ..me
    };
    let scene = [
        me,
        enemy(FIRST, [460, 230, 0]),
        enemy(SECOND, [600, 225, 0]),
    ];
    p.objects.hold_targets = scene
        .iter()
        .map(|c| HoldTarget {
            key: c.key,
            height: 100,
            hittable: true,
            grabbable: false,
            grabbable_without_flag: false,
        })
        .collect();
    p.objects.install_scene(OWNER, remote, scene.into());
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 按 05 实际状态入口提交。不得在测试中直接改动阶段和命中历史之外的技能字段。
fn enter(p: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: false,
    })?;
    Ok(())
}

/// 通过键盘绑定驱动角色，公共入口处理队列与状态通知。
fn step(p: &mut PlayerCharacter, t: i32, shortcut: bool) -> Result<()> {
    let mut input = BindingInputContext::default();
    let b = &mut p.skill_environment.bindings;
    input.primary.set_key(b.shortcuts[0], shortcut);
    let held = b.sample(&mut input, &mut p.runtime, true);
    p.update(t, &held, None)?;
    p.apply_local_notifications()
}

/// 6EB042、6EB271、6EC6C8 首次发动消耗 MP 和无色，53 中继续按键不再扣费。
#[test]
fn fighter_striker_combo_shortcuts() -> Result<()> {
    let a = archive()?;
    for (id, state) in [
        (DANCE, State::LightningDance),
        (BEAT, State::RandomKick),
        (RISING, State::RisingUpper),
    ] {
        let mut p = actor(&a, false)?;
        let entries = &mut p.runtime.skill_input.entries;
        let i = entries
            .iter()
            .position(|v| *v == Some(id))
            .context("missing shortcut")?;
        entries.swap(0, i);
        let before = p.usage.mp.value;
        step(&mut p, 10, true)?;
        assert_eq!(p.runtime.action.state.job::<State>(), Some(state), "{id}");
        let after = p.usage.mp.value;
        assert!(after < before);
        assert!(p.runtime.skills.skills[&id].is_in_cool_time(10));
        for t in (20..=90).step_by(10) {
            step(&mut p, t, id == BEAT && t % 20 != 0)?;
        }
        assert_eq!(p.usage.mp.value, after);
        let cubes = p
            .skill_environment
            .inventory
            .take_request()
            .context("missing cube debit")?;
        assert_eq!(
            (cubes.len(), cubes[0].id, cubes[0].amount),
            (1, 3037, if id == BEAT { 2 } else { 1 })
        );
        assert!(p.skill_environment.inventory.take_request().is_none());
        p.leave_room_objects(100)?;
        p.objects.reset_for_room();
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(p.objects.effects.is_empty());
        assert!(p.take_random_kick().is_none());
    }
    Ok(())
}

/// 通过 4E8140 的方向与技能键操作，逐次松键，确认命令与快捷栏进入同一动作。
#[test]
fn fighter_striker_combo_commands() -> Result<()> {
    use crate::character::input::LogicalKey::{Left, Right, Skill, Up};
    let a = archive()?;
    for (id, state, keys) in [
        (DANCE, State::LightningDance, [Left, Right, Right, Skill]),
        (BEAT, State::RandomKick, [Up, Right, Right, Skill]),
        (RISING, State::RisingUpper, [Left, Up, Right, Skill]),
    ] {
        let mut p = actor(&a, false)?;
        let before = p.usage.mp.value;
        let mut d = BindingInputContext::default();
        for (i, k) in keys.into_iter().enumerate() {
            let key = p.skill_environment.bindings.keys[&(k as i32)].key;
            for down in [true, false] {
                d.primary.set_key(key, down);
                let held = p
                    .skill_environment
                    .bindings
                    .sample(&mut d, &mut p.runtime, true);
                p.update(i as i32 * 40 + if down { 10 } else { 30 }, &held, None)?;
                p.apply_local_notifications()?;
            }
        }
        assert_eq!(
            p.runtime.action.state.job::<State>(),
            Some(state),
            "skill {id}"
        );
        assert!(p.runtime.skills.skills[&id].is_in_cool_time(160));
        assert!(p.usage.mp.value < before);
    }
    Ok(())
}

/// 在当前动作内安装实际 EQU，同时刷新职业加成、命令、武器层及速率，保留起手前已经扣除的费用。
fn equip(
    a: &Archive,
    doc: &Document,
    catalog: &Catalog,
    rules: &EquipmentRules,
    p: &mut PlayerCharacter,
    id: u32,
    kind: i32,
) -> Result<()> {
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
    let mut eq = rules.collect(
        a,
        catalog,
        1,
        if id == 0 {
            &[]
        } else {
            std::slice::from_ref(&worn)
        },
    )?;
    p.change_weapon(a, doc, eq.weapon_index()?)?;
    assert_eq!(p.weapon_sub_type(), kind);
    p.runtime.attributes = p.runtime.growth_attributes(a, 60, 2)?;
    eq.install_modifiers(&mut p.skill_environment.modifier);
    p.install_skills_with_equipment(a, &[[34, 1], [68, 1], [82, 1], [83, 1]], &eq.common.skills)?;
    eq.install_motion_layers(a, catalog, &mut p.runtime.resources)?;
    eq.refresh_mastery(p)?;
    eq.install_attacks(&mut p.runtime.resources);
    eq.apply(&mut p.runtime.attributes)?;
    p.on_attributes_changed(true, false)?;
    Ok(())
}

/// 对同一角色装卸各类合法武器，重新读取 CHR 速率、EQU、LAY、ATK 与 MP/CD。
#[test]
fn fighter_striker_combo_weapons() -> Result<()> {
    let a = archive()?;
    let catalog = Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let (_, doc) = Document::for_job(&a, 1)?;
    let mut p = actor(&a, false)?;
    let mut rows = vec![];
    for (id, kind) in [
        (0, 0),
        (29018, 0),
        (29320, 1),
        (29640, 2),
        (29938, 5),
        (30212, 3),
        (0, 0),
    ] {
        // 先进入 53 的连踢段，穿脱时不能丢失动作、重置计时或重新扣费。
        let combo = CharacterState::for_job(State::RandomKick);
        enter(&mut p, combo, &[0])?;
        enter(&mut p, combo, &[1])?;
        let now = p.runtime.resources.now_ms + 32;
        for at in [now - 16, now] {
            p.update(at, &Default::default(), None)?;
            p.apply_local_notifications()?;
        }
        let clock = p.runtime.resources.current_motion().unwrap().1;
        let progress = clock.frame_start_ms + clock.frame_elapsed_ms();
        assert!(progress > 0);
        let started = p.runtime.resources.state_started_ms;
        let mp_before = p.usage.mp.value;
        equip(&a, &doc, &catalog, &rules, &mut p, id, kind)?;
        assert_eq!(p.runtime.action.state, combo);
        assert_eq!(p.runtime.resources.state_started_ms, started);
        let clock = p.runtime.resources.current_motion().unwrap().1;
        assert_eq!(
            clock.frame_start_ms + clock.frame_elapsed_ms(),
            progress,
            "装备 {id}"
        );
        assert_eq!(p.runtime.resources.current_motion().unwrap().0.index, 57);
        assert_eq!(p.runtime.resources.motions.attack.damage_bonus + 100, 130);
        assert_eq!(p.usage.mp.value, mp_before);
        enter(&mut p, CharacterState::Standing, &[])?;
        // fighter.chr 的 [weapon hit info] 和 [weapon skill info] 原列，按实际子类取值。
        let (pause, scale, mp_factor, cd_factor) = match kind {
            0 => (85, 1., 0.95_f32, 0.9_f32),
            1 => (120, 1.4, 1.2, 1.1),
            2 => (70, 1., 1., 1.),
            3 => (80, 1., 1.05, 0.9),
            5 => (90, 1.07, 0.95, 1.),
            _ => unreachable!(),
        };
        let mut costs = vec![];
        for (skill_id, state, index, percent) in [
            (DANCE, State::LightningDance, 3, 300),
            (BEAT, State::RandomKick, 57, 130),
            (RISING, State::RisingUpper, 61, 250),
        ] {
            let st = CharacterState::for_job(state);
            enter(&mut p, st, &[0])?;
            if skill_id != DANCE {
                enter(&mut p, st, &[1])?;
            }
            let r = &p.runtime;
            let (motion, ani) = r.resources.current_motion().context("missing body")?;
            assert_eq!(motion.index, index);
            assert!(ani.clip.frames.iter().any(|f| !f.attack_boxes.is_empty()));
            for i in 0..ani.clip.frames.len() {
                // 空手实际使用 29000 的两份 LAY，attack4.ani 帧 1、2 自带攻击框。
                let extent = if id == 0 && skill_id == DANCE && matches!(i, 1 | 2) {
                    120
                } else {
                    0
                };
                assert_eq!(
                    r.resources.motions.weapon_attack_extent(motion, i, false),
                    extent,
                    "EQU {id} skill {skill_id} frame {i}"
                );
            }
            assert_eq!(
                r.movement.animation_rate,
                r.resources.attributes.attack_speed
            );
            let atk = &r.resources.motions.attack;
            assert_eq!(atk.damage_bonus + 100, percent);
            let skill = &r.skills.skills[&skill_id];
            let mp = skill.mp_cost(-1, Some(&mut p.skill_environment.owner()))?;
            let cd = skill.cool_time(-1, Some(&mut p.skill_environment.owner()))?;
            let (raw_mp, raw_cd, hit, hit_scale, wav) = match skill_id {
                DANCE => (60., 20000., 100, 0.5, "R_LIGHTNING_DANCE_HIT"),
                BEAT => (130., 45000., 10, 6., "R_LIGHTNING_DANCE_HIT"),
                RISING => (50., 20000., pause, scale, "DSTRAIGHT_HIT"),
                _ => unreachable!(),
            };
            assert_eq!(mp, (raw_mp * f64::from(mp_factor)) as i32);
            assert_eq!(cd, (raw_cd * f64::from(cd_factor)) as i32);
            assert_eq!(
                (atk.hit_integer, atk.hit_scale, atk.hit_wav.as_str()),
                (hit, hit_scale, wav)
            );
            costs.push((mp, cd, atk.hit_integer, atk.hit_wav.clone(), atk.hit_scale));
            enter(&mut p, CharacterState::Standing, &[])?;
        }
        rows.push((p.runtime.resources.attributes.attack_speed, costs));
    }
    assert_eq!(rows.first(), rows.last());
    assert!(rows[1].0 > rows[2].0);
    for i in 0..3 {
        assert!(rows[1].1[i].0 < rows[2].1[i].0);
        assert!(rows[1].1[i].1 < rows[2].1[i].1);
    }
    eprintln!("68/82/83 {rows:?}");
    Ok(())
}

/// 6F1D67 首击多目标记录、选取较早命中的目标、05 复制、13 去重及空跳。
#[test]
fn fighter_striker_combo_dance() -> Result<()> {
    let a = archive()?;
    let mut local = actor(&a, false)?;
    let mut peer = actor(&a, true)?;
    let state = CharacterState::for_job(State::LightningDance);
    for p in [&mut local, &mut peer] {
        enter(p, state, &[0])?;
        assert_eq!(p.runtime.resources.motions.attack.damage_bonus, 200);
        assert_eq!(p.runtime.resources.motions.attack.hit_integer, 100);
        assert_eq!(p.runtime.resources.current_motion().unwrap().0.index, 3);
        let old = p.objects.effects.len();
        p.dance_contact(SECOND, [600, 225, 0])?;
        p.dance_contact(FIRST, [460, 230, 0])?;
        assert_eq!(p.objects.effects.len(), old + 3);
        assert!(!p.runtime.damage_box_enabled);
    }
    step(&mut local, 129, false)?;
    assert_eq!(local.runtime.position(), [400, 230, 0]);
    let mut out = vec![];
    local.update(130, &Default::default(), None)?;
    local.apply_notifications(Some(&mut out))?;
    let msg = out
        .iter()
        .find(|m| m.opcode == dnf_protocol::peer::SET_STATE)
        .context("missing LightningDance 05")?;
    let hop = dnf_protocol::peer::SetStatePacket::decode_body(&msg.body)?;
    assert_eq!([hop.network_id, hop.object_id], OWNER);
    assert_eq!(hop.state, 42);
    assert_eq!(hop.arguments, [1, 536, 225, 529, 8]);
    enter(
        &mut peer,
        CharacterState::from_native(hop.state.into()),
        &hop.arguments,
    )?;
    assert_eq!(local.runtime.position(), [536, 225, 0]);
    assert_eq!(local.runtime.position(), peer.runtime.position());
    assert!(!local.runtime.attack_enabled);
    assert!(local.dance_direct(FIRST).is_none());
    let hit = local.dance_direct(SECOND).context("missing direct hop")?;
    assert_eq!(hit.origin, [600., 225., 31.]);
    assert!(local.dance_direct(SECOND).is_none());
    assert!(peer.dance_direct(SECOND).is_none());
    assert!(!peer.receive_direct(FIRST));
    assert!(peer.receive_direct(SECOND));
    assert!(!peer.receive_direct(SECOND));
    let mut stale = actor(&a, true)?;
    enter(&mut stale, state, &[0])?;
    stale.objects.install_scene(OWNER, true, [].into());
    enter(&mut stale, state, &hop.arguments)?;
    assert_eq!(
        stale.runtime.resources.current_motion().unwrap().0.action,
        ActionMotion::Waiting
    );
    assert!(!stale.receive_direct(SECOND));
    for p in [&mut local, &mut peer] {
        p.dance_contact(SECOND, [600, 225, 0])?;
        enter(p, state, &[2, 400, 230])?;
        assert!(p.dance_striking());
        assert!(p.dance_direct(SECOND).is_none());
        assert!(!p.receive_direct(SECOND));
        enter(p, CharacterState::Standing, &[])?;
        assert!(p.runtime.attack_enabled);
        assert!(!p.runtime.damage_box_enabled);
        assert!(!p.receive_direct(SECOND));
    }
    Ok(())
}

/// 42 第一脚接触后，奇偶段交替换装。05 绑定和直击之间刷新两端 EQU，不能重发技能或重置目标。
#[test]
fn fighter_striker_combo_dance_live_swap() -> Result<()> {
    let a = archive()?;
    let catalog = Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let (_, doc) = Document::for_job(&a, 1)?;
    let mut local = actor(&a, false)?;
    let mut peer = actor(&a, true)?;
    let map = crate::world::CNRDMap {
        tiles: vec![],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    for p in [&mut local, &mut peer] {
        equip(&a, &doc, &catalog, &rules, p, 0, 0)?;
    }
    let entries = &mut local.runtime.skill_input.entries;
    let i = entries
        .iter()
        .position(|v| *v == Some(DANCE))
        .context("未登记闪电之舞")?;
    entries.swap(0, i);
    let mut keys = BindingInputContext::default();
    let mut opened = false;
    let mut uses = 0;
    let mut hops = 0;
    let mut finished = false;
    let swaps = [
        (29018, 0),
        (29320, 1),
        (29640, 2),
        (29938, 5),
        (30212, 3),
        (0, 0),
    ];
    for t in (10..=2000).step_by(10) {
        let b = &mut local.skill_environment.bindings;
        keys.primary.set_key(b.shortcuts[0], t == 10);
        let held = b.sample(&mut keys, &mut local.runtime, true);
        local.update(t, &held, None)?;
        peer.update(t, &Default::default(), None)?;
        let mut out = vec![];
        local.apply_notifications(Some(&mut out))?;
        for msg in out {
            let packet = ObjectMessage::decode(&msg, [0; 2], OWNER, |_| None)?
                .context("未识别的角色消息")?;
            let hop = match &packet {
                ObjectMessage::UseSkill(s) => {
                    assert_eq!(i32::from(s.skill), DANCE);
                    uses += 1;
                    None
                }
                ObjectMessage::State(s) if s.state == 42 && s.arguments != [0] => {
                    Some(s.arguments.clone())
                }
                _ => None,
            };
            assert!(peer.receive_object(packet, 0, &map, &mut None)?);
            let Some(args) = hop else { continue };
            let (id, kind) = swaps[hops % swaps.len()];
            hops += 1;
            let (target, pos, z) = if hops % 2 == 1 {
                (SECOND, [600, 225, 0], 31.)
            } else {
                (FIRST, [460, 230, 0], 90.)
            };
            assert_eq!(args[0], hops as i32);
            assert_eq!(&args[3..], &target.map(i32::from));
            for p in [&mut local, &mut peer] {
                assert!(p.dance_striking());
                let loc = p.runtime.position();
                let start = p.runtime.resources.state_started_ms;
                let (motion, clock) = p.runtime.resources.current_motion().unwrap();
                let progress = clock.frame_start_ms + clock.frame_elapsed_ms();
                let mp = p.usage.mp.value;
                let trails = p.objects.effects.len();
                equip(&a, &doc, &catalog, &rules, p, id, kind)?;
                assert_eq!(p.usage.mp.value, mp);
                assert_eq!(p.runtime.position(), loc);
                assert_eq!(p.runtime.resources.state_started_ms, start);
                assert_eq!(p.objects.effects.len(), trails);
                assert!(p.dance_striking());
                let (next, clock) = p.runtime.resources.current_motion().unwrap();
                assert_eq!(next, motion);
                assert_eq!(clock.frame_start_ms + clock.frame_elapsed_ms(), progress);
                let atk = &p.runtime.resources.motions.attack;
                assert_eq!(
                    (
                        atk.damage_bonus,
                        atk.hit_integer,
                        atk.hit_scale,
                        atk.hit_wav.as_str()
                    ),
                    (200, 100, 0.5, "R_LIGHTNING_DANCE_HIT")
                );
            }
            assert_eq!(local.runtime.position(), peer.runtime.position());
            assert!(local.runtime.skills.skills[&DANCE].is_in_cool_time(t));
            let hit = local.dance_direct(target).context("换装后遗失直击")?;
            assert_eq!(hit.origin, [pos[0] as f32, pos[1] as f32, z]);
            assert!(local.dance_direct(target).is_none());
            assert!(peer.receive_direct(target));
            assert!(!peer.receive_direct(target));
            for p in [&mut local, &mut peer] {
                p.dance_contact(target, pos)?;
            }
        }
        if !opened
            && !local
                .runtime
                .resources
                .motions
                .current_attack_boxes()
                .is_empty()
        {
            for p in [&mut local, &mut peer] {
                p.dance_contact(FIRST, [460, 230, 0])?;
            }
            opened = true;
        }
        if opened && local.runtime.action.state == CharacterState::Standing {
            finished = true;
            break;
        }
    }
    assert!(finished);
    assert_eq!((uses, hops), (1, 10));
    let debit = local
        .skill_environment
        .inventory
        .take_request()
        .context("缺少无色小晶块消耗")?;
    assert_eq!((debit.len(), debit[0].id, debit[0].amount), (1, 3037, 1));
    assert!(local.skill_environment.inventory.take_request().is_none());
    assert!(peer.skill_environment.inventory.take_request().is_none());
    for p in [&mut local, &mut peer] {
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        p.update(4000, &Default::default(), None)?;
        assert!(p.runtime.attack_enabled && p.runtime.damage_box_enabled);
        assert!(p.objects.instances.is_empty() && p.objects.effects.is_empty());
        assert!(!p.receive_direct(FIRST));
        assert!(p.dance_direct(SECOND).is_none());
    }
    Ok(())
}

/// 使用真实 [pvp] 表，比较转身与踢击 ATK、低中高画质的尘土和残影开关。
#[test]
fn fighter_striker_combo_pvp_and_quality() -> Result<()> {
    let a = archive()?;
    let table = std::sync::Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for arena in [false, true] {
        for quality in 0..=2 {
            let mut p = actor(&a, false)?;
            p.particles.quality = quality;
            if arena {
                p.install_pvp_skills(&a, &table, &[])?;
            }
            let s = CharacterState::for_job(State::RandomKick);
            enter(&mut p, s, &[0])?;
            assert_eq!(p.effects.frame_afterimages.is_some(), quality > 1);
            enter(&mut p, s, &[1])?;
            let atk = &p.runtime.resources.motions.attack;
            // 562760 在 60 级对原列 34、136、60、120 按成长和 ETC 二次舍入。
            assert_eq!(atk.damage_bonus + 100, if arena { 41 } else { 130 });
            assert_eq!(atk.hit_integer, 10);
            assert_eq!(atk.hit_scale, if arena { 3. } else { 6. });
            assert_eq!(
                p.effects.animations.iter().filter(|l| l.attached).count(),
                if quality > 0 { 2 } else { 1 }
            );
            enter(&mut p, s, &[2])?;
            assert_eq!(p.objects.effects.len(), quality);
            assert_eq!(
                p.runtime.resources.motions.attack.damage_bonus + 100,
                if arena { 167 } else { 520 }
            );
            enter(&mut p, CharacterState::Standing, &[])?;
            enter(&mut p, CharacterState::for_job(State::LightningDance), &[0])?;
            assert_eq!(
                p.runtime.resources.motions.attack.damage_bonus + 100,
                if arena { 66 } else { 300 }
            );
            enter(&mut p, CharacterState::Standing, &[])?;
            let s = CharacterState::for_job(State::RisingUpper);
            enter(&mut p, s, &[0])?;
            enter(&mut p, s, &[1])?;
            let atk = &p.runtime.resources.motions.attack;
            assert_eq!(atk.damage_bonus + 100, if arena { 123 } else { 250 });
            assert_eq!(atk.lift_up, 600);
        }
    }
    Ok(())
}

/// 6E41AE 把速度和最大次数编码为两个 u16；本机不接收回环，副本拒绝过期和越界数据。
#[test]
fn fighter_striker_combo_beat_peer() -> Result<()> {
    let a = archive()?;
    let mut local = actor(&a, false)?;
    let mut peer = actor(&a, true)?;
    let state = CharacterState::for_job(State::RandomKick);
    for p in [&mut local, &mut peer] {
        enter(p, state, &[0])?;
        enter(p, state, &[1])?;
        assert_eq!(p.runtime.resources.motions.attack.damage_bonus, 30);
    }
    let mut messages = Vec::new();
    for t in (10..=200).step_by(10) {
        local.update(t, &Default::default(), None)?;
        local.apply_notifications(Some(&mut messages))?;
    }
    let mut updates = messages.iter().filter(|m| {
        m.opcode == dnf_protocol::peer::CHANGE_SKILL_EFFECT && m.body.get(4) == Some(&82)
    });
    let wire = updates.next().context("missing 1A")?;
    assert!(updates.next().is_none());
    let decode = || SkillEffectPacket::<4>::decode_body(&wire.body);
    assert_eq!(decode()?.data, [100, 0, 8, 0]);
    assert!(peer.receive_random_kick(decode()?)?);
    assert!(!local.receive_random_kick(decode()?)?);
    let mut bad = decode()?;
    bad.data[0] = 151;
    assert!(!peer.receive_random_kick(bad)?);
    // 同一快捷栏在 53 中只采样。400ms 内新按五次触及 7 次/秒上限。
    let entries = &mut local.runtime.skill_input.entries;
    let i = entries.iter().position(|id| *id == Some(BEAT)).unwrap();
    entries.swap(0, i);
    assert!(matches!(
        local.skill_shortcut(BEAT).0,
        crate::character::skill_use::SkillShortcut::InputOnly
    ));
    let mut input = BindingInputContext::default();
    let mut more = Vec::new();
    for t in (210..=400).step_by(10) {
        let bindings = &mut local.skill_environment.bindings;
        input.primary.set_key(bindings.shortcuts[0], t % 40 == 10);
        let held = bindings.sample(&mut input, &mut local.runtime, true);
        local.update(t, &held, None)?;
        local.apply_notifications(Some(&mut more))?;
    }
    let wire = more
        .iter()
        .find(|m| m.opcode == dnf_protocol::peer::CHANGE_SKILL_EFFECT && m.body.get(4) == Some(&82))
        .context("missing accelerated 1A")?;
    let faster = SkillEffectPacket::<4>::decode_body(&wire.body)?;
    assert_eq!(faster.data, [150, 0, 12, 0]);
    assert!(peer.receive_random_kick(faster)?);
    assert!(local.skill_environment.inventory.take_request().is_none());
    enter(&mut peer, state, &[2, 1])?;
    assert!(!peer.receive_random_kick(decode()?)?);
    enter(&mut peer, state, &[3, 1])?;
    enter(&mut peer, state, &[4])?;
    assert_eq!(peer.runtime.resources.current_motion().unwrap().0.index, 59);
    assert_eq!(peer.runtime.resources.motions.attack.damage_bonus, 420);
    Ok(())
}

/// 6F34B0..6F3A10 攻击资料在第二段切换；B2FAA0 首次检查建立时钟，额外三次清表。
#[test]
fn fighter_striker_combo_upper() -> Result<()> {
    let a = archive()?;
    let state = CharacterState::for_job(State::RisingUpper);
    for remote in [false, true] {
        let mut p = actor(&a, remote)?;
        enter(&mut p, state, &[0])?;
        assert!(p.fighter.as_ref().unwrap().combo.rising_start());
        let interval = p
            .runtime
            .resources
            .motions
            .body_frame_time(ActionMotion::Extra, 60, 4)?
            / 4;
        assert!(interval > 0);
        enter(&mut p, state, &[1])?;
        assert!(!p.fighter.as_ref().unwrap().combo.rising_start());
        assert_eq!(p.runtime.resources.motions.attack.damage_bonus, 150);
        assert_eq!(p.runtime.resources.motions.attack.lift_up, 600);
        for i in 0..=4 {
            p.runtime.resources.motions.hit_history.objects.insert(77);
            p.update(1 + i * interval, &Default::default(), None)?;
            assert_eq!(
                p.runtime
                    .resources
                    .motions
                    .hit_history
                    .objects
                    .contains(&77),
                i == 0 || i > 3
            );
        }
        enter(&mut p, CharacterState::Standing, &[])?;
        assert!(p.fighter.as_ref().unwrap().combo.rising_start());
    }
    Ok(())
}
