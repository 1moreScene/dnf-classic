//! 真实 SKL、按键、PTL、攻击框、同席双端与注销测试。
use super::*;
use crate::{
    character::{StateRequest, equipment::EquipmentRules, input::LogicalKey},
    collision::CollisionBox,
    combat::{character_hit::receive_attack_hit, damage::DamageRules},
};
use dnf_protocol::{
    peer::{
        CREATE_PASSIVE_OBJECT, DestroyObjectPacket, HitPacket, HpDamagePacket, ParticleMovement,
        PassiveObjectHeader, PassiveObjectPacket,
    },
    player::EquippedItem,
};
use dnf_pvf::{character::Document, equipment::Catalog};
const OWNER: [u16; 2] = [0x111, 7];
const TARGET: [u16; 2] = [0x111, 21];
const SEAT: u8 = 1;

/// 使用客户端加载路径，不复制或制作技能文件。
pub(super) fn archive() -> Result<Archive> {
    Ok(Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?)
}

/// 两端使用同一职业、技能、快捷栏和背包，模拟相同发包席位。
pub(super) fn actor(pvf: &Archive, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(pvf, 1, [400., 230., 0.], 0, 0, 60, 3)?;
    p.install_skills(pvf, &[[64, 1], [76, 1], [77, 1]])?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.runtime.resources.facing = Direction::Right;
    p.objects.install_scene(OWNER, remote, [].into());
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 73,
            id: 3037,
            additional: 50,
            ..Default::default()
        });
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 以真实 05 入口覆盖受击、回站立和远端动作。
fn enter(p: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: false,
    })?;
    Ok(())
}

/// 通过绑定表生成指令和快捷栏两种输入。
fn key(p: &mut PlayerCharacter, now: i32, code: i32, down: bool) -> Result<()> {
    let mut device = crate::input::BindingInputContext::default();
    device.primary.set_key(code, down);
    let held = p
        .skill_environment
        .bindings
        .sample(&mut device, &mut p.runtime, true);
    p.update(now, &held, None)?;
    p.apply_local_notifications()
}

/// 切换快捷栏首槽时保留技能登记表中的原按键状态。
fn shortcut(p: &mut PlayerCharacter, id: i32, now: i32) -> Result<()> {
    let slots = &mut p.runtime.skill_input.entries;
    let i = slots
        .iter()
        .position(|s| *s == Some(id))
        .context("技能未进入快捷栏")?;
    slots.swap(i, 0);
    key(p, now, p.skill_environment.bindings.shortcuts[0], true)
}

/// SKL 指令和快捷栏都进入正确状态并消耗一次，地面禁止无雾触发 64。
#[test]
fn fighter_brawler_venom_input() -> Result<()> {
    use LogicalKey::*;
    let pvf = archive()?;
    let cases: &[(i32, State, &[LogicalKey])] = &[
        (MINE, State::VenomMine, &[Down, Down, Skill]),
        (JUNK, State::JunkSpin, &[Right, Left, Right, Attack]),
        (MIST, State::PoisonMist, &[Left, Right, Jump]),
    ];
    for &(id, state, keys) in cases {
        for command in [false, true] {
            let mut p = actor(&pvf, false)?;
            if id == MIST {
                p.runtime.physics.axes[2].position = 160.;
                enter(
                    &mut p,
                    CharacterState::Jump,
                    &JumpPhase::Airborne.arguments(JumpMode::Normal, 0),
                )?;
            }
            let mp = p.usage.mp.value;
            if command {
                for (i, k) in keys.iter().enumerate() {
                    let physical = p.skill_environment.bindings.keys[&(*k as i32)].key;
                    key(&mut p, 10 + i as i32 * 20, physical, true)?;
                    key(&mut p, 20 + i as i32 * 20, physical, false)?;
                }
            } else {
                shortcut(&mut p, id, 10)?;
            }
            assert_eq!(
                p.runtime.action.state.job::<State>(),
                Some(state),
                "技能 {id} 指令 {command}"
            );
            assert!(p.usage.mp.value < mp);
            assert!(p.runtime.skills.skills[&id].is_in_cool_time(100));
        }
    }
    let mut p = actor(&pvf, false)?;
    let mp = p.usage.mp.value;
    shortcut(&mut p, MIST, 10)?;
    assert_eq!(p.usage.mp.value, mp);
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    Ok(())
}

/// 15 依序提交，接收席不得重复创建或接受变造的附加参数和三轴运动。
fn mirror(src: &mut PlayerCharacter, peer: &mut PlayerCharacter) -> Result<Vec<u16>> {
    let mut packets = vec![];
    let mut ids = vec![];
    src.objects.publish_creations(SEAT, &mut packets)?;
    for packet in packets {
        assert_eq!(packet.opcode, CREATE_PASSIVE_OBJECT);
        let h = PassiveObjectHeader::decode(&packet.body)?;
        ids.push(h.index);
        if h.moving {
            let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&packet.body)?;
            let mut bad = p.clone();
            bad.motion.gravity += 1;
            assert!(!peer.receive_fighter_moving(bad, SEAT)?);
            assert!(peer.receive_fighter_moving(p.clone(), SEAT)?);
            assert!(!peer.receive_fighter_moving(p, SEAT)?);
        } else {
            if h.index != VENOM {
                let mut bad = packet.body.clone();
                *bad.last_mut().unwrap() ^= 1;
                // 15h 末三字节是选项。错误选项在解码边界报错，错误附加区由各派生类拒绝。
                assert!(peer.receive_venom_object(&bad, SEAT).is_err());
                let mut bad = packet.body.clone();
                let data_end = bad.len() - 3;
                bad[data_end - 1] ^= 1;
                assert!(!peer.receive_venom_object(&bad, SEAT)?);
            }
            assert!(
                peer.receive_venom_object(&packet.body, SEAT)?,
                "接收 {}",
                h.index
            );
            assert!(!peer.receive_venom_object(&packet.body, SEAT)?);
        }
        let local = src
            .objects
            .instances
            .iter()
            .find(|o| o.peer_id == Some(h.identity))
            .unwrap();
        let remote = peer
            .objects
            .instances
            .iter()
            .find(|o| o.peer_id == Some(h.identity))
            .unwrap();
        assert_eq!(local.position(), remote.position());
        assert_eq!(local.motion.right, remote.motion.right);
        assert_eq!(
            local.attack.as_ref().map(|a| a.damage),
            remote.attack.as_ref().map(|a| a.damage)
        );
        assert_eq!(local.attack_boxes(), remote.attack_boxes());
    }
    let mut removed = vec![];
    src.objects.publish_removals(&mut removed)?;
    for p in removed {
        peer.objects
            .receive_destroy(DestroyObjectPacket::decode_body(&p.body)?.0)?;
    }
    if let Some(req) = src.runtime.pending_request().cloned() {
        peer.receive_state(&req)?;
    }
    src.apply_local_notifications()?;
    Ok(ids)
}

/// 21028 五次捶地，21029 二十五个原 PTL。两个控制者时钟独立推进，飞行物收招后仍能落地注销。
#[test]
fn fighter_brawler_venom_mine_and_spin_peer() -> Result<()> {
    let pvf = archive()?;
    for (state, args, id, n) in [
        (State::VenomMine, vec![0, 5], VENOM, 5),
        (State::JunkSpin, vec![25], JUNK_OBJECT, 25),
    ] {
        let mut src = actor(&pvf, false)?;
        let mut peer = actor(&pvf, true)?;
        for p in [&mut src, &mut peer] {
            enter(p, CharacterState::for_job(state), &args)?;
        }
        let mut count = 0;
        let mut last_end = None;
        for now in (10..=14000).step_by(10) {
            for p in [&mut src, &mut peer] {
                p.update(now, &Default::default(), None)?;
            }
            if state == State::VenomMine && now == 500 {
                assert_eq!(src.camera_position()[0], 600);
            }
            let ids = mirror(&mut src, &mut peer)?;
            if let Some(end) = last_end
                && id == VENOM
                && count == 5
            {
                if now == 4200 {
                    assert!(end > now);
                    assert_eq!(src.objects.instances.len(), 1);
                }
                if now > end {
                    assert!(src.objects.instances.is_empty());
                }
            }
            assert!(ids.iter().all(|i| *i == id));
            count += ids.len();
            if !ids.is_empty() {
                let o = src.objects.instances.last().unwrap();
                let atk = o.attack.as_ref().unwrap();
                if id == VENOM {
                    let duration = o.animation.as_ref().unwrap().clip.duration_ms();
                    assert_eq!(duration, 840);
                    last_end = Some(now + duration);
                    assert_eq!(atk.damage_bonus, 300);
                    let status = &atk.active_status[0];
                    assert_eq!(
                        (status.level, status.duration, status.parameters[0]),
                        (43, 5000, 996)
                    );
                } else {
                    assert_eq!(atk.damage, if o.level < 2 { 398. } else { 796. });
                }
            }
        }
        assert_eq!(count, n);
        for p in [&src, &peer] {
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            assert_eq!(p.camera_position(), p.runtime.position());
            assert!(p.objects.instances.is_empty() && p.objects.effects.is_empty());
        }
    }
    Ok(())
}

/// 将真实受击框移动到各个爆点，取交集，组装两端使用的同一份 13h 正文。
fn blast_contact(
    o: &crate::passive_object::PassiveObject,
    target: &mut PlayerCharacter,
    stuck: bool,
) -> Result<HitPacket> {
    let atk = CollisionBox::from_bounds(o.attack_boxes()[0]).in_world(o.position(), o.motion.right);
    for (axis, pos) in target.runtime.physics.axes.iter_mut().zip(atk.center()) {
        axis.position = pos as f32;
    }
    let hit = target
        .runtime
        .resources
        .motions
        .current_frame()
        .unwrap()
        .damage_boxes
        .iter()
        .find_map(|b| {
            atk.intersection(
                CollisionBox::from_bounds(*b).in_world(target.runtime.position(), true),
            )
        })
        .context("毒雾爆炸未相交")?;
    let [x, y, z] = hit.origin;
    let [w, d, h] = hit.size;
    Ok(HitPacket {
        attacker: o.local_identity(),
        target: target.runtime.network_identity.unwrap(),
        contact_x_bits: x.to_bits(),
        contact_remaining: [y as i16, z as i16, w as i16, d as i16, h as i16],
        stuck,
        random_seed: 123,
    })
}

/// 13h 在正常命中、STUCK 和超限后都保留六回调，受体控制端单独决定是否发 14h。
fn check_blast_feedback(
    a: &mut PlayerCharacter,
    t: &mut PlayerCharacter,
    rules: &DamageRules,
    packet: &HitPacket,
    limited: bool,
) -> Result<Option<HpDamagePacket>> {
    let i = a
        .objects
        .instances
        .iter()
        .position(|o| o.peer_id == Some(packet.attacker))
        .unwrap();
    let mut o = a.objects.instances.remove(i);
    assert!(!o.excludes_target(packet.target));
    let atk = o
        .shock_attack(packet.target)
        .or_else(|| o.attack.clone())
        .unwrap();
    assert_eq!(
        (atk.damage, atk.damage_reaction),
        if limited { (0., 0) } else { (5085., 2) }
    );
    let hp = t.runtime.hp.value;
    t.runtime.resources.outputs.clear();
    let result = receive_attack_hit(packet, a, t, rules, Some(&mut o))?;
    assert!(result.received);
    assert_eq!(
        result
            .callbacks
            .iter()
            .map(|c| c.native_slot())
            .collect::<Vec<_>>(),
        [0x264, 0x270, 0x268, 0x274, 0x26c, 0x278]
    );
    let expected = if packet.stuck {
        "STUCK_BLUNT"
    } else {
        "FIRE_EXPLOSION_CREATE"
    };
    assert!(
        t.runtime
            .resources
            .outputs
            .iter()
            .any(|v| matches!(v, ActionOutput::SoundResource(s) if s == expected))
    );
    assert_eq!(result.effect.is_some(), packet.stuck || !limited);
    assert_eq!(result.combo_airborne.is_some(), !limited);
    if limited || packet.stuck {
        assert!(result.report.is_none());
        assert_eq!(t.runtime.hp.value, hp);
        assert!(t.runtime.pending_request().is_none());
        assert_eq!(
            result.damage.map(|v| v.damage),
            (t.runtime.controlling && !packet.stuck).then_some(0)
        );
    } else if t.runtime.controlling {
        let report = result.report.context("未超限的目标缺少 14h")?;
        assert_eq!(
            (report.attacker, report.target),
            (packet.attacker, packet.target)
        );
        assert!(report.damage > 0 && t.runtime.hp.value < hp);
    } else {
        assert!(result.report.is_none() && result.damage.is_none());
        assert_eq!(t.runtime.hp.value, hp);
    }
    let base = o.attack.as_ref().unwrap();
    assert_eq!((base.damage, base.damage_reaction), (5085., 2));
    a.objects.instances.insert(i, o);
    Ok(result.report)
}

/// 51DB91 在目标仍登记时不清表。注销后同一网络号可以由新角色使用。
fn rejoin_blast_target(a: &mut PlayerCharacter, t: &PlayerCharacter) {
    let scene: Arc<[_]> = Arc::from([crate::action::Candidate {
        key: Key::Character(TARGET),
        network: Some(TARGET),
        kind: crate::action::Kind::Character(1),
        team: Some(2),
        position: t.runtime.position(),
        right: true,
        level: 60,
        hp: Some(t.runtime.hp.value),
        max: None,
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    }]);
    let remote = !a.runtime.controlling;
    a.objects.install_scene(OWNER, remote, scene.clone());
    a.objects.install_scene(OWNER, remote, scene.clone());
    let i = a
        .objects
        .instances
        .iter()
        .position(|o| o.definition.index == BLAST as u32)
        .unwrap();
    assert_eq!(
        a.objects.instances[i].shock_attack(TARGET).unwrap().damage,
        0.
    );
    a.objects.install_scene(OWNER, remote, [].into());
    a.objects.install_scene(OWNER, remote, scene);
    assert!(a.objects.instances[i].shock_attack(TARGET).is_none());
}

/// 64 从空中动作发射再落地，以第二次按键引爆。15 个对象只共用命中次数，实体与动画分别注销。
#[test]
fn fighter_brawler_venom_area_and_blast_peer() -> Result<()> {
    let pvf = archive()?;
    let mut src = actor(&pvf, false)?;
    let mut peer = actor(&pvf, true)?;
    for p in [&mut src, &mut peer] {
        p.runtime.physics.axes[2].position = 120.;
        enter(p, CharacterState::for_job(State::PoisonMist), &[])?;
    }
    let mut ids = vec![];
    let rules = DamageRules::load(&pvf)?;
    let mut target = actor(&pvf, false)?;
    let mut other = actor(&pvf, false)?;
    let mut remote_target = actor(&pvf, true)?;
    let mut remote_other = actor(&pvf, true)?;
    for t in [&mut target, &mut remote_target] {
        t.runtime.network_identity = Some(TARGET);
    }
    for t in [&mut other, &mut remote_other] {
        t.runtime.network_identity = Some([0x111, 22]);
    }
    let mut hits = std::collections::BTreeSet::new();
    let mut notified = false;
    for now in (10..=6500).step_by(10) {
        for p in [&mut src, &mut peer] {
            p.update(now, &Default::default(), None)?;
        }
        if now == 1800 {
            for p in [&mut src, &mut peer] {
                let field = p.mist_field().context("缺少毒雾判定")?;
                assert!(field.contains([455 + 250, 230, 300]));
                assert!(!field.contains([455 + 251, 230, 300]));
                assert!(!field.contains([455, 230, 301]));
                assert_eq!(
                    (
                        field.poison.level,
                        field.poison.duration,
                        field.poison.parameters[0]
                    ),
                    (51, 1000, 847)
                );
                let o = p
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == AREA as u32)
                    .unwrap();
                assert_eq!(o.animation.as_ref().unwrap().flip_type, Some(1));
                enter(p, CharacterState::Standing, &[])?;
            }
            let mp = src.usage.mp.value;
            shortcut(&mut src, MIST, now + 1)?;
            assert_eq!(
                src.runtime.action.state.job::<State>(),
                Some(State::PoisonMistExplosion)
            );
            assert_eq!(src.usage.mp.value, mp);
            enter(
                &mut peer,
                CharacterState::for_job(State::PoisonMistExplosion),
                &[],
            )?;
        }
        for msg in src.take_venom_effects() {
            let p = SkillEffectPacket::<0>::decode_body(&msg.body)?;
            assert!(peer.receive_poison_mist(p)?);
            assert!(!peer.receive_poison_mist(p)?);
            notified = true;
        }
        let created = mirror(&mut src, &mut peer)?;
        for i in 0..src.objects.instances.len() {
            let o = &src.objects.instances[i];
            if o.definition.index != u32::from(BLAST)
                || o.attack_box_slice().is_empty()
                || !hits.insert(o.local_identity())
            {
                continue;
            }
            // 前五个 STUCK 也占次数。第六个普通接触不能扣血，第七个验证超限 STUCK。
            let n = hits.len();
            let packet = blast_contact(o, &mut target, n <= 5 || n == 7)?;
            let other_packet = (n == 6)
                .then(|| blast_contact(o, &mut other, false))
                .transpose()?;
            for (local, remote, p, limited) in [
                (
                    &mut target,
                    &mut remote_target,
                    Some(packet),
                    (6..=14).contains(&n),
                ),
                (&mut other, &mut remote_other, other_packet, false),
            ] {
                let Some(p) = p else { continue };
                for (axis, pos) in remote
                    .runtime
                    .physics
                    .axes
                    .iter_mut()
                    .zip(local.runtime.position())
                {
                    axis.position = pos as f32;
                }
                let report = check_blast_feedback(&mut src, local, &rules, &p, limited)?;
                let received = HitPacket::decode_body(&p.encode_body())?;
                assert!(
                    check_blast_feedback(&mut peer, remote, &rules, &received, limited)?.is_none()
                );
                if let Some(report) = report {
                    let hp = HpDamagePacket::decode_body(&report.message().body)?;
                    remote.runtime.assign_hp(hp.hp, true);
                    remote.runtime.record_damage_report(hp)?;
                }
                assert_eq!(remote.runtime.hp.value, local.runtime.hp.value);
            }
            if n == 14 {
                rejoin_blast_target(&mut src, &target);
                rejoin_blast_target(&mut peer, &remote_target);
            }
        }
        ids.extend(created);
    }
    assert!(notified);
    assert_eq!(ids.iter().filter(|n| **n == AREA).count(), 1);
    assert_eq!(ids.iter().filter(|n| **n == BLAST).count(), 15);
    assert_eq!(hits.len(), 15);
    for p in [&src, &peer] {
        assert!(p.objects.instances.is_empty() && p.objects.effects.is_empty());
        assert!(p.mist_field().is_none());
    }
    Ok(())
}

/// 真实投掷物的攻击框与目标伤害框做交集，13 命中后收招只对首次命中的目标请求一组状态。
#[test]
fn fighter_brawler_venom_spin_contact() -> Result<()> {
    let pvf = archive()?;
    let mut a = actor(&pvf, false)?;
    let mut t = actor(&pvf, false)?;
    t.runtime.network_identity = Some(TARGET);
    enter(&mut a, CharacterState::for_job(State::JunkSpin), &[25])?;
    a.update(350, &Default::default(), None)?;
    let mut o = a.objects.instances.pop().context("没有投掷物")?;
    let atk = CollisionBox::from_bounds(o.attack_boxes()[0]).in_world(o.position(), o.motion.right);
    t.runtime.physics.axes[0].position = atk.center()[0] as f32;
    t.runtime.physics.axes[2].position = atk.center()[2] as f32;
    let hit = t
        .runtime
        .resources
        .motions
        .current_frame()
        .unwrap()
        .damage_boxes
        .iter()
        .find_map(|b| {
            atk.intersection(CollisionBox::from_bounds(*b).in_world(t.runtime.position(), true))
        })
        .context("投掷物未相交")?;
    let [x, y, z] = hit.origin;
    let [w, d, h] = hit.size;
    let p = HitPacket {
        attacker: o.local_identity(),
        target: TARGET,
        contact_x_bits: x.to_bits(),
        contact_remaining: [y as i16, z as i16, w as i16, d as i16, h as i16],
        stuck: false,
        random_seed: 123,
    };
    let result = receive_attack_hit(&p, &mut a, &mut t, &DamageRules::load(&pvf)?, Some(&mut o))?;
    assert!(result.received);
    assert!(t.runtime.has_active_status(ActiveStatus::Stun));
    enter(&mut a, CharacterState::Standing, &[])?;
    let slots = a.take_spin_targets();
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].0, TARGET);
    assert_eq!(slots[0].1[0].duration, 500);
    assert_eq!(slots[0].1[1].parameters, [1791]);
    assert!(a.take_spin_targets().is_empty());
    Ok(())
}

/// 角色静止时换五种 EQU 与默认装备。保持装备资格，直接检查已装入时主体、双层及中途切换的时间。
#[test]
fn fighter_brawler_venom_weapon_layers() -> Result<()> {
    let pvf = archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let (_, doc) = Document::for_job(&pvf, 1)?;
    let mut p = actor(&pvf, false)?;
    enter(&mut p, CharacterState::for_job(State::VenomMine), &[0, 5])?;
    for (i, id) in [29000, 29001, 29300, 29600, 30200, 29900]
        .into_iter()
        .enumerate()
    {
        let item = EquippedItem {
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
        let eq = rules.collect(
            &pvf,
            &catalog,
            1,
            if i == 0 {
                &[]
            } else {
                std::slice::from_ref(&item)
            },
        )?;
        let before = p.runtime.resources.state_started_ms;
        p.change_weapon(&pvf, &doc, eq.weapon_index()?)?;
        eq.install_motion_layers(&pvf, &catalog, &mut p.runtime.resources)?;
        assert_eq!(before, p.runtime.resources.state_started_ms);
        let (motion, body) = p.runtime.resources.current_motion().unwrap();
        assert_eq!(motion.index, 37);
        for frame in 0..body.clip.frames.len() {
            assert_eq!(
                p.runtime
                    .resources
                    .motions
                    .weapon_attack_extent(motion, frame, false),
                0
            );
        }
        p.update(10 + i as i32 * 10, &Default::default(), None)?;
    }
    p.leave_room_objects(100)?;
    assert!(p.objects.effects.is_empty() && p.objects.instances.is_empty());
    Ok(())
}

/// 6E231C 的速度只由控制端抽样。原技能键和普通攻击键采用相同的连按记录。
#[test]
fn fighter_brawler_venom_repeat_and_interrupt() -> Result<()> {
    let pvf = archive()?;
    for attack in [true, false] {
        let mut a = actor(&pvf, false)?;
        let mut remote = actor(&pvf, true)?;
        let entries = &mut a.runtime.skill_input.entries;
        let slot = entries.iter().position(|s| *s == Some(JUNK)).unwrap();
        entries.swap(0, slot);
        let k = if attack {
            a.skill_environment.bindings.keys[&(LogicalKey::Attack as i32)].key
        } else {
            a.skill_environment.bindings.shortcuts[0]
        };
        for p in [&mut a, &mut remote] {
            enter(p, CharacterState::for_job(State::JunkSpin), &[25])?;
        }
        for now in (10..=200).step_by(10) {
            let mut ctx = crate::input::BindingInputContext::default();
            ctx.primary.set_key(k, matches!(now, 20 | 80 | 140));
            let held = a
                .skill_environment
                .bindings
                .sample(&mut ctx, &mut a.runtime, true);
            a.update(now, &held, None)?;
            remote.update(now, &Default::default(), None)?;
        }
        let effects = a.take_venom_effects();
        assert_eq!(effects.len(), 1);
        let speed = SkillEffectPacket::<2>::decode_body(&effects[0].body)?;
        assert_eq!(u16::from_le_bytes(speed.data), 150);
        assert!(remote.receive_junk_speed(speed)?);
        assert!(!remote.receive_junk_speed(SkillEffectPacket {
            data: 0u16.to_le_bytes(),
            ..speed
        })?);
        for p in [&mut a, &mut remote] {
            assert_eq!(
                p.runtime
                    .resources
                    .current_motion()
                    .unwrap()
                    .1
                    .speed_percent,
                150.
            );
            enter(p, CharacterState::Standing, &[])?;
            p.update(1000, &Default::default(), None)?;
            assert!(p.objects.instances.is_empty() && p.objects.effects.is_empty());
            assert!(p.take_venom_effects().is_empty());
        }
    }
    Ok(())
}

/// 对照原装载模式，地下城与决斗场分别用独立次数、异常量和保护时长。
#[test]
fn fighter_brawler_venom_pvp_and_mist_expiry() -> Result<()> {
    let pvf = archive()?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&pvf.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for arena in [false, true] {
        let mut p = actor(&pvf, false)?;
        if arena {
            p.install_pvp_skills(&pvf, &table, &[])?;
        }
        let s = &p.runtime.skills.skills[&MINE];
        assert_eq!(s.level_data(1, 1, None), if arena { 3 } else { 5 });
        assert_eq!(s.static_data(2, None), if arena { 200 } else { 500 });
        assert_eq!(
            p.runtime.skills.skills[&JUNK].static_data(7, None),
            if arena { 2000 } else { 10000 }
        );
    }
    for quality in 0..3 {
        let mut p = actor(&pvf, false)?;
        p.particles.quality = quality;
        p.runtime.physics.axes[2].position = 150.;
        enter(&mut p, CharacterState::for_job(State::PoisonMist), &[])?;
        let mut colors = std::collections::BTreeMap::new();
        for now in (10..=15000).step_by(10) {
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
            if now == 2000 {
                assert!(p.mist_field().is_some());
            }
            if now == 6000 {
                assert!(!p.objects.effects.is_empty());
            }
            // 654240 每个大烟仅有三份已着色 ANI。交替重挂的附层仍须复用原来的颜色及效果。
            for e in &p.objects.effects {
                if e.animation.rgb_override.is_none() {
                    continue;
                }
                for (layer, clock) in std::iter::once((None, &e.animation))
                    .chain(e.attached.iter().map(|l| (Some(l.path.clone()), &l.clock)))
                {
                    let rgb = clock.rgb_override.context("大烟附层缺少颜色")?;
                    assert!(matches!(rgb, [150..=255, 255, 150..=255]));
                    assert!(matches!(clock.graphic_effect, None | Some(0)));
                    let instance = (rgb, clock.graphic_effect);
                    assert_eq!(
                        *colors.entry((e.registration, layer)).or_insert(instance),
                        instance
                    );
                }
            }
        }
        assert_eq!(colors.len(), 12 * 3);
        assert!(
            p.mist_field().is_none()
                && p.objects.instances.is_empty()
                && p.objects.effects.is_empty()
        );
    }
    Ok(())
}

/// 64F425 首次命中记录编号 0、1，收招 6ECE72 取 L8。对照狂犬洛克八件和九件。
#[test]
fn fighter_spin_chronicle_contacts() -> Result<()> {
    let a = archive()?;
    let rules = EquipmentRules::load(&a)?;
    let catalog = Catalog::load_runtime(&a)?;
    let ids = [
        420503, 410503, 400503, 310098, 370098, 190098, 250098, 130098, 580024,
    ];
    for (count, level, power) in [(8, 48, 1791), (9, 54, 3402)] {
        let mut p = actor(&a, false)?;
        let gear = rules.test_gear(&a, &catalog, 1, &ids[..count])?;
        gear.install_modifiers(&mut p.skill_environment.modifier);
        enter(&mut p, CharacterState::for_job(State::JunkSpin), &[25])?;
        p.update(350, &Default::default(), None)?;
        let mut o = p.objects.instances.pop().context("没有投掷物")?;
        // 收招按第一次记入的编号而非最后一次命中的编号选择等级列。
        o.level = 1;
        assert!(o.record_group_hit(TARGET, false).is_some());
        o.level = 2;
        assert!(o.record_group_hit(TARGET, false).is_some());
        enter(&mut p, CharacterState::Standing, &[])?;
        let slots = p.take_spin_targets();
        assert_eq!(slots.len(), 1);
        let poison = &slots[0].1[1];
        assert_eq!((poison.level, poison.parameters[0]), (level, power));
    }
    Ok(())
}
