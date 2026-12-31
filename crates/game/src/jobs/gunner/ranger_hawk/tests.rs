//! 通过角色输入、技能费用和真实双席数据包测试格挡、反击、投掷三条路径。
use super::*;
use crate::{
    attack::AttackInfo,
    collision::CollisionBox,
    combat::{
        character_hit::{HitCharacter, receive_attack_hit},
        damage::DamageRules,
    },
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
    world::CNRDMap,
};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, HitPacket, ObjectMessage, StationaryObjectPacket};

mod at_ranger_sonic;
mod interruption;

const OWNER: [u16; 2] = [0x111, 10000];
const TARGET: [u16; 2] = [0x111, 10001];

/// 获取原地城地图供公共 05 接收器验证身份与地形。
fn source() -> Result<(Archive, CNRDMap)> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let path = "map/lorien/s2.map";
    let map = CNRDMap::load(&a, path, &dnf_pvf::town::Map::parse(&a.read(path)?)?)?;
    Ok((a, map))
}

/// 控制端和队友视图各有独立技能、角色资源、计时与对象表。
fn actor(a: &Archive, job: u8, id: u8, lv: u8, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [430., 300., 0.], 0, 0, 60, 1)?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.objects.install_scene(OWNER, remote, [].into());
    p.install_skills(a, &[[id, lv], [4, 5]])?;
    // 两种 CHR 的首个主动技能 4 和 26 都声明 (SKILL)。必须交换槽位，受击时
    // disable_collection 才能关闭膝撞，不能遗留其优先注册的 Z 指令抢占本次反击。
    let entries = &mut p.runtime.skill_input.entries;
    let slot = entries.iter().position(|e| *e == Some(id.into())).context("missing learned skill")?;
    entries.swap(0, slot);
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 5,
            ..Default::default()
        });
    p.update(0, &Default::default(), None)?;
    p.apply_local_notifications()?;
    Ok(p)
}

/// 按快捷键、Z 或普通攻击分别走实际检查器。
fn step(p: &mut PlayerCharacter, now: i32, skill: bool, z: bool, attack: bool) -> Result<()> {
    let mut keys = BindingInputContext::default();
    let b = &mut p.skill_environment.bindings;
    keys.primary.set_key(b.shortcuts[0], skill);
    keys.primary.set_key(b.keys[&4].key, z);
    keys.primary.set_key(b.keys[&5].key, attack);
    let held = b.sample(&mut keys, &mut p.runtime, true);
    p.update(now, &held, None)
}

/// 用非活动来源、活动来源与 STUCK 连续访问本击覆盖，不允许残留到下一击。
#[test]
fn gunner_ranger_hawk_guard() -> Result<()> {
    let (a, _) = source()?;
    for (job, level) in [(2, 1), (2, 5), (5, 2)] {
        let mut p = actor(&a, job, 10, level, false)?;
        let s = p.runtime.skills.skills.get_mut(&10).unwrap();
        if level > 1 {
            s.data.level_info[1][level as usize - 1] = 79;
        }
        let ratios = [0, 1].map(|i| 100 - s.level_data(i, s.level, None));
        assert!(s.enabled_for_state);
        step(&mut p, 1, true, false, false)?;
        p.apply_local_notifications()?;
        assert_eq!(
            p.runtime.action.state.job::<GunnerState>(),
            Some(GunnerState::BulletGuard)
        );
        for (kind, flags, stuck, block) in [
            (0, 0, false, true),
            (1, 0, false, true),
            (0, 17, false, false),
            (1, 0, true, false),
            (2, 0, false, true),
        ] {
            let a = AttackInfo {
                attack_type: kind,
                damage: 10.,
                ..Default::default()
            };
            p.before_defense(DefenseHit {
                attack: &a,
                direction: MovementDirection::Left,
                contact: CollisionBox::from_bounds([100, 110, 35, 10, 20, 30]),
                stuck,
                seed: Some(1),
                attacker_flags: flags,
            })?;
            let answer = p.defense_against(1, &a)?;
            assert_eq!(answer.kind == 2, block);
            assert_eq!(
                answer.damage_percent,
                if block && kind < 2 {
                    ratios[kind as usize]
                } else {
                    100
                }
            );
            assert_eq!(answer, p.defense_against(1, &a)?);
            p.finish_guard();
            assert_ne!(p.defense_against(1, &a)?.kind, 2);
        }
        p.leave_room_objects(20)?;
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}

/// 站立受击是另一件对象引起的公共状态，测试不直接提交反击动作。
fn knockback(p: &mut PlayerCharacter) -> Result<()> {
    p.receive_state(&StateRequest {
        state: CharacterState::Knockback,
        arguments: vec![4, 100, 0, 2, 0],
        priority: 3,
        sent: true,
    })
}

/// 控制端发出的每条 05 和 19 都经过编码、解码和队友的正式收包入口。
#[test]
fn gunner_ranger_hawk_counter() -> Result<()> {
    let (a, map) = source()?;
    for (job, level, z) in [(2, 1, false), (2, 5, true), (5, 2, false)] {
        let mut p = actor(&a, job, 26, level, false)?;
        let mut eye = actor(&a, job, 26, level, true)?;
        assert!(!p.runtime.skills.skills[&26].enabled_for_state);
        for v in [&mut p, &mut eye] {
            knockback(v)?;
            if v.runtime.controlling {
                assert!(!v.runtime.skills.skills[&4].enabled_for_state);
                assert!(v.runtime.skills.skills[&26].enabled_for_state);
                for (id, enabled) in [(4, false), (26, true)] {
                    let commands = &v.runtime.skills.skills[&id].command_bindings.commands;
                    assert!(!commands.is_empty());
                    for &handle in commands {
                        assert_eq!(v.runtime.checker.commands[handle].enabled, enabled);
                    }
                }
            }
            let s = v.runtime.skills.skills.get_mut(&26).unwrap();
            for (col, n) in [721, 137, 831, 58, 1727].into_iter().enumerate() {
                s.data.level_info[col][level as usize - 1] = n;
            }
        }
        let mut phases = Vec::new();
        let mut boxes = false;
        for now in (1..=2001).step_by(10) {
            step(&mut p, now, now == 1 && !z, now == 1 && z, false)?;
            eye.update(now, &Default::default(), None)?;
            let mut out = Vec::new();
            p.apply_notifications(Some(&mut out))?;
            for msg in out {
                if let Some(packet) = ObjectMessage::decode(&msg, [0; 2], OWNER, |_| None)? {
                    if let ObjectMessage::State(q) = &packet
                        && q.state == 40
                    {
                        phases.push(q.arguments.clone());
                    }
                    assert!(eye.receive_object(packet, 2, &map, &mut None)?);
                }
            }
            for v in [&p, &eye] {
                assert_eq!(v.runtime.action.state, p.runtime.action.state);
                if v.runtime.action.state.job::<GunnerState>() == Some(GunnerState::CounterShoot) {
                    let motions = &v.runtime.resources.motions;
                    if phases.len() == 1 {
                        assert!(!v.runtime.can_receive_checked_hit());
                    }
                    if phases.len() == 2 {
                        assert_eq!(v.runtime.hit_damage_type(), 1);
                        let atk = &motions.attack;
                        assert_eq!(atk.damage_bonus, 621);
                        let status = atk
                            .active_status
                            .iter()
                            .find(|st| st.status == 3)
                            .context("missing stun")?;
                        assert_eq!([status.level, status.duration], [58, 1727]);
                        assert!((status.probability - 83.1).abs() < 0.001);
                        boxes |= !motions.current_attack_boxes().is_empty();
                    }
                }
            }
            if p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        assert_eq!(phases, vec![vec![0], vec![1]], "job={job} level={level} z={z}");
        assert!(boxes);
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert_eq!(p.usage.counted_skill_uses, 1);
        let mut short = actor(&a, job, 26, level, false)?;
        knockback(&mut short)?;
        short
            .runtime
            .skills
            .skills
            .get_mut(&26)
            .unwrap()
            .data
            .static_data[0] = 15;
        step(&mut short, 14, false, false, false)?;
        assert!(short.runtime.skills.skills[&26].enabled_for_state);
        step(&mut short, 15, true, false, false)?;
        short.apply_local_notifications()?;
        assert!(!short.runtime.skills.skills[&26].enabled_for_state);
        assert_eq!(short.usage.counted_skill_uses, 0);
    }
    Ok(())
}

/// 同一 13 由两席各接收一次，只能有被击者的控制席结算。
fn contact(a: &Archive, p: &mut PlayerCharacter, target_controlled: bool) -> Result<()> {
    let mut target = actor(a, 2, 10, 1, !target_controlled)?;
    target.runtime.network_identity = Some(TARGET);
    let mut gun = p.objects.instances.remove(0);
    assert!(!gun.attack_boxes().is_empty());
    assert_ne!(gun.isMyControlObject(), target_controlled);
    let packet = HitPacket {
        attacker: gun.network_identity().unwrap(),
        target: TARGET,
        contact_x_bits: 300f32.to_bits(),
        contact_remaining: [300, 50, 20, 0, 10],
        stuck: false,
        random_seed: 123,
    };
    let result = receive_attack_hit(
        &packet,
        p,
        &mut target,
        &DamageRules::load(a)?,
        Some(&mut gun),
    )?;
    assert!(result.received);
    assert_eq!(result.damage.is_some(), target_controlled);
    p.objects.instances.insert(0, gun);
    Ok(())
}

/// 三轮双枪从施放到最后一条 17。续按分别走技能与普通攻击，角度和回收在两席核对。
#[test]
fn gunner_ranger_hawk_double() -> Result<()> {
    let (a, map) = source()?;
    for (job, level, right) in [(2, 1, true), (2, 5, false), (5, 1, true)] {
        let mut p = actor(&a, job, 51, level, false)?;
        let mut eye = actor(&a, job, 51, level, true)?;
        for v in [&mut p, &mut eye] {
            v.runtime.resources.facing = if right {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            let s = v.runtime.skills.skills.get_mut(&51).unwrap();
            if level > 1 {
                s.data.static_data[19] = 73;
                s.data.static_data[11] = 130;
                s.data.level_info[1][level as usize - 1] = 333;
            }
        }
        let mut messages = [0; 5];
        let mut hits = false;
        let mut first = None;
        let mut cleared = false;
        for now in (1..=8001).step_by(10) {
            let open = p.runtime.action.state == double::state()
                && p.runtime.skills.skills[&51].enabled_for_state;
            // 第二次接枪只在动作进入第 2 帧的瞬间按 X。不能等下一次更新才开放普攻。
            let rethrow = if messages[0] == 2 && p.runtime.action.state == double::state()
                && p.runtime.action.first_state_argument == Some(1)
            {
                let mut body = p.runtime.resources.motions.getCurrentAnimation().unwrap().1.clone();
                body.advance(now)?.contains(&2)
            } else {
                false
            };
            step(
                &mut p,
                now,
                now == 1 || open && messages[0] == 1,
                false,
                rethrow,
            )?;
            if rethrow {
                assert!(p.runtime.pending_request().is_some_and(|q| q.state == double::state()));
            }
            eye.update(now, &Default::default(), None)?;
            let mut out = Vec::new();
            p.apply_notifications(Some(&mut out))?;
            p.objects.publish_creations(2, &mut out)?;
            out.extend(p.objects.take_messages());
            p.objects.publish_removals(&mut out)?;
            for msg in out {
                if msg.opcode == CREATE_PASSIVE_OBJECT {
                    let creation = StationaryObjectPacket::<20>::decode_body(&msg.body)?;
                    assert_eq!(u32::from(creation.index), 22254);
                    assert_eq!(creation.data[0], (messages[2] % 2) as u8);
                    assert_eq!(creation.data[1], (messages[2] / 2) as u8);
                    let s = &p.runtime.skills.skills[&51];
                    let stage = i32::from(creation.data[1]);
                    assert_eq!(creation.parameter, s.attack_percent(stage, None) - 100);
                    assert_eq!(
                        u16::from_le_bytes([creation.data[16], creation.data[17]]) as i32,
                        s.static_data(11 + stage, None)
                    );
                    assert!(!eye.receive_skill_object(creation.clone(), 1, now)?);
                    let mut altered = creation.clone();
                    altered.data[14] ^= 1;
                    assert!(!eye.receive_skill_object(altered, 2, now)?);
                    // 05 未携带创建点。04 插值有偏差时两支枪仍按 15 的独立坐标安装。
                    eye.runtime.physics.axes[0].position = p.runtime.physics.axes[0].position - 2.;
                    eye.runtime.physics.axes[1].position = p.runtime.physics.axes[1].position + 1.;
                    assert!(eye.receive_skill_object(creation.clone(), 2, now)?);
                    assert_eq!(
                        eye.objects.instances.last().unwrap().position(),
                        creation.position.map(i32::from)
                    );
                    assert!(!eye.receive_skill_object(creation, 2, now)?);
                    messages[2] += 1;
                    continue;
                }
                let Some(packet) = ObjectMessage::decode(&msg, [0; 2], OWNER, |_| None)? else {
                    continue;
                };
                let passive = packet.identity() != OWNER;
                match &packet {
                    ObjectMessage::State(q) if q.state == 41 => {
                        messages[usize::from(q.arguments == [1])] += 1
                    }
                    ObjectMessage::State(q) if passive => {
                        assert_eq!(q.state, 3);
                        messages[3] += 1;
                    }
                    ObjectMessage::Destroy(_) => messages[4] += 1,
                    _ => {}
                }
                assert!(eye.receive_object(packet, 2, &map, &mut None)?);
                if passive {
                    let copy = ObjectMessage::decode(&msg, [0; 2], OWNER, |_| None)?.unwrap();
                    assert!(!eye.receive_object(copy, 2, &map, &mut None)?);
                }
            }
            assert!(eye.objects.take_messages().is_empty());
            if messages[2] == 2
                && !hits
                && p.objects
                    .instances
                    .first()
                    .is_some_and(|o| !o.attack_boxes().is_empty())
            {
                contact(&a, &mut p, false)?;
                contact(&a, &mut eye, true)?;
                hits = true;
            }
            if messages[2] == 2
                && let Some(g) = p.objects.instances.first_mut()
            {
                let scale = p.runtime.skills.skills[&51].static_data(19, None);
                assert_eq!(g.attack.as_ref().unwrap().hit_scale, scale as f32 * 0.01);
                if let Some(start) = first {
                    if !g.history.objects.contains(&101) && !cleared {
                        let interval = p.runtime.skills.skills[&51].static_data(11, None);
                        assert!((interval..=interval + 10).contains(&(now - start)));
                        cleared = true;
                    }
                } else {
                    first = Some(now);
                    g.history.objects.insert(101);
                }
            }
            if messages[4] == 6
                && p.objects.instances.is_empty()
                && eye.objects.instances.is_empty()
            {
                break;
            }
        }
        assert_eq!(messages, [3, 2, 6, 6, 6], "{job} {level} {right}");
        assert!(hits && cleared);
        assert_eq!(p.usage.counted_skill_uses, 1);
        assert!(p.objects.instances.is_empty() && eye.objects.instances.is_empty());
    }
    Ok(())
}
