//! 以正式职业、施法状态和双份世界检查冰霜雪人、暗影夜猫。
use super::*;
use crate::{
    character::{StateRequest, state::CharacterState},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, ParticleMovement,
    PassiveObjectPacket, SET_PARTICLE, SetParticlePacket, StationaryObjectPacket,
};

const OWNER: Identity = [0x111, 7];
const SEAT: u8 = 1;

/// 角色和观察席都进入同一份原职业状态向量。只允许控制席发布 15h。
fn cast(
    pvf: &Archive,
    skill: i32,
    right: bool,
    elapsed: i32,
    remote: bool,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(pvf, 3, [400., 230., 0.], 4, 0, 60, 1)?;
    p.install_skills(pvf, &[[skill as u8, 1]])?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.objects.install_scene(OWNER, remote, [].into());
    let (prepare, motion) = if skill == 16 { (500, 3) } else { (600, 0) };
    for arguments in [
        vec![0, 0, skill, prepare, 600, motion, 4, 4, 1000, 1000, -1, 800],
        vec![1, elapsed],
    ] {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(p)
}

/// 使用实际物件注册表和公共报文接口，不为测试分配第二套编号。
fn packets(p: &mut PlayerCharacter) -> Result<Vec<dnf_protocol::nudp::PeerMessage>> {
    let mut msgs = Vec::new();
    p.objects.publish_creations(SEAT, &mut msgs)?;
    msgs.extend(p.objects.take_messages());
    p.objects.publish_removals(&mut msgs)?;
    Ok(msgs)
}

/// 按 SKL 的 ↓、技能键或 ←、→、技能键以及快捷栏输入。满蓄继续等待，命中停顿不计入蓄力。
#[test]
fn mage_elemental_charge_keys() -> Result<()> {
    use crate::character::input::LogicalKey;
    let (pvf, _) = resources()?;
    for (id, index) in [(16, 23009), (18, 23011)] {
        for command in [false, true] {
            for early in [false, true] {
                let mut p = PlayerCharacter::load_job(&pvf, 3, [400., 230., 0.], 4, 0, 60, 0)?;
                p.runtime.network_identity = Some(OWNER);
                p.runtime.resources.facing = MovementDirection::Right;
                p.install_skills(&pvf, &[[id as u8, 1]])?;
                let entries = &mut p.runtime.skill_input.entries;
                let slot = entries
                    .iter()
                    .position(|v| *v == Some(id))
                    .context("缺少技能栏绑定")?;
                entries.swap(0, slot);
                let b = &p.skill_environment.bindings;
                let [left, right, down, skill] = [
                    LogicalKey::Left,
                    LogicalKey::Right,
                    LogicalKey::Down,
                    LogicalKey::Skill,
                ]
                .map(|k| b.keys[&(k as i32)].key);
                let key = if command { skill } else { b.shortcuts[0] };
                let mut devices = crate::input::BindingInputContext::default();
                let mut pause = None;
                let mut full = None;
                for now in (10..=2100).step_by(10) {
                    devices
                        .primary
                        .set_key(left, command && id == 18 && now == 10);
                    devices
                        .primary
                        .set_key(right, command && id == 18 && now == 30);
                    devices
                        .primary
                        .set_key(down, command && id == 16 && now == 30);
                    let hold = if early {
                        now == 50
                    } else {
                        now >= 50 && full.is_none_or(|start| now < start + 100)
                    };
                    devices.primary.set_key(key, hold);
                    let keys =
                        p.skill_environment
                            .bindings
                            .sample(&mut devices, &mut p.runtime, true);
                    p.update(now, &keys, None)?;
                    if let Some(q) = p.runtime.pending_request()
                        && q.state == CharacterState::Casting
                        && q.arguments.first() == Some(&1)
                    {
                        assert!(!hold);
                        if early {
                            assert!(q.arguments[1] < 10);
                        } else {
                            assert!(q.arguments[1] >= 900);
                        }
                    }
                    p.apply_local_notifications()?;
                    if now == 50 {
                        assert_eq!(
                            p.runtime.casting.map(|c| c.skill),
                            Some(id),
                            "id={id} command={command}"
                        );
                    }
                    if let Some(o) = p
                        .objects
                        .instances
                        .iter()
                        .find(|o| o.definition.index == index)
                    {
                        if !early {
                            assert!(full.is_some() && pause.is_some());
                        }
                        if early {
                            assert!((1.0..1.01).contains(&o.body_scale()));
                        } else {
                            assert_eq!(o.body_scale(), 1.2);
                        }
                        break;
                    }
                    if !early && let Some(s) = p.skill_hold(id) {
                        if pause.is_none() && s.progress > 0. {
                            p.runtime.pause_for_hit(50)?;
                            pause = Some((now, s.progress));
                        }
                        if let Some((start, value)) = pause
                            && now == start + 40
                        {
                            assert_eq!(s.progress, value);
                        }
                        if s.progress == 1. {
                            full.get_or_insert(now);
                        }
                    }
                }
                assert!(
                    p.objects
                        .instances
                        .iter()
                        .any(|o| o.definition.index == index),
                    "id={id} command={command} early={early}"
                );
            }
        }
    }
    Ok(())
}

/// 将 69A050 和 699610 的 36 份原指令实测结果逐位与游戏库的攻击副本及显示比例核对。
#[test]
fn mage_elemental_parameters() -> Result<()> {
    let (pvf, _) = resources()?;
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/pvf-script/evidence/mage-projectiles.json");
    let rows: serde_json::Value = serde_json::from_slice(&std::fs::read(file)?)?;
    let mut player = PlayerCharacter::load_job(&pvf, 3, [321., 230., 0.], 0, 0, 60, 1)?;
    for (skill, index, name) in [
        (16, 23009, "launchfrosthead"),
        (18, 23011, "launchblackcat"),
    ] {
        let def = Arc::new(ObjectDefinition::load(&pvf, index)?);
        for row in rows[name].as_array().context("缺少原施法对象快照")? {
            let rank = row["rank"].as_i64().unwrap() as i32;
            player.install_skills(&pvf, &[[skill, rank as u8]])?;
            let mut world = ObjectWorld::default();
            world.create_at_level(def.clone(), [321., 230., 60.], true, 0, rank)?;
            let o = &mut world.instances[0];
            let data = (row["fraction"].as_u64().unwrap() as u16).to_le_bytes();
            o.install_mage_parameters(
                &player.runtime,
                &mut player.skill_environment.modifier,
                &data,
            )?;
            let attack = o.attack.as_ref().context("缺少 ATK")?;
            assert_eq!(
                attack.damage_bonus,
                row["bonus"].as_i64().unwrap() as i32,
                "{row}"
            );
            assert_eq!(
                attack.damage,
                row["fixed"].as_f64().unwrap() as f32,
                "{row}"
            );
            assert_eq!(
                o.body_scale(),
                row["scales"][0].as_f64().unwrap() as f32,
                "{row}"
            );
        }
    }
    Ok(())
}

/// 5631F0、563460 的一级值由 Python 原指令用例生成。+644 不参与这五种投射技的动作及创建参数选择。
#[test]
fn mage_elemental_weapon_casts() -> Result<()> {
    let (pvf, _) = resources()?;
    let mut reference = Vec::new();
    for weapon in 0..=4 {
        let mut p = PlayerCharacter::load_job(&pvf, 3, [400., 230., 0.], weapon, 0, 60, 1)?;
        p.install_skills(&pvf, &[[11, 1], [15, 1], [16, 1], [17, 1], [18, 1]])?;
        p.runtime.network_identity = Some(OWNER);
        p.runtime.controlling = true;
        p.runtime.resources.facing = MovementDirection::Right;
        p.objects.install_scene(OWNER, false, [].into());
        let mut outgoing = Vec::new();
        for (id, motion, base, spear, normal, staff) in [
            (11, 0, 420, (9, 474), (10, 500), (11, 550)),
            (15, 1, 500, (15, 949), (16, 1000), (17, 1100)),
            (16, 3, 500, (15, 949), (16, 1000), (17, 1100)),
            (17, 2, 500, (15, 1899), (16, 2000), (17, 2200)),
            (18, 0, 600, (20, 1424), (22, 1500), (24, 1650)),
        ] {
            let skill = &p.runtime.skills.skills[&id];
            let prepare = skill.casting_time(&mut p.skill_environment);
            assert_eq!(prepare, base);
            let mut owner = p.skill_environment.owner();
            assert_eq!(
                (
                    skill.mp_cost(-1, Some(&mut owner))?,
                    skill.cool_time(-1, Some(&mut owner))?
                ),
                [spear, normal, normal, staff, normal][weapon],
                "weapon={weapon} skill={id}"
            );
            let mut args = vec![0, 0, id, prepare, skill.static_data(0, None), motion, 4, 4];
            if id != 11 {
                args.extend([1000, 1000, -1, 800]);
            }
            // 刻意令攻速与施放速度不同，并在五个子类型间改变攻速，检查读取来源 4。
            p.runtime.resources.attributes.attack_speed = 800 + weapon as i32 * 100;
            p.runtime.resources.attributes.cast_speed = 1250;
            p.receive_state(&StateRequest {
                state: CharacterState::Casting,
                arguments: args,
                priority: 1,
                sent: true,
            })?;
            assert_eq!(p.runtime.movement.animation_rate, 1250);
            p.runtime.resources.now_ms += prepare * 1000 / 1250 + 400;
            if id == 11 {
                assert!(p.skill_hold(id).is_none());
            } else {
                assert_eq!(
                    p.skill_hold(id).map(|s| (s.active, s.progress)),
                    Some((true, 0.5))
                );
            }
            p.receive_state(&StateRequest {
                state: CharacterState::Casting,
                arguments: if id == 11 { vec![1] } else { vec![1, 400] },
                priority: 1,
                sent: true,
            })?;
            assert_eq!(p.runtime.movement.animation_rate, 1250);
            if id == 16 {
                let effect = p
                    .effects
                    .animations
                    .iter()
                    .find(|e| e.attached && e.path.ends_with("/launchfrosthead.ani"))
                    .context("出手时冰霜雪人附层未挂接")?;
                assert_eq!(effect.animation.frame, Some(2));
            }
            let bodies: Vec<_> = packets(&mut p)?
                .into_iter()
                .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
                .map(|m| m.body)
                .collect();
            assert_eq!(
                bodies.len(),
                if id == 17 { 3 } else { 1 },
                "weapon={weapon} skill={id}"
            );
            outgoing.push(bodies);
            p.receive_state(&StateRequest {
                state: CharacterState::Standing,
                arguments: vec![],
                priority: 0,
                sent: true,
            })?;
        }
        if weapon == 0 {
            reference = outgoing;
        } else {
            assert_eq!(reference, outgoing, "weapon={weapon}");
        }
    }
    Ok(())
}

/// 逐帧核对双端动作与命中框，验证五对夜猫主附层、雪人二次起跳及空放的独立消失动画。
#[test]
fn mage_elemental_projectiles_peer() -> Result<()> {
    let (pvf, _) = resources()?;
    for (skill, right, elapsed, damage) in [
        (16, true, 0, 75),
        (16, false, 800, 188),
        (18, false, 0, 60),
        (18, true, 800, 150),
    ] {
        let mut local = cast(&pvf, skill, right, elapsed, false)?;
        let mut peer = cast(&pvf, skill, right, elapsed, true)?;
        assert!(peer.objects.instances.is_empty());
        let m = packets(&mut local)?.pop().context("缺少 15h")?;
        assert_eq!(m.opcode, CREATE_PASSIVE_OBJECT);
        if skill == 16 {
            let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&m.body)?;
            assert_eq!((p.index, p.motion.life), (23009, 1600 + elapsed));
            let mut bad = p.clone();
            bad.motion.gravity += 1;
            assert!(!peer.receive_mage_moving(bad, SEAT, 0)?);
            peer.objects
                .install_creation_limits(crate::action::Key::Character(OWNER), &[23009]);
            assert!(!peer.receive_mage_moving(p.clone(), SEAT, 0)?);
            assert!(peer.objects.instances.is_empty());
            peer.objects
                .install_creation_limits(crate::action::Key::Character(OWNER), &[]);
            assert!(peer.receive_mage_moving(p.clone(), SEAT, 0)?);
            assert!(!peer.receive_mage_moving(p, SEAT, 0)?);
        } else {
            let p = StationaryObjectPacket::<2>::decode_body(&m.body)?;
            assert_eq!(p.index, 23011);
            let mut bad = p.clone();
            bad.data = 1001u16.to_le_bytes();
            assert!(!peer.receive_mage_stationary_body(&bad.message().body, SEAT, 0)?);
            peer.objects
                .install_creation_limits(crate::action::Key::Character(OWNER), &[23011]);
            assert!(!peer.receive_mage_stationary_body(&m.body, SEAT, 0)?);
            assert!(peer.objects.instances.is_empty());
            peer.objects
                .install_creation_limits(crate::action::Key::Character(OWNER), &[]);
            assert!(peer.receive_mage_stationary_body(&m.body, SEAT, 0)?);
            assert!(!peer.receive_mage_stationary_body(&m.body, SEAT, 0)?);
        }
        for p in [&local, &peer] {
            let o = &p.objects.instances[0];
            let attack = o.attack.as_ref().context("缺少 ATK")?;
            assert_eq!(attack.damage_bonus, damage - 100);
            assert_eq!(o.body_scale(), if elapsed == 0 { 1. } else { 1.2 });
            if skill == 16 && elapsed == 800 {
                let s = &attack.active_status;
                assert_eq!((s[0].status, s[0].level, s[0].duration), (0, 11, 2000));
                assert_eq!(s[0].parameters, [15, 5]);
                assert_eq!((s[1].status, s[1].level, s[1].duration), (1, 11, 1500));
            }
        }
        let mut phases = std::collections::BTreeSet::new();
        let (mut jumps, mut vanished, mut dust) = (0, false, false);
        for now in (10..=4000).step_by(10) {
            for p in [&mut local, &mut peer] {
                p.objects.advance(now, [400, 230, 0], true)?;
                if skill == 16
                    && let Some(o) = p.objects.instances.first()
                {
                    for e in p
                        .objects
                        .effects
                        .iter()
                        .filter(|e| e.path.ends_with("launchfrostheadjumpeffect.ani"))
                    {
                        assert!(
                            e.reference.is_some_and(|r| !r.before
                                && r.object == GraphicObject::Network(o.peer_id.unwrap()))
                        );
                        assert!(e.follow_offset.is_none() && e.independent);
                        dust = true;
                    }
                }
            }
            if local.objects.has_pending_aim() {
                // 最接近的目标落在半角 50 度之外。扇区内两个目标中，后出现的那个更近。
                // 第一次转向后移走候选，续跳要保留已写入的旋转角。
                let [x, y, _] = local.objects.instances[0].position();
                let sign = if right { 1 } else { -1 };
                let targets = [(5, 20), (250, 0), (150, 8)]
                    .map(|(dx, dy)| AimTarget::bounds([x + sign * dx, y + dy, 0], [20, 10], 80));
                local.objects.initialize_aimed_projectiles(
                    if jumps == 0 { &targets } else { &[] },
                    right,
                    true,
                    now,
                )?;
            }
            for m in packets(&mut local)? {
                match m.opcode {
                    SET_PARTICLE => {
                        let p = SetParticlePacket::decode_body(&m.body)?;
                        let (block, elapsed) = p.motion.context("缺少雪人续跳 PTL")?;
                        assert_eq!(elapsed, 0);
                        assert_eq!(
                            i32::from_le_bytes(block[76..80].try_into()?),
                            if right { 10 } else { 11 }
                        );
                        assert_eq!(block[88], u8::from(!right));
                        let mut invalid_land = p.clone();
                        invalid_land.motion.as_mut().unwrap().0[7] ^= 1;
                        assert!(!peer.objects.receive_particle_change(&invalid_land, now)?);
                        let mut bad = p.clone();
                        bad.motion.as_mut().unwrap().0[34] ^= 1;
                        assert!(!peer.objects.receive_particle_change(&bad, now)?);
                        // 观察席按另一帧率采样到相邻横坐标，控制端的合法落点仍须接受。
                        peer.objects.instances[0].motion.position[0] += 1.;
                        assert!(peer.objects.receive_particle_change(&p, now)?);
                        assert!(!peer.objects.receive_particle_change(&p, now)?);
                        jumps += 1;
                    }
                    DESTROY_OBJECT => peer
                        .objects
                        .receive_destroy(DestroyObjectPacket::decode_body(&m.body)?.0)?,
                    _ => {}
                }
            }
            assert!(packets(&mut peer)?.is_empty());
            if let Some(o) = local.objects.instances.first() {
                let copy = &peer.objects.instances[0];
                assert_eq!(o.position(), copy.position());
                assert_eq!(o.attack_boxes(), copy.attack_boxes());
                if skill == 18 {
                    phases.insert(o.animation_path().to_string());
                    assert_eq!(
                        o.floating_height,
                        i32::from(!o.animation_path().contains("blackcatturn"))
                    );
                    assert_eq!(o.object_layers().len(), 1);
                    assert!(o.object_layers().iter().all(|l| l.scale == o.body_scale()));
                }
            }
            vanished |= local
                .objects
                .effects
                .iter()
                .any(|e| e.path.ends_with("launchfrostheaddisappear.ani"));
        }
        if skill == 16 {
            assert!(jumps > 0 && vanished && dust);
        } else {
            assert_eq!(phases.len(), 5);
        }
        for p in [&local, &peer] {
            assert!(p.objects.instances.is_empty() && p.objects.effects.is_empty());
        }
    }
    Ok(())
}

/// 满蓄 23009 的首次有效接触只产生一个 23026，命中时不再播放空放消失图形。
#[test]
fn mage_frost_explosion_peer() -> Result<()> {
    let (pvf, _) = resources()?;
    let mut local = cast(&pvf, 16, true, 800, false)?;
    let mut peer = cast(&pvf, 16, true, 800, true)?;
    let m = packets(&mut local)?.pop().context("缺少 23009")?;
    assert!(peer.receive_mage_moving(
        PassiveObjectPacket::<ParticleMovement>::decode_particle(&m.body)?,
        SEAT,
        0
    )?);
    let target = [0x102, 8];
    for p in [&mut local, &mut peer] {
        let o = &mut p.objects.instances[0];
        for stuck in [true, false, false] {
            o.frost_contact([444, 231, 0], Some(target), stuck, 0)?;
        }
    }
    local.objects.instances[0].complete_hit(false, true)?;
    let sent = packets(&mut local)?;
    assert_eq!(
        sent.iter().map(|m| m.opcode).collect::<Vec<_>>(),
        [CREATE_PASSIVE_OBJECT, DESTROY_OBJECT]
    );
    let m = &sent[0];
    let packet = StationaryObjectPacket::<22>::decode_body(&m.body)?;
    assert_eq!(packet.index, 23026);
    let mut bad = packet.clone();
    bad.data[18] ^= 1;
    assert!(!peer.receive_mage_stationary_body(&bad.message().body, SEAT, 10)?);
    peer.objects
        .install_creation_limits(Key::Character(OWNER), &[23026]);
    assert!(!peer.receive_mage_stationary_body(&m.body, SEAT, 10)?);
    assert_eq!(peer.objects.instances.len(), 1);
    peer.objects
        .install_creation_limits(Key::Character(OWNER), &[]);
    assert!(peer.receive_mage_stationary_body(&m.body, SEAT, 10)?);
    assert!(!peer.receive_mage_stationary_body(&m.body, SEAT, 10)?);
    peer.objects
        .receive_destroy(DestroyObjectPacket::decode_body(&sent[1].body)?.0)?;
    for p in [&mut local, &mut peer] {
        assert_eq!(p.objects.instances.len(), 2);
        assert!(p.objects.instances[1].excludes_target(target));
        assert!(p.objects.instances[0].dead);
        p.particles.quality = 2;
    }
    let mut visuals = std::collections::BTreeSet::new();
    let mut removals = 0;
    for now in (20..=3200).step_by(20) {
        for p in [&mut local, &mut peer] {
            p.runtime.resources.now_ms = now;
            p.objects.advance(now, [400, 230, 0], true)?;
            p.advance_particles(&pvf)?;
            assert!(
                !p.objects
                    .effects
                    .iter()
                    .any(|e| e.path.ends_with("launchfrostheaddisappear.ani"))
            );
            for particle in &p.particles.particles {
                if let crate::particle_scene::Visual::Animation(path, _) = &particle.visual {
                    visuals.insert(path.clone());
                }
            }
        }
        for m in packets(&mut local)? {
            assert_eq!(m.opcode, DESTROY_OBJECT);
            let id = DestroyObjectPacket::decode_body(&m.body)?.0;
            assert_eq!(id, packet.identity);
            peer.objects.receive_destroy(id)?;
            removals += 1;
        }
        assert!(packets(&mut peer)?.is_empty());
    }
    assert_eq!(removals, 1);
    assert_eq!(visuals.len(), 4, "{visuals:?}");
    for p in [&local, &peer] {
        assert!(p.objects.instances.is_empty());
        assert!(p.objects.effects.is_empty());
        assert!(p.particles.particles.is_empty());
    }
    Ok(())
}
