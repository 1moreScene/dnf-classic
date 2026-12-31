//! 真实房间内的空投、工厂和空战机械。控制席发起，接收席按来源与参数安装一次。
use super::*;
use crate::{
    character::{
        StateRequest, movement::MovementDirection, runtime_resources::ActionOutput,
        state::CharacterState,
    },
    input::BindingInputContext,
};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, SUMMON_MONSTER, StationaryObjectPacket, SummonPacket,
};

/// 在同一房间创建控制席和观察席。只修改本测试的 SKL 实例，避免污染共用 PVF。
fn actor(a: &Archive, pos: [i32; 3], skill: u8, job: u8, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, pos.map(|v| v as f32), 0, 0, 60, 3)?;
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.runtime.network_identity = Some([0x111, 11]);
    p.objects.install_scene([0x111, 11], remote, [].into());
    p.install_skills(a, &[[skill, 2]])?;
    p.runtime.skill_input.entries[0] = Some(skill.into());
    p.runtime.resources.facing = if skill == 83 {
        MovementDirection::Left
    } else {
        MovementDirection::Right
    };
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 75,
            id: 3037,
            additional: 10,
            ..Default::default()
        });
    let t = &mut p
        .runtime
        .skills
        .skills
        .get_mut(&i32::from(skill))
        .unwrap()
        .data;
    if skill == 59 {
        t.static_data[..4].copy_from_slice(&[1, 0, 0, 0]);
        t.static_data[8] = 90;
        for (col, value) in [180, 12, 2, 1, 51].into_iter().enumerate() {
            t.level_info[col][1] = value;
        }
    } else if skill == 63 {
        t.level_info[3][1] = 1739;
    } else if skill == 83 {
        t.static_data[2] = 2;
        t.static_data[3] = 520;
        t.level_info[1][1] = 8621;
        t.level_info[2][1] = 52;
    }
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 角色动作实际输出的语音，不根据职业名称推定。
fn sound(p: &PlayerCharacter, tag: &str) -> bool {
    p.runtime
        .resources
        .outputs
        .iter()
        .any(|x| matches!(x,ActionOutput::SoundResource(s) if s==tag))
}

/// 副本的 05 对应本机角色动作，15 冻结投放列。16 分别验证来源、等级、出场资格和重复。
#[test]
fn at_mechanic_air_delivery_and_owner() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for skill in [59, 83] {
        let (room, mut local, party) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
        let (_, mut guest, _) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
        local.install_control(11, Some(party), 0);
        guest.install_control(22, Some(party), 0);
        let [x, y, _] = local.monsters[0].position();
        let pos = [x, y, 0];
        let mut host = actor(pvf, pos, skill, 5, false)?;
        let mut remote = actor(pvf, pos, skill, 5, true)?;
        let key = host.skill_environment.bindings.shortcuts[0];
        assert_eq!(host.shortcut_status(skill.into(), 0).reason, None);
        let mut scene = crate::particle_scene::ParticleScene::default();
        let mut made = vec![];
        let mut created = None;
        for t in (1..5000).step_by(20) {
            let mut input = BindingInputContext::default();
            input.primary.set_key(key, t == 1);
            let held = host
                .skill_environment
                .bindings
                .sample(&mut input, &mut host.runtime, true);
            host.update(t, &held, None)?;
            if let Some(request) = host.runtime.pending_request().cloned()
                && request.state == CharacterState::Casting
            {
                remote.runtime.resources.now_ms = t;
                remote.receive_state(&StateRequest {
                    sent: true,
                    ..request
                })?;
            }
            host.apply_local_notifications()?;
            if t == 1 {
                assert_eq!(host.runtime.casting.map(|c| c.skill), Some(skill.into()));
                assert!(sound(
                    &host,
                    if skill == 59 {
                        "R_DROPSHIP_RADIO"
                    } else {
                        "FG_SPARROW_FACTORY"
                    }
                ));
                assert!(!sound(&host, "GN_THROW") && !sound(&host, "GN_SPARROW_FACTORY"));
                let debit = host
                    .skill_environment
                    .inventory
                    .take_request()
                    .context("missing cubes")?;
                assert_eq!((debit.len(), debit[0].id, debit[0].amount), (1, 3037, 2));
                assert!(remote.skill_environment.inventory.take_request().is_none());
            }
            let mut out = vec![];
            host.objects.publish_creations(0, &mut out)?;
            for msg in transfer(0, out)?
                .into_iter()
                .filter(|p| p.opcode == CREATE_PASSIVE_OBJECT)
            {
                let (p, data) = StationaryObjectPacket::<0>::decode_stationary_data(&msg.body)?;
                assert_eq!(p.owner, Some([0x111, 11]));
                if skill == 59 {
                    assert_eq!((p.index, p.parameter), (22223, 90));
                    assert_eq!(&data[..11], &[1, 0, 0, 0, 180, 0, 12, 0, 2, 1, 51]);
                } else {
                    assert_eq!((p.index, p.parameter), (22255, 8621));
                    assert_eq!(&data[2..5], &[2, 4, 1]);
                    assert_eq!(data[9..11], 52u16.to_le_bytes());
                    assert!(i32::from(p.position[0]) < pos[0]);
                }
                assert!(created.replace(msg.body.clone()).is_none());
                assert!(!remote.receive_mechanic_air(&msg.body, 1, t)?);
                let mut bad = msg.body.clone();
                let last = bad.len() - 4;
                bad[last] ^= 1;
                assert!(!remote.receive_mechanic_air(&bad, 0, t)?);
                assert!(remote.receive_mechanic_air(&msg.body, 0, t)?);
                assert!(!remote.receive_mechanic_air(&msg.body, 0, t)?);
                assert!(!remote.objects.instances[0].native_controls());
            }
            for p in [&mut host, &mut remote] {
                p.objects.advance(t, p.runtime.position(), true)?;
            }
            local.resolve_monster_summons(pvf, &room.collision, &mut host, &mut scene, t)?;
            let mut out = vec![];
            local.collect_peer([0x111, 11], [0; 2], t, &mut out)?;
            for msg in transfer(0, out)?
                .into_iter()
                .filter(|p| p.opcode == SUMMON_MONSTER)
            {
                let packet = SummonPacket::decode_body(&msg.body)?;
                assert_eq!(packet.source, [0x111, 11]);
                let row = &packet.monsters[0];
                assert_eq!(row.level, if skill == 59 { 51 } else { 52 });
                made.push(row.index);
                let mut bad = packet.clone();
                bad.monsters[0].level += 1;
                assert!(!guest.receive_summon(pvf, &room.collision, &remote, bad, t)?);
                assert!(guest.receive_summon(pvf, &room.collision, &remote, packet.clone(), t)?);
                assert!(!guest.receive_summon(pvf, &room.collision, &remote, packet, t)?);
            }
            if made.len() == 2 {
                break;
            }
        }
        made.sort_unstable();
        assert_eq!(
            made,
            if skill == 59 {
                [60013, 60014]
            } else {
                [60025, 60025]
            }
        );
        for battle in [&local, &guest] {
            assert_eq!(battle.monsters.len(), 3);
            for m in battle.monsters.iter().skip(1) {
                assert_eq!(m.source(), Some([0x111, 11]));
                assert!(m.air_machine.is_some());
            }
        }
        assert!(remote.objects.take_messages().is_empty());
        remote.leave_room_objects(5001)?;
        assert!(!remote.receive_mechanic_air(&created.unwrap(), 0, 5002)?);
    }
    Ok(())
}

/// 60041 待机附层是本机体 ETC 15。60018 使用自己的动作表，不能混入女枪的推进器。
#[test]
fn at_mechanic_air_boost_templates() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for (job, template) in [(2, 60018), (5, 60041)] {
        let (room, mut b, party) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
        let (_, mut guest, _) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
        b.install_control(11, Some(party), 0);
        guest.install_control(22, Some(party), 0);
        let [x, y, _] = b.monsters[0].position();
        let mut p = actor(pvf, [x, y, 0], 63, job, false)?;
        let mut mirror = actor(pvf, [x, y, 0], 63, job, true)?;
        let mut scene = crate::particle_scene::ParticleScene::default();
        for t in (1..2000).step_by(20) {
            let mut input = BindingInputContext::default();
            input
                .primary
                .set_key(p.skill_environment.bindings.shortcuts[0], t == 1);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut input, &mut p.runtime, true);
            p.update(t, &held, None)?;
            if let Some(request) = p.runtime.pending_request().cloned()
                && request.state == CharacterState::from_native(29)
            {
                mirror.runtime.resources.now_ms = t;
                mirror.receive_state(&StateRequest {
                    sent: true,
                    ..request
                })?;
            }
            p.apply_local_notifications()?;
            b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, t)?;
            if b.monsters.len() > 1 {
                break;
            }
        }
        let mut out = vec![];
        b.collect_peer([0x111, 11], [0; 2], 2000, &mut out)?;
        let msg = transfer(0, out)?
            .into_iter()
            .find(|msg| msg.opcode == SUMMON_MONSTER)
            .context("missing 16h")?;
        let packet = SummonPacket::decode_body(&msg.body)?;
        let mut bad = packet.clone();
        bad.monsters[0].index = if job == 5 { 60018 } else { 60041 };
        assert!(!guest.receive_summon(pvf, &room.collision, &mirror, bad, 2000)?);
        assert!(guest.receive_summon(pvf, &room.collision, &mirror, packet.clone(), 2000)?);
        assert!(!guest.receive_summon(pvf, &room.collision, &mirror, packet, 2000)?);
        let remote = &mut guest.monsters[1];
        remote.set_master(Some(11), 2000);
        remote.probe_attack(0, 2001)?;
        let identity = remote.identity();
        let count = remote.objects.instances.len();
        for skill in [6, 1, 4, 3, 5, 2, 0, 7] {
            let msg = dnf_protocol::peer::SkillEffectPacket {
                identity,
                skill,
                data: [],
            }
            .message();
            let p = dnf_protocol::peer::SkillEffectPacket::<0>::decode_body(&msg.body)?;
            assert!(!guest.receive_tempester_angle(22, p)?);
            assert_eq!(guest.receive_tempester_angle(11, p)?, skill < 7);
            let m = &guest.monsters[1];
            assert_eq!(m.objects.instances.len(), count);
            if skill < 7 {
                assert_eq!(
                    m.attack_motion.extra,
                    (skill != 0).then_some(usize::from(skill) + 2)
                );
            }
        }
        let m = b.monsters.get_mut(1).context("missing air robot")?;
        assert_eq!(m.info.monster_index, template);
        assert_eq!(m.source(), Some([0x111, 11]));
        let rear = m.data.extra_motion(9).context("missing boost body")?;
        assert_eq!(
            m.attached
                .iter()
                .filter(|(a, _)| a.layer == -1 && a.path == rear.body)
                .count(),
            1
        );
        let front = m.data.extra_motion(15);
        assert_eq!(front.is_some(), job == 5);
        if let Some(front) = front {
            assert_eq!(
                m.attached
                    .iter()
                    .filter(|(a, _)| a.layer == 2 && a.path == front.body)
                    .count(),
                1
            );
        }
        // 切换到导弹时关闭该攻击槽。最后 1500 毫秒进入预警，17 和 18 期间不再闪红。
        let life = p.runtime.skills.skills[&63].data.level_info[5][1];
        assert!(m.tempester_tint(m.created + life - 1501).is_none());
        assert!(m.tempester_tint(m.created + life - 1500).is_some());
        m.probe_attack(1, 2100)?;
        let index = m.data.attack_slot(1).unwrap();
        assert!(matches!(
            m.attack_timers[index],
            AttackTimer::Disabled | AttackTimer::DisabledRunning(_)
        ));
        assert!(m.native.sounds.contains(&"TEMPESTER_HATCH_OPEN"));
        // 收到的 17、18 只改变一次状态，测试中替换的 L3 不能覆盖导弹或自爆的伤害。
        let [network_id, object_id] = m.identity();
        for (state, now) in [(17, 2500), (18, 3000)] {
            let packet = dnf_protocol::peer::SetStatePacket {
                network_id,
                object_id,
                state,
                arguments: vec![],
            };
            assert_eq!(
                m.receive_air_state(&packet, &room.collision, now)?,
                Some(true)
            );
            assert_eq!(
                m.receive_air_state(&packet, &room.collision, now)?,
                Some(false)
            );
            assert!(m.tempester_tint(m.created + life - 1500).is_none());
            if state == 17 {
                assert!(m.tempester_rush_attack().is_none());
                assert!(m.native.sounds.contains(&"TEMPESTER_DIE"));
            } else {
                assert_eq!(m.tempester_rush_attack().unwrap().damage, 1739.);
                assert!(m.native.sounds.contains(&"TEMPESTER_RUSH"));
                assert!(
                    m.animation
                        .clip
                        .frames
                        .iter()
                        .all(|f| f.attack_boxes.is_empty())
                );
                for (slot, layer) in [(2, 1), (10, -1)] {
                    let path = &m.data.extra_motion(slot).unwrap().body;
                    assert_eq!(
                        m.attached
                            .iter()
                            .filter(|(a, _)| a.layer == layer && &a.path == path)
                            .count(),
                        1
                    );
                }
            }
        }
    }
    Ok(())
}

/// 两个距离从真实状态 29 跨过 16h 和 AI 选招，收端只用 1Ah 换机身，只有 15h 会产生攻击。
#[test]
fn at_mechanic_air_weapons() -> Result<()> {
    air_weapons(5, 60041)
}

/// 男机械风暴有独立的七档枪口偏移及导弹交替口，验证两端位置不完全一致时的收发。
#[test]
fn gunner_mechanic_air_weapons() -> Result<()> {
    air_weapons(2, 60018)
}

/// 从施放到两枚投射物完整通过 NUDPCore，接收前刻意偏移观察端机身。
fn air_weapons(job: u8, template: u16) -> Result<()> {
    use dnf_protocol::peer::{
        CHANGE_SKILL_EFFECT, ObjectMessage, ParticleMovement, PassiveObjectPacket,
        SkillEffectPacket,
    };
    let (pvf, maps) = antberr_archive();
    for (delta, weapon) in [([150, 0], 22224), ([430, 55], 22225)] {
        let (room, mut host, party) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
        let mut guest = Battle::load(pvf, maps, &room, false, 0)?;
        host.install_control(11, Some(party), 0);
        guest.install_control(22, Some(party), 0);
        let [x, y, _] = host.monsters[0].position();
        let pos = [x + delta[0], y + delta[1], 0];
        let mut p = actor(pvf, pos, 63, job, false)?;
        let mut q = actor(pvf, pos, 63, job, true)?;
        let other = super::actor(pvf, 22, [50, y, 0])?;
        for a in [&mut p, &mut q] {
            a.runtime.damage.clock = || 0;
            let s = &mut a.runtime.skills.skills.get_mut(&63).unwrap().data;
            s.level_info[1][1] = 613;
            s.level_info[2][1] = 375;
        }
        let mut scene = crate::particle_scene::ParticleScene::default();
        let mut keys = BindingInputContext::default();
        let mut parent = None;
        let mut shots = 0;
        let mut angles = 0;
        for t in (20..=3000).step_by(20) {
            let binding = &mut p.skill_environment.bindings;
            keys.primary.set_key(binding.shortcuts[0], t == 20);
            let held = binding.sample(&mut keys, &mut p.runtime, true);
            p.update(t, &held, Some(&room.collision))?;
            if let Some(request) = p.runtime.pending_request().cloned()
                && request.state == CharacterState::from_native(29)
            {
                q.runtime.resources.now_ms = t;
                q.receive_state(&StateRequest {
                    sent: true,
                    ..request
                })?;
            }
            p.apply_local_notifications()?;
            if parent.is_some() {
                host.update(&mut p, &room.collision, t, &[&other])?;
            }
            host.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, t)?;
            let mut out = vec![];
            host.collect_peer([0x111, 11], [0, 0], t, &mut out)?;
            for msg in transfer(0, out)? {
                match msg.opcode {
                    SUMMON_MONSTER => {
                        let packet = SummonPacket::decode_body(&msg.body)?;
                        if packet.monsters[0].index != template {
                            continue;
                        }
                        parent = Some(packet.monsters[0].identity);
                        assert!(guest.receive_summon(pvf, &room.collision, &q, packet, t)?);
                    }
                    CHANGE_SKILL_EFFECT => {
                        let Ok(angle) = SkillEffectPacket::<0>::decode_body(&msg.body) else {
                            continue;
                        };
                        if Some(angle.identity) != parent {
                            continue;
                        }
                        let before = guest.monsters[1].objects.instances.len();
                        assert!(guest.receive_tempester_angle(11, angle)?);
                        assert_eq!(guest.monsters[1].objects.instances.len(), before);
                        angles += 1;
                    }
                    CREATE_PASSIVE_OBJECT => {
                        if let Ok(packet) =
                            PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)
                            && packet.index == 22224
                            && weapon == 22224
                        {
                            assert_eq!(Some(packet.owner), parent);
                            assert_eq!(packet.parameter, 613);
                            assert_eq!(angles, shots + 1);
                            let [x, y, z] = guest.monsters[1].position();
                            guest.monsters[1].set_attack_position([x - 3, y + 1, z]);
                            let mut bad = packet.clone();
                            bad.motion.position[2] = i32::MIN;
                            assert!(!guest.receive_air_gun(11, &bad, t)?);
                            let mut bad = packet.clone();
                            bad.motion.life += 1;
                            assert!(!guest.receive_air_gun(11, &bad, t)?);
                            assert!(!guest.receive_air_gun(22, &packet, t)?);
                            assert!(guest.receive_air_gun(11, &packet, t)?);
                            assert_eq!(guest.monsters[1].objects.instances.last().unwrap().position(), packet.motion.position);
                            assert!(!guest.receive_air_gun(11, &packet, t)?);
                            shots += 1;
                        } else if let Ok(packet) =
                            StationaryObjectPacket::<8>::decode_body(&msg.body)
                            && packet.index == 22225
                            && weapon == 22225
                        {
                            assert_eq!(packet.owner, parent);
                            assert_eq!(packet.parameter, 375);
                            let [x, y, z] = guest.monsters[1].position();
                            guest.monsters[1].set_attack_position([x - 3, y + 1, z]);
                            let mut bad = packet.clone();
                            bad.position[2] = 0;
                            assert!(!guest.receive_tempester_missile(11, &bad, t)?);
                            let mut bad = packet.clone();
                            bad.data[6] ^= 1;
                            assert!(!guest.receive_tempester_missile(11, &bad, t)?);
                            assert!(!guest.receive_tempester_missile(22, &packet, t)?);
                            assert!(guest.receive_tempester_missile(11, &packet, t)?);
                            assert_eq!(guest.monsters[1].objects.instances.last().unwrap().position(), packet.position.map(i32::from));
                            assert!(!guest.receive_tempester_missile(11, &packet, t)?);
                            shots += 1;
                        }
                    }
                    _ => {
                        if let Some(message) =
                            ObjectMessage::decode(&msg, [0, 0], [0x111, 11], |id| guest.motion(id))?
                            && Some(message.identity()) == parent
                        {
                            guest.receive_object(11, message, &room.collision)?;
                        }
                    }
                }
            }
            if shots >= 2 {
                use dnf_protocol::peer::{HIT, HitPacket, SET_STATE, SetStatePacket};
                let o = &host.monsters[1].objects.instances[0];
                let uid = o.network_identity().unwrap();
                let [x, y, z] = o.position();
                for b in [&mut host, &mut guest] {
                    let m = &mut b.monsters[0];
                    m.set_attack_position([x, y, z - 25]);
                    m.set_master(Some(22), t);
                    m.hp = 100000;
                }
                host.resolve_projectiles(1, 1, &mut p, t, true)?;
                let mut wire = vec![];
                host.collect_peer([0x111, 11], [0, 0], t, &mut wire)?;
                let relevant = |m: &dnf_protocol::nudp::PeerMessage| match m.opcode {
                    SET_STATE => SetStatePacket::decode_body(&m.body)
                        .is_ok_and(|s| [s.network_id, s.object_id] == uid),
                    HIT => HitPacket::decode_body(&m.body).is_ok_and(|h| h.attacker == uid),
                    _ => false,
                };
                wire.retain(relevant);
                assert_eq!(wire.iter().map(|m|m.opcode).collect::<Vec<_>>(), [HIT], "{weapon} {x} {y} {z}");
                let hit = HitPacket::decode_body(&wire[0].body)?;
                if weapon == 22224 {
                    guest.monsters[1].objects.advance(t + 1000, pos, true)?;
                }
                assert!(guest.receive_hit(&mut q, hit.clone())?);
                assert!(!guest.receive_hit(&mut q, hit)?);
                if weapon == 22225 {
                    host.monsters[1].objects.advance(t + 10, pos, true)?;
                    host.resolve_projectiles(1, 1, &mut p, t + 10, true)?;
                    wire.clear();
                    host.collect_peer([0x111, 11], [0; 2], t + 10, &mut wire)?;
                    wire.retain(relevant);
                    assert_eq!(wire.iter().map(|m|m.opcode).collect::<Vec<_>>(), [SET_STATE, HIT]);
                    let state = SetStatePacket::decode_body(&wire[0].body)?;
                    assert_eq!(state.state, 3);
                    guest.monsters[1].last = Some(t + 10);
                    assert!(guest.receive_object(11, ObjectMessage::State(state), &room.collision)?);
                    let hit = HitPacket::decode_body(&wire[1].body)?;
                    assert!(guest.receive_hit(&mut q, hit.clone())?);
                    assert!(!guest.receive_hit(&mut q, hit)?);
                }
                break;
            }
        }
        assert_eq!(shots, 2, "{weapon}");
    }
    Ok(())
}
