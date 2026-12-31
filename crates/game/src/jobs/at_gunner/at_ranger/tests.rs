//! 通过实际技能栏、动作、物件表与网络编码器验证 100。等级列来自每个角色自身的 SKL。
use super::*;
use crate::{
    character::input::LogicalKey as Key, input::BindingInputContext,
    jobs::player::PlayerCharacter as Actor,
};

const OWNER: [u16; 2] = [0x111, 10000];

/// 复用运行归档，空目录必须失败。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 测试席位分别预置真实技能和无色小晶块，不写入变身标志。
fn actor(a: &Archive, level: u8, peer: bool, right: bool) -> Result<Actor> {
    let mut p = Actor::load_job(a, 5, [400., 300., 0.], 0, 0, 60, 1)?;
    p.runtime.network_identity = Some(OWNER);
    p.skill_environment.network_identity = Some(OWNER);
    p.runtime.controlling = !peer;
    p.objects.install_scene(OWNER, peer, [].into());
    p.install_skills(
        a,
        &[
            [3, 5],
            [6, 5],
            [7, 5],
            [32, 1],
            [35, 5],
            [100, level],
            [5, 1],
        ],
    )?;
    for (n, id) in [100, 3, 6, 7, 5].into_iter().enumerate() {
        let slots = &mut p.runtime.skill_input.entries;
        let old = slots
            .iter()
            .position(|entry| *entry == Some(id))
            .context("missing learned skill in real collection")?;
        slots.swap(n, old);
    }
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 100,
            ..Default::default()
        });
    p.runtime.resources.facing = if right { D::Right } else { D::Left };
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 正常输入后提交角色通知，让状态进入、资源扣减和物件创建保持真实顺序。
fn step(p: &mut Actor, t: i32, slot: Option<usize>, keys: &[Key]) -> Result<()> {
    let mut input = BindingInputContext::default();
    let b = &mut p.skill_environment.bindings;
    if let Some(i) = slot {
        input.primary.set_key(b.shortcuts[i], true);
    }
    for k in keys {
        input.primary.set_key(b.keys[&(*k as i32)].key, true);
    }
    let held = b.sample(&mut input, &mut p.runtime, true);
    p.update(t, &held, None)?;
    p.apply_local_notifications()
}

/// 独立接收动作通知，禁止绕过动作参数检查。
fn state(p: &mut Actor, g: C, arguments: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state: g,
        arguments: arguments.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 按真实主体帧推进到站立，防止静默卡在原动作。
fn settle(p: &mut Actor, now: &mut i32) -> Result<()> {
    for _ in 0..500 {
        *now += 10;
        step(p, *now, None, &[])?;
        if p.runtime.action.state == C::Standing {
            return Ok(());
        }
    }
    anyhow::bail!(
        "did not settle: {:?} {:?}",
        p.runtime.action.state,
        p.runtime.action.first_state_argument
    )
}

/// 指令与快捷槽各自进入，S0 的变更只影响这一次变身，结束后恢复其他技能。
#[test]
fn at_ranger_twin_command_timeout() -> Result<()> {
    let a = archive()?;
    for (command, right) in [(true, false), (false, true)] {
        let mut p = actor(&a, 1, false, right)?;
        p.particles.configure(
            crate::particle_quality::EffectFrame {
                local_owner: right,
                ..Default::default()
            },
            &Default::default(),
        );
        p.runtime
            .skills
            .skills
            .get_mut(&100)
            .unwrap()
            .data
            .static_data[0] = 2100;
        let mut t = 1;
        let mp = p.usage.mp.value;
        if command {
            for key in [Key::Up, Key::Up, Key::Down, Key::Down] {
                step(&mut p, t, None, &[key])?;
                step(&mut p, t + 20, None, &[])?;
                t += 40;
            }
            step(&mut p, t, None, &[Key::Skill])?;
        } else {
            step(&mut p, t, Some(0), &[])?;
        }
        assert_eq!(p.runtime.action.state.job::<G>(), Some(TwinStart));
        assert!(p.runtime.common_skills.active(ID) && p.usage.mp.value < mp);
        assert_eq!(
            p.skill_environment.inventory.take_request().unwrap()[0].amount,
            7
        );
        let start = t;
        settle(&mut p, &mut t)?;
        assert!(!p.runtime.skills.skills[&5].enabled_for_state);
        assert!(p.runtime.skills.skills[&ID].enabled_for_state);
        step(&mut p, start + 2099, None, &[])?;
        assert!(p.runtime.common_skills.active(ID));
        assert_eq!(
            p.effects
                .visible_flashes(|_| false)
                .any(|f| f.spans == [500, 600000, 500] && f.layer == dnf_pvf::town::Layer::Bottom),
            right
        );
        step(&mut p, start + 2101, None, &[])?;
        assert_eq!(
            p.effects
                .visible_flashes(|_| false)
                .any(|f| f.spans == [0, 0, 500]),
            right
        );
        assert!(!p.runtime.common_skills.active(ID));
        assert!(p.runtime.skills.skills[&5].enabled_for_state);
    }
    Ok(())
}

/// 改动当前角色的等级列，比较刀刃 ATK 和子弹 OBJ，不以字符串或数据列存在性为断言。
#[test]
fn at_ranger_twin_weapon_and_ending() -> Result<()> {
    let a = archive()?;
    for (lv, right) in [(1, false), (6, true)] {
        let mut p = actor(&a, lv, false, right)?;
        p.particles.configure(
            crate::particle_quality::EffectFrame {
                local_owner: right,
                ..Default::default()
            },
            &Default::default(),
        );
        let s = p.runtime.skills.skills.get_mut(&ID).unwrap();
        if right {
            s.data.level_info[8][lv as usize - 1] = 2345;
            s.data.level_info[13][lv as usize - 1] = 3210;
            s.data.static_data[11] = 1;
        }
        let knife = damage(&p.runtime, &mut p.skill_environment.modifier, 8)?;
        let bullet = damage(&p.runtime, &mut p.skill_environment.modifier, 13)?;
        let mut t = 1;
        step(&mut p, t, Some(0), &[])?;
        settle(&mut p, &mut t)?;
        t += 10;
        step(&mut p, t, None, &[Key::Skill])?;
        assert_eq!(p.runtime.action.state.job::<G>(), Some(TwinKnife));
        assert_eq!(p.runtime.resources.motions.attack.damage, knife as f32);
        settle(&mut p, &mut t)?;
        t += 10;
        step(&mut p, t, None, &[Key::Attack])?;
        assert_eq!(p.runtime.action.state.job::<G>(), Some(TwinGun));
        for _ in 0..60 {
            t += 10;
            step(&mut p, t, None, &[])?;
            if !p.objects.instances.is_empty() {
                break;
            }
        }
        let o = p.objects.instances.first().context("missing 22275")?;
        assert_eq!(o.definition.index, 22275);
        assert_eq!(o.attack.as_ref().unwrap().damage, bullet as f32);
        assert_eq!(o.motion.right, right);
        settle(&mut p, &mut t)?;
        let mp = p.usage.mp.value;
        t += 10;
        step(&mut p, t, Some(0), &[])?;
        assert_eq!(p.runtime.action.state.job::<G>(), Some(TwinFinish));
        assert!(p.usage.mp.value >= mp);
        let mut observed = false;
        for _ in 0..1200 {
            t += 10;
            step(&mut p, t, None, &[])?;
            if let Some(fx) = p
                .objects
                .effects
                .iter()
                .find(|e| e.path.ends_with("/finishfinaleffect.ani"))
            {
                assert_eq!(fx.animation.flip_type, Some(3));
                assert_eq!(fx.map_layer(), dnf_pvf::town::Layer::Cover);
                assert_eq!(fx.follow_offset, Some([0, 0, 50]));
                observed = true;
            }
            if p.runtime.action.state == C::Standing {
                break;
            }
        }
        assert_eq!(observed, right);
        assert_eq!(p.runtime.action.state, C::Standing);
        assert!(!p.runtime.common_skills.active(ID));
        assert!(p.runtime.skills.skills[&ID].isInCoolTime(t));
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}

/// 旋转刀刃的原始附加区、错席、乱序、重放和换房身份复用，接收端不再发布物件。
#[test]
fn at_ranger_twin_party() -> Result<()> {
    let a = archive()?;
    for seat in [0, 1] {
        let mut owner = actor(&a, 1, false, seat != 0)?;
        let mut peer = actor(&a, 1, true, seat != 0)?;
        for p in [&mut owner, &mut peer] {
            let s = p.runtime.skills.skills.get_mut(&ID).unwrap();
            s.data.static_data[8] = 613;
            s.data.static_data[10] = 5;
            assert!(state(p, C::for_job(TwinHawk), &[]).is_err());
            state(p, C::for_job(TwinStart), &[])?;
            state(p, C::Standing, &[])?;
            assert!(state(p, C::for_job(TwinFinish), &[3]).is_err());
            state(p, C::for_job(TwinHawk), &[])?;
        }
        for t in (10..400).step_by(10) {
            owner.update(t, &Default::default(), None)?;
            peer.update(t, &Default::default(), None)?;
            if !owner.objects.instances.is_empty() {
                break;
            }
        }
        assert_eq!(owner.objects.instances.len(), 2);
        assert!(peer.objects.instances.is_empty());
        let mut out = vec![];
        owner.objects.publish_creations(seat, &mut out)?;
        owner.objects.publish_creations(seat, &mut out)?;
        assert_eq!(out.len(), 2);
        let first = StationaryObjectPacket::<6>::decode_body(&out[0].body)?;
        let second = StationaryObjectPacket::<7>::decode_body(&out[1].body)?;
        assert_eq!(first.data[..4], 613i32.to_le_bytes());
        assert_eq!(second.data[6], 4);
        assert!(!peer.receive_skill_object(second.clone(), seat, 200)?);
        assert!(!peer.receive_skill_object(first.clone(), 1 - seat, 200)?);
        let mut bad = first.clone();
        bad.data[1] ^= 1;
        assert!(!peer.receive_skill_object(bad, seat, 200)?);
        assert!(peer.receive_skill_object(first.clone(), seat, 200)?);
        assert!(!peer.receive_skill_object(first.clone(), seat, 200)?);
        assert!(peer.receive_skill_object(second, seat, 200)?);
        let mut echo = vec![];
        peer.objects.publish_creations(seat, &mut echo)?;
        assert!(echo.is_empty());
        let start = owner.runtime.resources.now_ms;
        let mut samples = Vec::new();
        let mut fade = false;
        for t in (start + 10..start + 1500).step_by(10) {
            owner.objects.advance(t, owner.runtime.position(), true)?;
            for o in &owner.objects.instances {
                if o.definition.index == 22273 {
                    let left = 613 - o.motion.elapsed_ms(t);
                    if (1..100).contains(&left) {
                        assert_eq!(i32::from(o.motion.opacity()), left * 255 / 100);
                        fade = true;
                    }
                }
                o.draw_twin_footprint(t, |_, frame| {
                    if samples.last() != Some(&frame.position) {
                        samples.push(frame.position);
                    }
                    Ok(())
                })?;
            }
        }
        assert!(fade && !samples.is_empty());
        assert!(owner.objects.instances.is_empty());
        peer.objects.receive_destroy(first.identity)?;
        peer.objects
            .advance(start + 1490, peer.runtime.position(), true)?;
        state(&mut peer, C::Standing, &[])?;
        state(&mut peer, C::for_job(TwinHawk), &[])?;
        assert!(!peer.receive_skill_object(first.clone(), seat, start + 1490)?);
        peer.leave_room_objects(start + 1500)?;
        // DungeonScene::change_room 经 place_in_room 在新房放置时换表，保留已登记的随行物件。
        peer.objects.reset_with_followers(OWNER, [400, 300]);
        peer.objects.install_scene(OWNER, true, [].into());
        assert!(peer.objects.instances.is_empty());
        assert!(!peer.receive_skill_object(first.clone(), seat, start + 1500)?);
        state(&mut peer, C::for_job(TwinHawk), &[])?;
        assert!(peer.receive_skill_object(first, seat, start + 1500)?);
    }
    Ok(())
}

/// 第二段只吸附能移动的成功接触目标，普通中断解除目标关系，变身状态保持到退场。
#[test]
fn at_ranger_twin_chain_release() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 1, false, true)?;
    state(&mut p, C::for_job(TwinStart), &[])?;
    state(&mut p, C::Standing, &[])?;
    let s = &mut p
        .runtime
        .skills
        .skills
        .get_mut(&ID)
        .unwrap()
        .data
        .static_data;
    s[5..=7].copy_from_slice(&[410, 211, 70]);
    state(&mut p, C::for_job(TwinThrow), &[0])?;
    state(&mut p, C::for_job(TwinThrow), &[1])?;
    let target = [0x211, 12];
    let [x, y, z] = p.runtime.position();
    p.twin_contact(target, [x + 150, y, z], false);
    assert!(p.suction(target).is_none());
    p.twin_contact(target, [x + 150, y, z], true);
    assert_eq!(
        p.suction(target).unwrap().movement,
        Some(([x + 70, y - 1], [410, 211]))
    );
    state(&mut p, C::Standing, &[])?;
    assert!(p.suction(target).is_none());
    assert!(p.runtime.common_skills.active(ID));
    state(&mut p, C::for_job(TwinFinish), &[0])?;
    state(&mut p, C::Standing, &[])?;
    assert!(!p.runtime.common_skills.active(ID));
    Ok(())
}

/// 普通导师与阿尔伯特分开取上限。觉醒位由角色档案提供，绝不把 94、100 写入普通转职列。
#[test]
fn at_ranger_twin_learning() -> Result<()> {
    use crate::skill::learning::*;
    use dnf_protocol::{Character, skill::SkillInfo};
    let a = archive()?;
    let mut ch = Character {
        slot: 0,
        name: String::new(),
        job: 5,
        growth: 0x11,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    let mut info = SkillInfo {
        sp: 100,
        ..Default::default()
    };
    for (id, limit) in [(94, 10), (100, 20)] {
        let data = load(&a, 5, id)?;
        assert_eq!(teacher_limit(&data, 1), None);
        assert_eq!(teacher_limit(&data, 0x11), Some(limit));
        ch.growth = 1;
        assert_eq!(maximum(&data, id, &ch), Ok(0));
        ch.growth = 0x11;
        assert_eq!(maximum(&data, id, &ch), Ok(limit));
        if id == 100 {
            assert_eq!(prepare(&data, id, &ch, &info).unwrap_err(), 13060);
            info.skills.extend([[0, 6, 5], [1, 32, 1], [2, 35, 5]]);
        }
        assert_eq!(prepare(&data, id, &ch, &info).unwrap().level, 1);
        let pvp = load_for_mode(&a, 5, id, 4)?;
        assert_ne!(pvp.level_info, data.level_info);
    }
    for id in [2, 11, 40, 42] {
        let data = load(&a, 5, id)?;
        assert!(steal_offered(&a, 5, id)?);
        assert_eq!(steal_limit(&data, 0x11).is_some(), id != 11);
        assert_eq!(teacher_limit(&data, 0x11).is_some(), id == 11);
    }
    Ok(())
}

/// 上旋踢发动组提前释放和按至原片结束应走两种起跳速度。再按 6 走锁链派生，不重复扣蓝。
#[test]
fn at_ranger_twin_hold_and_throw() -> Result<()> {
    let a = archive()?;
    let sd = Document::parse(&a.read("data/skill/gunner.sd")?)?;
    for full in [true, false] {
        let mut p = actor(&a, 1, false, full)?;
        let data = &mut p.runtime.skills.skills.get_mut(&ID).unwrap().data;
        data.static_data[2..=4].copy_from_slice(&[2123, 4234, 6345]);
        for (i, value) in [92, 83, 72].into_iter().enumerate() {
            data.level_info[i][0] = value;
        }
        state(&mut p, C::for_job(TwinStart), &[])?;
        let changes = p
            .runtime
            .common_skills
            .timed_statuses(0)
            .find(|v| v.0 == ID)
            .unwrap()
            .2;
        assert_eq!(
            changes
                .iter()
                .map(|c| (c.kind, c.value as i32))
                .collect::<Vec<_>>(),
            [(10, 92), (11, 83), (27, 72)]
        );
        state(&mut p, C::Standing, &[])?;
        let mp = p.usage.mp.value;
        step(&mut p, 10, Some(1), &[])?;
        assert_eq!(p.runtime.action.state.job::<G>(), Some(TwinSomersault));
        assert_eq!(p.runtime.skills.skills[&3].cool_time_duration_ms, 2123);
        let mut t = 10;
        while t < 1000 && p.runtime.action.first_state_argument == Some(0) {
            t += 10;
            step(&mut p, t, full.then_some(1), &[])?;
        }
        assert_eq!(p.runtime.action.first_state_argument, Some(1));
        let name = if full {
            "tb sumersault max z velocity"
        } else {
            "tb sumersault min z velocity"
        };
        assert_eq!(p.runtime.physics.axes[2].velocity, sd.int(name)? as f32);
        assert!(p.usage.mp.value >= mp);
        settle(&mut p, &mut t)?;
        t += 10;
        let mp = p.usage.mp.value;
        step(&mut p, t, Some(2), &[])?;
        assert_eq!(p.runtime.action.state.job::<G>(), Some(TwinThrow));
        assert_eq!(p.runtime.skills.skills[&6].cool_time_duration_ms, 4234);
        for _ in 0..80 {
            t += 10;
            let press = t % 40 == 0;
            let slot = (press && full).then_some(2);
            step(
                &mut p,
                t,
                slot,
                if press && !full { &[Key::Attack] } else { &[] },
            )?;
            if p.runtime.action.first_state_argument == Some(1) {
                break;
            }
        }
        assert_eq!(p.runtime.action.state.job::<G>(), Some(TwinThrow));
        assert_eq!(p.runtime.action.first_state_argument, Some(1));
        assert!(p.usage.mp.value >= mp);
        settle(&mut p, &mut t)?;
        step(&mut p, t + 10, Some(3), &[])?;
        assert_eq!(p.runtime.action.state.job::<G>(), Some(TwinHawk));
        assert_eq!(p.runtime.skills.skills[&7].cool_time_duration_ms, 6345);
    }
    Ok(())
}

/// 四段普通刀刃必须由 Z 连按进入，末段中途更换 ATK 的 L12 也要随当前角色的等级列改变。
#[test]
fn at_ranger_twin_knife_continue() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 1, false, false)?;
    p.runtime
        .skills
        .skills
        .get_mut(&ID)
        .unwrap()
        .data
        .level_info[12][0] = 2836;
    let final_hit = damage(&p.runtime, &mut p.skill_environment.modifier, 12)?;
    state(&mut p, C::for_job(TwinStart), &[])?;
    state(&mut p, C::Standing, &[])?;
    let mut phases = BTreeSet::new();
    for t in (10..2800).step_by(10) {
        step(
            &mut p,
            t,
            None,
            if t % 60 == 10 { &[Key::Skill] } else { &[] },
        )?;
        if p.runtime.action.state.job::<G>() == Some(TwinKnife) {
            phases.insert(p.runtime.action.first_state_argument.unwrap());
            if phases.len() == 4 && p.runtime.resources.motions.attack.damage == final_hit as f32 {
                return Ok(());
            }
        }
    }
    anyhow::bail!("missing knife continuation {phases:?}");
}

/// 用同一套女枪动作分别取地下城、决斗场固定攻击。奔跑与起手没有强制霸体，四个派生使用自身 ANI。
#[test]
fn at_ranger_twin_dash_air_and_protection() -> Result<()> {
    let a = archive()?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for pvp in [false, true] {
        let mut p = actor(&a, 3, false, pvp)?;
        if pvp {
            let before = p.runtime.skills.skills[&ID].data.level_info.clone();
            p.install_pvp_skills(&a, &table, &[])?;
            assert_ne!(p.runtime.skills.skills[&ID].data.level_info, before);
        }
        state(&mut p, C::for_job(TwinStart), &[])?;
        assert_eq!(p.runtime.resources.motions.frame_damage_type(), 0);
        let mut now = 10;
        for (action, col, obj) in [
            (TwinDashKnife, 7, None),
            (TwinDashGun, 15, Some((22276, 4))),
            (TwinJumpKnife, 19, None),
            (TwinJumpGun, 16, Some((22277, 2))),
        ] {
            state(&mut p, C::Standing, &[])?;
            if matches!(action, TwinDashGun | TwinDashKnife) {
                state(&mut p, C::Running, &[])?;
                assert_eq!(p.runtime.resources.motions.frame_damage_type(), 0);
            } else {
                p.runtime.physics.axes[2].position = 160.;
                state(
                    &mut p,
                    C::Jump,
                    &JumpPhase::Airborne.arguments(JumpMode::Normal, 0),
                )?;
            }
            let expect = damage(&p.runtime, &mut p.skill_environment.modifier, col)?;
            state(&mut p, C::for_job(action), &[])?;
            assert_eq!(p.runtime.hit_damage_type(), 1);
            if let Some((index, count)) = obj {
                let mut ids = BTreeSet::new();
                for _ in 0..140 {
                    for o in &p.objects.instances {
                        if o.definition.index == index {
                            assert_eq!(o.attack.as_ref().unwrap().damage, expect as f32);
                            ids.insert(o.id);
                        }
                    }
                    if ids.len() == count {
                        break;
                    }
                    now += 10;
                    step(&mut p, now, None, &[])?;
                }
                assert_eq!(ids.len(), count, "missing OBJ {index}");
            } else {
                assert_eq!(p.runtime.resources.motions.attack.damage, expect as f32);
            }
            p.runtime.physics.axes[2].position = 0.;
            state(&mut p, C::Standing, &[])?;
            assert_eq!(p.runtime.hit_damage_type(), 0);
        }
        state(&mut p, C::for_job(TwinFinish), &[0])?;
        assert_eq!(p.runtime.hit_damage_type(), 1);
        state(&mut p, C::Damage, &[4, 2, 0, 0, 0])?;
        assert!(!p.runtime.common_skills.active(ID));
        assert!(
            p.effects
                .animations
                .iter()
                .filter(|e| e.path.starts_with(ROOT))
                .all(|e| !e.attached)
        );
    }
    Ok(())
}

/// S11 限制普通发数。真实按键超出限额后切到末发，末发两弹各自受 L14 控制。
#[test]
fn at_ranger_twin_rapid_limit() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 1, false, true)?;
    let data = &mut p.runtime.skills.skills.get_mut(&ID).unwrap().data;
    data.static_data[11] = 2;
    data.level_info[14][0] = 3521;
    let ordinary = damage(&p.runtime, &mut p.skill_environment.modifier, 13)?;
    let last = damage(&p.runtime, &mut p.skill_environment.modifier, 14)?;
    state(&mut p, C::for_job(TwinStart), &[])?;
    state(&mut p, C::Standing, &[])?;
    let mut objects = BTreeMap::new();
    for t in (10..2500).step_by(10) {
        step(
            &mut p,
            t,
            None,
            if matches!(t, 10 | 270 | 530) {
                &[Key::Attack]
            } else {
                &[]
            },
        )?;
        for o in &p.objects.instances {
            if o.definition.index == 22275 {
                objects.insert(o.id, o.attack.as_ref().unwrap().damage as i32);
            }
        }
    }
    assert_eq!(
        objects.into_values().collect::<Vec<_>>(),
        vec![ordinary, ordinary, last, last]
    );
    assert_eq!(p.runtime.action.state, C::Standing);
    assert!(p.objects.instances.is_empty());
    Ok(())
}

/// 70A120 只附加本机刀光。动作结束和换房分别回收短命图形，客户端不能重新做一次攻击。
#[test]
fn at_ranger_twin_independent_graphics() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 1, false, true)?;
    let bounds = crate::collision::CollisionBox {
        origin: [200., 300., 70.],
        size: [12., 18., 14.],
    };
    state(&mut p, C::for_job(TwinStart), &[])?;
    state(&mut p, C::Standing, &[])?;
    state(&mut p, C::for_job(TwinThrow), &[0])?;
    p.draw_contact_effect(bounds, 320, true)?;
    assert!(p.objects.effects.is_empty());
    p.particles.configure(
        crate::particle_quality::EffectFrame {
            local_owner: true,
            ..Default::default()
        },
        &Default::default(),
    );
    let seed = p.runtime.damage.random.borrow().seed;
    p.draw_contact_effect(bounds, 320, false)?;
    assert!(p.objects.effects.is_empty());
    p.draw_contact_effect(bounds, 320, true)?;
    assert_eq!(p.runtime.damage.random.borrow().seed, seed);
    let fx = p
        .objects
        .effects
        .last()
        .context("missing local blade impact")?;
    assert_eq!(fx.map_layer(), dnf_pvf::town::Layer::Cover);
    assert!(fx.independent && fx.path.ends_with("/knifehit.ani"));
    assert_eq!(fx.position, bounds.center());
    assert!(fx.animation.rotation.abs() <= std::f32::consts::FRAC_PI_4);
    state(&mut p, C::Standing, &[])?;
    let mut t = 10;
    step(&mut p, t, None, &[Key::Attack])?;
    let mut muzzle = false;
    for _ in 0..90 {
        t += 20;
        step(&mut p, t, None, &[])?;
        muzzle |= p
            .objects
            .effects
            .iter()
            .any(|e| e.independent && e.path.ends_with("/gunshoot.ani"));
    }
    assert!(muzzle);
    assert!(
        p.objects
            .effects
            .iter()
            .all(|e| !e.path.contains("/attwingunblade/"))
    );
    Ok(())
}

/// 708D8F 不依本机按键间隔拦截 1A。两个到达同帧的追加射击仍分配各自的 15 身份。
#[test]
fn at_ranger_twin_compressed_notifications() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 3, true, true)?;
    p.runtime
        .skills
        .skills
        .get_mut(&ID)
        .unwrap()
        .data
        .static_data[11] = 3;
    state(&mut p, C::for_job(TwinStart), &[])?;
    state(&mut p, C::Standing, &[])?;
    state(&mut p, C::for_job(TwinGun), &[0])?;
    let effect = SkillEffectPacket {
        identity: OWNER,
        skill: 100,
        data: [0],
    };
    let mut shot = StationaryObjectPacket {
        identity: [dnf_protocol::peer::passive_network(0), 0],
        owner: Some(OWNER),
        index: 22275,
        parameter: damage(&p.runtime, &mut p.skill_environment.modifier, 13)?,
        position: [461, 300, 90],
        direction: true.into(),
        data: [],
    };
    for n in 1..=3 {
        shot.identity[1] = n;
        assert!(p.receive_skill_effect(effect.clone())?);
        assert!(!p.receive_skill_object(shot.clone(), 1, 0)?);
        assert!(p.receive_skill_object(shot.clone(), 0, 0)?);
        assert!(!p.receive_skill_object(shot.clone(), 0, 0)?);
    }
    shot.identity[1] = 4;
    assert!(!p.receive_skill_object(shot, 0, 0)?);
    assert_eq!(p.received_twin_objects().count(), 3);
    let mut events = vec![];
    p.objects.publish_creations(0, &mut events)?;
    assert!(events.is_empty());
    p.leave_room_objects(10)?;
    assert_eq!(p.received_twin_objects().count(), 0);
    Ok(())
}

/// 观察席只收到 04 轴速度与 1A 扣发。反向、纵移和换手时，主体及两条附层跟随同一步态。
#[test]
fn at_ranger_twin_walk_peer() -> Result<()> {
    use dnf_protocol::peer::{MotionPacket, ObjectMessage};
    let a = archive()?;
    let path = "map/lorien/s2.map";
    let map = crate::world::CNRDMap::load(&a, path, &dnf_pvf::town::Map::parse(&a.read(path)?)?)?;
    let delay = Document::parse(&a.read("data/skill/gunner.sd")?)?.int("tb attack gun shoot delay")?;
    for right in [true, false] {
        let mut p = actor(&a, 3, true, right)?;
        p.runtime.physics.locally_controlled = false;
        state(&mut p, C::for_job(TwinStart), &[])?;
        state(&mut p, C::Standing, &[])?;
        state(&mut p, C::for_job(TwinGun), &[0])?;
        let sign = if right { 1. } else { -1. };
        let mut motion = None;
        for (now, dx, dy, pose) in [
            (1, 5., 0., 0),
            (2, 60., 0., 1),
            (42, -60., 0., 2),
            (52, 0., 60., 2),
            (62, 0., 0., 0),
        ] {
            let packet = MotionPacket {
                object: OWNER,
                owner: OWNER,
                room: [0; 2],
                position: [400., 300., 0.],
                velocity: [sign * dx, dy, 0.],
                acceleration: [0; 3],
                remaining: [0; 3],
                direction: right as u8,
            };
            assert!(p.receive_object(ObjectMessage::Motion(packet), 0, &map, &mut motion)?);
            p.update(now, &Default::default(), None)?;
            assert_eq!(p.runtime.resources.motions.getCurrentAnimation().unwrap().0.index, 74 + pose);
            for (base, layer) in [("walkshoot/atbody", 2), ("attwingunblade/attackgun", 1)] {
                let suffix = format!("{base}{}.ani", GUN_POSES[pose]);
                assert!(p.effects.animations.iter().any(|v| {
                    v.attached && v.layer == layer && v.path.ends_with(&suffix)
                }), "{suffix}");
            }
        }
        assert!(p.receive_skill_effect(SkillEffectPacket {
            identity: OWNER,
            skill: 100,
            data: [0],
        })?);
        let fire = 62 + delay;
        p.update(fire, &Default::default(), None)?;
        let muzzle = p.objects.effects.iter().find(|v| v.path.ends_with("/gunshoot.ani"))
            .context("missing twin muzzle")?;
        assert_eq!(muzzle.position, [400 + if right { 57 } else { -57 }, 300, 106]);
        assert!(p.objects.instances.is_empty());
        // 两份静止 ANI 都只有一帧。透明度降到零时不卸下身体线条，枪身也必须继续显示。
        for dt in [100, 130] {
            p.update(fire + dt, &Default::default(), None)?;
            assert_eq!(p.runtime.resources.motions.getCurrentAnimation().unwrap().0.index, 80);
            for (suffix, layer) in [("/atbodyrightstay.ani", 2), ("/attackgunrightstay.ani", 1)] {
                let fx = p.effects.animations.iter().find(|v| v.path.ends_with(suffix))
                    .with_context(|| format!("missing {suffix}"))?;
                assert!(fx.attached && fx.layer == layer, "{suffix} {dt}ms");
                if layer == 2 {
                    assert_eq!(fx.alpha.map(|a| a > 0), Some(dt < 130));
                }
            }
        }
        state(&mut p, C::Standing, &[])?;
        assert!(!p.effects.animations.iter().any(|v| v.attached &&
            (v.path.contains("/walkshoot/atbody") || v.path.contains("/attwingunblade/attackgun"))));
    }
    Ok(())
}
