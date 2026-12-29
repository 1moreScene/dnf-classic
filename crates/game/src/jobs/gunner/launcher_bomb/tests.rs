//! 以真实输入、角色时钟、预警和物件推进复核 SKL 消费者。
use super::*;
use crate::{
    character::input::LogicalKey, input::BindingInputContext, jobs::player::PlayerCharacter,
};

/// 与游戏一致的枪炮师装配，双方各自加载 CHR、SKL、OBJ、PTL。
fn player(a: &Archive, id: i32, level: u8, remote: bool, right: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 2, [600., 300., 0.], 3, 0, 60, 2)?;
    p.runtime.network_identity = Some([0x111, 10000]);
    p.skill_environment.network_identity = p.runtime.network_identity;
    p.runtime.controlling = !remote;
    p.objects
        .install_scene([0x111, 10000], remote, Arc::from([]));
    p.install_skills(a, &[[12, 5], [39, 5], [40, 5], [id as u8, level]])?;
    p.runtime.skill_input.entries[0] = Some(id);
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.update(0, &Default::default(), None)?;
    if !remote {
        assert_eq!(p.shortcut_status(id, 0).reason, Some("materials"));
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 10,
                ..Default::default()
            });
    }
    Ok(p)
}

/// 保存按键边沿，允许方向键与发动键组共存。
fn frame(
    p: &mut PlayerCharacter,
    dev: &mut BindingInputContext,
    t: i32,
    keys: &[LogicalKey],
    shortcut: bool,
) -> Result<()> {
    use LogicalKey::*;
    let bindings = &mut p.skill_environment.bindings;
    for k in [Up, Down, Left, Right, Skill] {
        dev.primary
            .set_key(bindings.keys[&(k as i32)].key, keys.contains(&k));
    }
    dev.primary.set_key(bindings.shortcuts[0], shortcut);
    let held = bindings.sample(dev, &mut p.runtime, true);
    p.update(t, &held, None)?;
    p.apply_local_notifications()
}

/// 原始等级与改动后的等级和静态列均须经过真实选择位置、两次攻击和注销。
#[test]
fn gunner_launcher_bomb_uranium() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (level, right) in [(1, true), (3, false)] {
        let mut p = player(&a, URANIUM, level, false, right)?;
        let mut dev = BindingInputContext::default();
        let s = p.runtime.skills.skills.get_mut(&URANIUM).unwrap();
        if level == 3 {
            for (i, v) in [3105, 421, 44, 3200, 92, 420, 1007].into_iter().enumerate() {
                s.data.level_info[i][2] = v;
            }
            s.data.static_data[3] = 74;
        }
        let direct = s.fixed_damage(6, None);
        let blast = s.fixed_damage(0, None);
        let cols = [1, 2, 3, 4, 5].map(|i| s.level_data(i, s.level, None));
        let dx = s.static_data(3, None);
        let mut contact = false;
        let mut cloud = false;
        let mut warning = false;
        let mut target = None;
        for t in (1..=5001).step_by(10) {
            let dirs = if (31..251).contains(&t) {
                if right {
                    [LogicalKey::Right, LogicalKey::Up]
                } else {
                    [LogicalKey::Left, LogicalKey::Down]
                }
            } else {
                [LogicalKey::Up, LogicalKey::Down]
            };
            frame(
                &mut p,
                &mut dev,
                t,
                if (31..251).contains(&t) { &dirs } else { &[] },
                t == 1,
            )?;
            p.advance_particles(&a)?;
            if t == 1 {
                assert_eq!(
                    p.runtime.cursor_position(),
                    Some([600 + if right { dx } else { -dx }, 300])
                );
                assert_eq!(
                    p.skill_environment.inventory.take_request().unwrap()[0].amount,
                    1
                );
            }
            if let Some(pos) = p.runtime.cursor_position() {
                target = Some(pos);
            }
            for o in &p.objects.instances {
                if o.definition.index == 48012 {
                    let [x, y] = target.unwrap();
                    assert_eq!(o.position(), [x, y, 0]);
                    assert!(if right {
                        x > 600 + dx && y < 300
                    } else {
                        x < 600 - dx && y > 300
                    });
                    warning = true;
                    continue;
                }
                assert_eq!(o.definition.index, 22206);
                let atk = o.attack.as_ref().unwrap();
                if atk.damage == direct as f32 {
                    contact |= !o.attack_boxes().is_empty();
                } else {
                    assert_eq!(atk.damage, blast as f32);
                    let st = &atk.active_status[0];
                    assert_eq!(st.status, 6);
                    assert_eq!(st.probability, cols[0] as f32 * 0.1);
                    assert_eq!(
                        [st.level, st.duration, st.parameters[0]],
                        [cols[1], cols[2], cols[3]]
                    );
                    if !cloud && !o.attack_boxes().is_empty() {
                        let scale = cols[4] as f32 * 0.0025;
                        let ani = dnf_pvf::ani::Animation::parse(&a.read(o.animation_path())?)?;
                        let clip = crate::animation::AnimationClip::from_animation(&ani)?;
                        let frame = o.animation.as_ref().unwrap().frame.unwrap();
                        let expected = clip.frames[frame]
                            .attack_boxes
                            .iter()
                            .map(|bounds| {
                                bounds.map(|v| crate::physics::round_coordinate(v as f32 * scale))
                            })
                            .collect::<Vec<_>>();
                        assert_eq!(o.attack_boxes(), expected);
                        let normal = o
                            .attached
                            .iter()
                            .find(|a| a.path.ends_with("/cloud_normal.ani"))
                            .context("缺失普通云层")?;
                        assert_eq!(normal.clock.flip_type, Some(1));
                        assert_eq!(normal.scale, scale);
                        cloud = true;
                    }
                }
            }
        }
        assert!(
            warning && contact && cloud,
            "warning={warning} direct={contact} cloud={cloud}"
        );
        assert!(p.objects.instances.is_empty());
        assert!(p.runtime.cursor_position().is_none());
    }
    Ok(())
}

/// 拔枪前松键只缩短飞行；持有到上限后自动分离。子弹爆炸才开放攻击。
#[test]
fn gunner_launcher_bomb_stinger() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (level, hold) in [(1, true), (3, false)] {
        let mut p = player(&a, STINGER, level, false, hold)?;
        let mut dev = BindingInputContext::default();
        let s = p.runtime.skills.skills.get_mut(&STINGER).unwrap();
        if !hold {
            s.data.static_data[2] = 180;
            s.data.static_data[4] = 3;
            for (i, v) in [187, 1731, 345].into_iter().enumerate() {
                s.data.level_info[i][2] = v;
            }
        }
        let pct = s.attack_percent(0, None);
        let base = s.fixed_damage(1, None) * 100 / pct;
        let lift = s.level_data(2, s.level, None);
        let count = s.static_data(4, None);
        let limit = s.static_data(if hold { 3 } else { 2 }, None);
        let mut start = None;
        let mut split = None;
        let mut hits = BTreeSet::new();
        let mut smoke = vec![];
        for t in (1..=5001).step_by(10) {
            frame(&mut p, &mut dev, t, &[], t == 1 || hold && t < 1500)?;
            p.advance_particles(&a)?;
            if t == 1 {
                assert_eq!(p.runtime.action.state, state());
                assert_eq!(
                    p.skill_environment.inventory.take_request().unwrap()[0].amount,
                    1
                );
            }
            for o in &p.objects.instances {
                if o.definition.index == 22240 {
                    let first = *start.get_or_insert(t) == t;
                    o.draw_stinger_footprint(0, t, |_, _| anyhow::bail!("低效果不应绘制尾烟"))?;
                    o.draw_stinger_footprint(if hold { 2 } else { 1 }, t, |_, f| {
                        assert!(f.path.contains("/stinger/smoke"));
                        if first {
                            assert_eq!(f.animation.rotation.to_bits(), 0x3f48_f5c3);
                        }
                        if !smoke.contains(&f.position) {
                            assert_ne!(o.received_state, Some(3));
                            smoke.push(f.position);
                        }
                        Ok(())
                    })?;
                    if o.received_state == Some(3) {
                        split.get_or_insert(t);
                    }
                    assert!(!o.attack_enabled);
                    continue;
                }
                assert_eq!(o.definition.index, 22241);
                assert!(split.is_some());
                assert_eq!(o.attack_enabled, o.received_state == Some(3));
                let atk = o.attack.as_ref().unwrap();
                assert_eq!(atk.damage, base as f32);
                assert_eq!(atk.damage_bonus, pct - 100);
                assert_eq!(atk.lift_up, lift);
                if o.attack_enabled && !o.attack_boxes().is_empty() {
                    hits.insert(o.id);
                }
            }
        }
        assert_eq!(split.context("未分离")? - start.context("未发射")?, limit);
        assert_eq!(hits.len(), count as usize);
        assert!(smoke.len() > 1);
        let d = crate::character::action_effects::CNDrawTail::distance(smoke[0], smoke[1]);
        // 87F570 各轴先截断，投影后再取整。
        let spacing = if hold { 22 } else { 33 };
        assert!((d - spacing).abs() <= 2, "{d} {smoke:?}");
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}

/// 控制端的 05/15/17 逐帧进入观察席。错误席位、截断包、重复包都不产生额外实例。
#[test]
fn gunner_launcher_bomb_peer() -> Result<()> {
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, ObjectMessage, SET_STATE, WarningChild,
    };
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (id, right) in [
        (URANIUM, true),
        (URANIUM, false),
        (STINGER, true),
        (STINGER, false),
    ] {
        let mut me = player(&a, id, 1, false, right)?;
        let mut other = player(&a, id, 1, true, right)?;
        if id == STINGER {
            // 观察席的角色运动 04 可落后于 05，发射时人物坐标不一定相同。
            other.runtime.physics.axes[0].position += 1.;
            other.runtime.physics.axes[1].position -= 1.;
        }
        let mut dev = BindingInputContext::default();
        let mut creates = Vec::new();
        let mut destroyed = 0;
        let mut seen = false;
        for t in (1..=5001).step_by(10) {
            dev.primary
                .set_key(me.skill_environment.bindings.shortcuts[0], t == 1);
            let held = me
                .skill_environment
                .bindings
                .sample(&mut dev, &mut me.runtime, true);
            me.update(t, &held, None)?;
            other.update(t, &Default::default(), None)?;
            let mut out = vec![];
            me.apply_notifications(Some(&mut out))?;
            me.objects.publish_creations(2, &mut out)?;
            out.extend(me.objects.take_messages());
            me.objects.publish_removals(&mut out)?;
            let mut echoes = vec![];
            other.objects.publish_creations(2, &mut echoes)?;
            echoes.extend(other.objects.take_messages());
            assert!(echoes.is_empty(), "观察席自行产生物件通知 {echoes:?}");
            for msg in out {
                if msg.opcode == CREATE_PASSIVE_OBJECT {
                    if id == URANIUM && !creates.is_empty() {
                        let pkt = WarningChild::decode(&msg.body)?;
                        assert!(other.receive_source_warning_child(&pkt, t)?);
                        assert!(!other.receive_source_warning_child(&pkt, t)?);
                    } else {
                        // 在出手 05 和首个 15 之间改变等级列，接收席仍应按出手快照校验。
                        if creates.is_empty() {
                            let s = other.runtime.skills.skills.get_mut(&id).unwrap();
                            s.data.level_info[0][0] += 100;
                            if id == STINGER {
                                assert_ne!(me.runtime.position(), other.runtime.position());
                                let sent = Packet::decode_particle(&msg.body)?;
                                let mut bad = sent.clone();
                                bad.motion.first[0][0] += 1;
                                assert!(!other.receive_launcher_bomb(&bad.encode_particle()?, 2)?);
                                let mut bad = sent.clone();
                                bad.motion.gravity += 1;
                                assert!(!other.receive_launcher_bomb(&bad.encode_particle()?, 2)?);
                                let mut bad = sent;
                                bad.motion.right = !bad.motion.right;
                                assert!(!other.receive_launcher_bomb(&bad.encode_particle()?, 2)?);
                            }
                        }
                        assert!(!other.receive_launcher_bomb(&msg.body, 1)?);
                        assert!(!other.receive_launcher_bomb(&msg.body[..msg.body.len() - 1], 2)?);
                        assert!(
                            other.receive_launcher_bomb(&msg.body, 2)?,
                            "{id} at {t} {creates:?}"
                        );
                        assert!(!other.receive_launcher_bomb(&msg.body, 2)?);
                    }
                    let obj = other.objects.instances.last().unwrap();
                    if id == STINGER {
                        let sent = Packet::decode_particle(&msg.body)?;
                        assert_eq!(obj.motion.spawn.position, sent.motion.position.map(|n| n as f32));
                    }
                    assert!(obj.particle_creation.is_none() && obj.stationary_creation.is_none());
                    creates.push(obj.definition.index);
                } else if matches!(msg.opcode, SET_STATE | DESTROY_OBJECT) {
                    let obj =
                        ObjectMessage::decode(&msg, [0, 0], [0x111, 10000], |_| None)?.unwrap();
                    match obj {
                        ObjectMessage::State(s) if s.network_id == 0x111 => {
                            other.receive_state(&StateRequest {
                                state: CharacterState::from_native(s.state.into()),
                                arguments: s.arguments,
                                priority: 1,
                                sent: true,
                            })?;
                        }
                        ObjectMessage::State(s) => other.objects.receive_object_state(&s, t)?,
                        ObjectMessage::Destroy(key) => {
                            other.objects.receive_destroy(key)?;
                            destroyed += 1;
                        }
                        _ => unreachable!(),
                    }
                }
            }
            for obj in &other.objects.instances {
                if obj.attack_enabled
                    && !obj.attack_boxes().is_empty()
                    && matches!(obj.definition.index, 22206 | 22241)
                {
                    seen = true;
                }
            }
        }
        assert!(seen);
        if id == STINGER {
            assert_eq!(creates, [22240, 22241, 22241, 22241, 22241]);
        } else {
            assert_eq!(creates, [48012, 22206]);
        }
        assert_eq!(destroyed, creates.len());
        assert!(other.objects.instances.is_empty());
    }
    Ok(())
}

/// 受击在发射前撤销准星和武器，换房后清除物件的分离及接收资格。
#[test]
fn gunner_launcher_bomb_interrupt() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for id in [URANIUM, STINGER] {
        for room in [true, false] {
            let mut p = player(&a, id, 1, false, true)?;
            let mut dev = BindingInputContext::default();
            frame(&mut p, &mut dev, 1, &[], true)?;
            frame(&mut p, &mut dev, 41, &[], true)?;
            assert_eq!(p.runtime.cursor_position().is_some(), id == URANIUM);
            if room {
                p.leave_room_objects(42)?;
            } else {
                p.receive_state(&StateRequest {
                    state: CharacterState::Damage,
                    arguments: vec![4, 2, 0, 0, 0],
                    priority: 1,
                    sent: true,
                })?;
            }
            assert!(p.runtime.cursor_position().is_none());
            for t in (51..2001).step_by(10) {
                frame(&mut p, &mut dev, t, &[], false)?;
                assert!(p.objects.instances.is_empty());
            }
        }
    }
    Ok(())
}

/// 出手后的受击必须让母弹在最短飞行时间分离。量子爆弹继续使用预警已保存的目标。
#[test]
fn gunner_launcher_bomb_fired_interrupt() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for id in [URANIUM, STINGER] {
        let mut p = player(&a, id, 1, false, true)?;
        let mut dev = BindingInputContext::default();
        let mut fired = None;
        let mut split = None;
        let mut exploded = BTreeSet::new();
        for t in (1..=5001).step_by(10) {
            frame(&mut p, &mut dev, t, &[], t < 1300)?;
            if fired.is_none()
                && p.objects
                    .instances
                    .iter()
                    .any(|o| matches!(o.definition.index, 48012 | 22240))
            {
                fired = Some(t);
                p.receive_state(&StateRequest {
                    state: CharacterState::Damage,
                    arguments: vec![4, 2, 0, 0, 0],
                    priority: 1,
                    sent: true,
                })?;
                assert!(p.runtime.cursor_position().is_none());
            }
            for o in &p.objects.instances {
                if o.definition.index == 22240 && o.received_state == Some(3) {
                    split.get_or_insert(t);
                }
                if (o.definition.index == 22241 && o.received_state == Some(3))
                    || o.animation_path().ends_with("/cloud_dodge.ani")
                {
                    exploded.insert(o.id);
                }
            }
        }
        let fired = fired.context("未触发出手后打断")?;
        if id == STINGER {
            let s = &p.runtime.skills.skills[&id];
            assert_eq!(
                split.context("打断后未分离")? - fired,
                s.static_data(2, None)
            );
            assert_eq!(exploded.len(), s.static_data(4, None) as usize);
        } else {
            assert_eq!(exploded.len(), 1);
        }
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}

/// 决斗场 45 选点取覆盖列，75 只替换等级表，原地下城静态分离时长保持不变。
#[test]
fn gunner_launcher_bomb_pvp() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for id in [URANIUM, STINGER] {
        let mut p = player(&a, id, 1, false, true)?;
        p.install_pvp_skills(&a, &table, &[])?;
        let s = &p.runtime.skills.skills[&id];
        assert_eq!(s.start_cool_time_ms(-1), 15000);
        let r = &p.runtime;
        let m = &mut p.skill_environment.modifier;
        if id == URANIUM {
            assert_eq!([2, 4, 5].map(|i| s.static_data(i, None)), [300, 800, 400]);
            let (head, data) = Bombs::warning_data(r, m, 510, 270)?;
            assert_eq!(head.position, [510, 270, 400]);
            assert_eq!(u16::from_le_bytes([data[5], data[6]]), 288);
            assert_eq!(
                i32::from(u16::from_le_bytes([data[1], data[2]])),
                s.fixed_damage(6, Some(m))
            );
            assert_eq!(
                i32::from(u16::from_le_bytes([data[3], data[4]])),
                s.fixed_damage(0, Some(m))
            );
        } else {
            assert_eq!([2, 3, 4].map(|i| s.static_data(i, None)), [100, 600, 4]);
            let b = Bombs::load(&a, &mut p.runtime, false)?;
            let packet = b.main_packet(&p.runtime, m)?;
            let s = &p.runtime.skills.skills[&id];
            assert_eq!(
                packet.parameter,
                s.fixed_damage(1, Some(m)) * 100 / s.attack_percent(0, Some(m))
            );
            assert_eq!(
                i32::from(i16::from_le_bytes([packet.data[0], packet.data[1]])),
                s.attack_percent(0, Some(m)) - 100
            );
        }
    }
    Ok(())
}

/// 同一绑定组走指令与快捷键。主体命中停顿推迟射击，分离期限只累计母弹的飞行时间。
#[test]
fn gunner_launcher_bomb_command_pause() -> Result<()> {
    use LogicalKey::*;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for id in [URANIUM, STINGER] {
        let mut p = player(&a, id, 1, false, true)?;
        let mut dev = BindingInputContext::default();
        let mut fired = None;
        let mut split = None;
        for t in (10..=2000).step_by(10) {
            let keys: &[LogicalKey] = match (id, t) {
                (STINGER, 10) => &[Left],
                (URANIUM, 30) => &[Up],
                (STINGER, 30) | (URANIUM, 50) => &[Down],
                (STINGER, 50) => &[Right],
                (STINGER, 70..) => &[Skill],
                (URANIUM, 70) => &[Skill],
                _ => &[],
            };
            frame(&mut p, &mut dev, t, keys, false)?;
            if t == 70 {
                assert_eq!(
                    p.runtime.action.state,
                    if id == URANIUM {
                        CharacterState::Casting
                    } else {
                        state()
                    }
                );
                p.runtime.pause_for_hit(90)?;
            }
            if let Some(o) = p
                .objects
                .instances
                .iter()
                .find(|o| matches!(o.definition.index, 22240 | 48012))
            {
                fired.get_or_insert(t);
                if o.received_state == Some(3) {
                    split.get_or_insert(t);
                }
            }
        }
        if id == STINGER {
            let s = &p.runtime.skills.skills[&id];
            let fired = fired.context("未发射")?;
            assert_eq!(fired, 70 + 90 + s.static_data(0, None));
            assert_eq!(split.context("未分离")? - fired, s.static_data(3, None));
        } else {
            assert!(fired.is_some());
        }
    }
    Ok(())
}
