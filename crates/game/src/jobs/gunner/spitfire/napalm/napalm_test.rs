//! 原始按键、05h、1Ah、运动 15h、定点 15h、指定接触和 17h。
use super::*;
#[path = "tests/at_spitfire_photon_test.rs"]
mod at_spitfire_photon;
#[path = "tests/switch_test.rs"]
mod switch;
use crate::{
    action::{Candidate, Key, Kind},
    character::{
        StateRequest,
        equipment_effects::{AuraActor, AuraChanges},
        skill_use::SkillShortcut,
    },
    input::BindingInputContext,
};
use dnf_protocol::peer::{
    CHANGE_SKILL_EFFECT, CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket,
    PassiveObjectHeader, SET_STATE, SetStatePacket, StationaryObjectPacket,
};

/// 安装正式的职业、技能与材料背包。只在本次运行改动一份技能表。
fn player(a: &Archive, level: u8, right: bool, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 2, [700., 300., 0.], 0, 0, 60, 4)?;
    let owner = [0x111, 11];
    p.runtime.network_identity = Some(owner);
    p.runtime.controlling = !remote;
    p.objects.install_scene(owner, remote, [].into());
    p.install_skills(a, &[[53, level]])?;
    p.runtime.skill_input.entries[0] = Some(NAPALM);
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    if level == 7 {
        let s = p.runtime.skills.skills.get_mut(&NAPALM).unwrap();
        for (i, slot) in s.data.static_data.iter_mut().enumerate() {
            *slot += i as i32 + 1;
        }
        for col in &mut s.data.level_info {
            col[6] += 11;
        }
        s.data.level_info[1][0] += 7;
    }
    if !remote {
        assert_eq!(p.shortcut_status(NAPALM, 0).reason, Some("materials"));
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 10,
                ..Default::default()
            });
    }
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 持续触控和键盘最终由相同的快捷栏按住状态驱动。
fn sample(
    p: &mut PlayerCharacter,
    keys: &mut BindingInputContext,
    now: i32,
    down: bool,
) -> Result<()> {
    let b = &mut p.skill_environment.bindings;
    keys.primary.set_key(b.shortcuts[0], down);
    let held = b.sample(keys, &mut p.runtime, true);
    p.update(now, &held, None)
}

/// 设置动画独立的受体，站在火焰区中或其外，分别检查同队和敌方。
fn target(id: u16, team: u16, at: [i32; 3]) -> (Candidate, AuraActor) {
    let identity = [0x211, id];
    (
        Candidate {
            key: Key::Monster(identity),
            network: Some(identity),
            kind: Kind::Monster(1),
            team: Some(i32::from(team)),
            position: at,
            right: true,
            level: 60,
            hp: Some(100),
            max: Some(100),
            mp: None,
            alive: true,
            confused: false,
            master: None,
            ai_target: None,
            attack: None,
            velocity: None,
        },
        AuraActor {
            identity,
            position: at,
            team,
            excluded: false,
        },
    )
}

/// 地狱烈炎和光子爆弹都由 67D57F 提交接触。比较逐轮收取与前两轮同时收取。
#[derive(Default)]
struct AreaHits {
    ticks: u16,
    delayed: Option<dnf_protocol::peer::HitPacket>,
}

impl AreaHits {
    /// 使用实际成员的脚底坐标。逐轮模式下刻意复用同一种子，同轮重复投递只准通过一次。
    fn receive(
        &mut self,
        peer: &mut PlayerCharacter,
        source: &crate::passive_object::PassiveObject,
        target: [u16; 2],
        bounds: crate::collision::CollisionBox,
        batch: bool,
    ) {
        self.ticks += 1;
        let other = peer.objects.instances.iter_mut()
            .find(|o| o.local_identity() == source.local_identity()).unwrap();
        assert!(other.take_native_contact_for(Key::Character(target)).is_none());
        let (contact_x_bits, contact_remaining) = crate::combat::hit_dispatch::quantize_hit_contact(bounds);
        let packet = dnf_protocol::peer::HitPacket {
            attacker: source.local_identity(),
            target,
            contact_x_bits,
            contact_remaining,
            stuck: false,
            random_seed: if batch { self.ticks } else { 0 },
        };
        if batch && self.ticks == 1 {
            self.delayed = Some(packet);
            return;
        }
        for hit in self.delayed.take().into_iter().chain([packet]) {
            assert!(!other.accept_character_notification(&dnf_protocol::peer::HitPacket {
                target: [target[0], target[1] + 1],
                ..hit.clone()
            }));
            assert!(other.accept_character_notification(&hit));
            assert!(!other.accept_character_notification(&hit));
        }
    }

    /// 必须实际收到第二轮，防止首轮一直排队也能通过。
    fn verify(&self) {
        assert!(self.ticks >= 2 && self.delayed.is_none());
    }
}

/// 分别模拟单击、满蓄后松开、整段不松手，观察席不持有按键。跨席重复包和错包不能重建。
#[test]
fn spitfire_napalm_charge_peer() -> Result<()> {
    let a = crate::test_archive()?;
    for (rank, right, seat) in [(1, true, 0), (7, false, 1), (12, true, 2)] {
        let mut host = player(&a, rank, right, false)?;
        let mut peer = player(&a, rank, right, true)?;
        let s = &host.runtime.skills.skills[&NAPALM];
        let base = s.attack_percent(0, None);
        let fixed = s.fixed_damage(5, None);
        let duration = s.level_data(6, s.level, None);
        let scale = if rank == 1 {
            100
        } else {
            s.static_data(3, None)
        };
        let radius_scale = if rank == 1 {
            100
        } else {
            s.static_data(4, None)
        };
        let diameter = s.level_data(1, s.level, None) * radius_scale / 100;
        let divisor = s.level_data(1, 1, None);
        let interval = s.static_data(0, None);
        let slow = [
            s.level_data(3, s.level, None),
            s.level_data(4, s.level, None),
        ];
        let mut keys = BindingInputContext::default();
        let mut counts = [0; 4];
        let mut spent = 0;
        let mut full = false;
        let mut paused = None;
        let mut start = None;
        let mut contacts = 0;
        let mut hits = AreaHits::default();
        let mut fire = false;
        let mut light = false;
        host.particles.set_effect_rate(2);
        host.runtime.damage.clock = || 0;
        let mut changes = AuraChanges::default();
        let mut replica = AuraChanges::default();
        for now in (10..duration + 6000).step_by(10) {
            let held = now == 10 || rank == 12 || rank == 7 && !full;
            sample(&mut host, &mut keys, now, held)?;
            peer.update(now, &Default::default(), None)?;
            let mut out = vec![];
            host.apply_notifications(Some(&mut out))?;
            if let Some(items) = host.skill_environment.inventory.take_request() {
                for item in items {
                    assert_eq!(item.id, 3037);
                    spent += item.amount;
                }
            }
            if now == 10 {
                assert_eq!(host.runtime.action.state, CharacterState::NormalAttack);
                assert!(host.runtime.casting_gauge_width().is_some());
                assert!(matches!(
                    host.skill_shortcut(53).0,
                    SkillShortcut::InputOnly
                ));
            }
            let progress = host.skill_hold(53).unwrap();
            if rank == 7 && progress.active && progress.progress > 0. && paused.is_none() {
                host.runtime.pause_for_hit(80)?;
                peer.runtime.pause_for_hit(80)?;
                paused = Some((now, progress.progress));
            }
            if let Some((t, value)) = paused
                && now - t < 80
            {
                assert_eq!(progress.progress, value);
            }
            full |= progress.active && progress.progress == 1.;
            host.advance_particles(&a)?;
            for particle in &host.particles.particles {
                if let crate::particle_scene::Visual::Animation(path, _) = &particle.visual {
                    if path.ends_with("/areafire1.ani") {
                        assert!(particle.overlay.as_ref().unwrap().0.ends_with("/areafire2.ani"));
                        fire = true;
                    }
                    light |= path.ends_with("/firelight1.ani") || path.ends_with("/firelight2.ani");
                }
            }
            host.objects.publish_creations(seat, &mut out)?;
            host.objects.publish_removals(&mut out)?;
            out.extend(host.objects.take_messages());
            for msg in out {
                match msg.opcode {
                    SET_STATE => {
                        let s = SetStatePacket::decode_body(&msg.body)?;
                        if Some([s.network_id, s.object_id]) == host.runtime.network_identity {
                            let state = CharacterState::from_native(i32::from(s.state));
                            peer.receive_state(&StateRequest {
                                state,
                                arguments: s.arguments,
                                priority: 1,
                                sent: true,
                            })?;
                        }
                    }
                    CHANGE_SKILL_EFFECT => {
                        let p = SkillEffectPacket::<4>::decode_body(&msg.body)?;
                        assert_eq!(p.skill, 53);
                        assert!(peer.receive_napalm_release(p.clone())?);
                        assert!(!peer.receive_napalm_release(p)?);
                        counts[0] += 1;
                    }
                    CREATE_PASSIVE_OBJECT => {
                        let h = PassiveObjectHeader::decode(&msg.body)?;
                        if h.moving {
                            let p = Packet::decode_particle(&msg.body)?;
                            assert_eq!(p.index, BOMB);
                            assert_eq!(p.motion.right, right);
                            assert_eq!(p.parameter, duration);
                            assert_eq!(p.data.len(), 18);
                            let mut bad = p.clone();
                            bad.data[3] ^= 1;
                            assert!(!peer.receive_napalm(bad, seat, now)?);
                            assert!(peer.receive_napalm(p.clone(), seat, now)?);
                            assert!(!peer.receive_napalm(p, seat, now)?);
                            for who in [&host, &peer] {
                                let o = &who.objects.instances[0];
                                assert!(!o.attack_enabled);
                                assert_eq!(o.body_scale(), diameter as f32 / divisor as f32);
                                assert_eq!(o.attack.as_ref().unwrap().damage, fixed as f32);
                            }
                            counts[1] += 1;
                        } else {
                            let p = StationaryObjectPacket::<2>::decode_body(&msg.body)?;
                            assert_eq!(p.index, 22210);
                            assert_eq!(p.parameter, base * scale / 100 - 100);
                            assert_eq!(i32::from(u16::from_le_bytes(p.data)), diameter);
                            assert_eq!(peer.receive_source_child(&p, seat, now)?, Some(true));
                            assert_eq!(peer.receive_source_child(&p, seat, now)?, Some(false));
                            for who in [&mut host, &mut peer] {
                                let child = who
                                    .objects
                                    .instances
                                    .iter()
                                    .find(|o| o.definition.index == 22210)
                                    .unwrap();
                                assert_eq!(
                                    child.attack.as_ref().unwrap().damage_bonus,
                                    p.parameter
                                );
                                assert_eq!(child.attached.len(), 1);
                                assert!(child.attack_enabled);
                                assert!((child.body_scale() - diameter as f32 / 174.).abs() < 1e-5);
                            }
                            counts[2] += 1;
                            start = Some(now);
                        }
                    }
                    DESTROY_OBJECT => {
                        peer.objects
                            .receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?;
                        counts[3] += 1;
                    }
                    _ => {}
                }
            }
            if let Some(t) = start
                && now - t < duration
                && let Some(o) = host
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 22209)
            {
                let at = o.position();
                assert_eq!(o.attached.len(), 2);
                let mut sample = [target(1, 1, at), target(2, 1, at), target(3, 0, at)];
                sample[1].0.key = Key::Character(sample[1].1.identity);
                sample[1].0.kind = Kind::Apc;
                let owner = host.runtime.network_identity.unwrap();
                assert!(host.has_auras());
                changes.begin(&sample.map(|p| p.1));
                changes.source(&host.runtime, host.skill_environment.modifier.mode);
                replica.begin(&sample.map(|p| p.1));
                replica.source(&peer.runtime, peer.skill_environment.modifier.mode);
                peer.objects.install_scene(owner, true, sample.map(|p| p.0).to_vec().into());
                peer.objects.scan_object_auras(now, 0, &sample.map(|p| p.1), &mut replica);
                host.objects
                    .install_scene(owner, false, sample.map(|p| p.0).to_vec().into());
                host.objects
                    .scan_object_auras(now, 0, &sample.map(|p| p.1), &mut changes);
                let mut rows = vec![];
                changes.append_to(&mut rows);
                assert_eq!(rows.len(), 4);
                for (id, change) in rows {
                    assert_ne!(id[1], 3);
                    assert!(change.percent);
                    assert_eq!(
                        change.value,
                        -0.1 * slow[usize::from(change.kind == 8)] as f32
                    );
                }
                let o = host
                    .objects
                    .instances
                    .iter_mut()
                    .find(|o| o.definition.index == 22209)
                    .unwrap();
                for (c, _) in sample {
                    if let Some((bounds, flags)) = o.take_native_contact_for(c.key) {
                        assert_eq!(flags, [1, 1]);
                        assert_eq!(bounds.origin, at.map(|x| x as f32));
                        assert!(now - t >= interval);
                        contacts += 1;
                        assert!(o.take_native_contact_for(c.key).is_none());
                        if let Key::Character(target) = c.key {
                            hits.receive(&mut peer, o, target, bounds, rank == 7);
                        }
                    }
                }
            }
            // 9459A1 收到 17h 时先标为已销毁。对象表在下一次房间更新才回收实例。
            if counts[3] == 2 && host.objects.instances.is_empty() && peer.objects.instances.is_empty() {
                break;
            }
        }
        assert!(fire && light, "missing NapalmBomb graphics fire={fire} light={light}");
        assert_eq!(full, rank != 1);
        assert_eq!(spent, 2);
        assert_eq!(counts, [1, 1, 1, 2]);
        assert!(contacts > 0 && contacts % 2 == 0);
        hits.verify();
        assert!(host.objects.instances.is_empty() && peer.objects.instances.is_empty());
        assert!(!host.has_auras() && !peer.has_auras());
        changes.begin(&[]);
        let mut rows = vec![];
        changes.append_to(&mut rows);
        assert!(rows.is_empty());
        assert!(peer.objects.take_messages().is_empty());
    }
    Ok(())
}

/// 本次长按起效后受击或换房，撤销读条、蓄力层和未发射的对象，松手不再补发。
#[test]
fn spitfire_napalm_cancel() -> Result<()> {
    let a = crate::test_archive()?;
    for room in [false, true] {
        let mut p = player(&a, 1, true, false)?;
        let mut keys = BindingInputContext::default();
        for now in (10..=1500).step_by(10) {
            sample(&mut p, &mut keys, now, true)?;
            p.apply_local_notifications()?;
            if p.skill_hold(53).unwrap().progress > 0. {
                if room {
                    p.leave_room_objects(now)?;
                } else {
                    p.receive_state(&StateRequest {
                        state: CharacterState::Standing,
                        arguments: vec![],
                        priority: 1,
                        sent: true,
                    })?;
                }
                break;
            }
        }
        assert!(!p.skill_hold(53).unwrap().active);
        assert!(p.runtime.casting_gauge_width().is_none());
        assert!(
            !p.effects
                .animations
                .iter()
                .any(|v| v.attached && v.path.contains("charge0"))
        );
        sample(&mut p, &mut keys, 1550, false)?;
        p.apply_local_notifications()?;
        assert!(p.objects.instances.is_empty() && p.take_napalm_release().is_none());
    }
    Ok(())
}

/// 方向指令末键独立于快捷键。切到决斗场表后再比较实际读条、蓄满和发射包。
#[test]
fn spitfire_napalm_pvp_command() -> Result<()> {
    use crate::character::input::LogicalKey;
    let a = crate::test_archive()?;
    let mut host = player(&a, 5, true, false)?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    host.install_pvp_skills(&a, &table, &[])?;
    host.runtime.skill_input.entries[0] = None;
    let [left, down, right, skill] = [
        LogicalKey::Left,
        LogicalKey::Down,
        LogicalKey::Right,
        LogicalKey::Skill,
    ]
    .map(|key| host.skill_environment.bindings.keys[&(key as i32)].key);
    let s = &host.runtime.skills.skills[&NAPALM];
    let m = &mut host.skill_environment.modifier;
    let duration = s.level_data(6, s.level, Some(m));
    let cast = s.casting_time(m) * 1000 / host.runtime.resources.attributes.cast_speed;
    let damage = s.fixed_damage(5, Some(m));
    let diameter = s.level_data(1, s.level, Some(m)) * s.static_data(4, Some(m)) / 100;
    let mut keys = BindingInputContext::default();
    let mut full = false;
    let mut fired = false;
    for t in (10..=3000).step_by(10) {
        keys.primary.set_key(left, t == 10);
        keys.primary.set_key(down, t == 30);
        keys.primary.set_key(right, t == 50);
        keys.primary.set_key(skill, t >= 70 && !full);
        let held = host.skill_environment.bindings.sample(&mut keys, &mut host.runtime, true);
        host.update(t, &held, None)?;
        host.apply_local_notifications()?;
        if t == 70 {
            assert_eq!(host.runtime.skill_effects.shooting_cast, Some((t, cast)));
        }
        if let Some(o) = host.objects.instances.iter().find(|o| o.definition.index == u32::from(BOMB)) {
            assert!(full);
            assert_eq!(o.level, duration);
            assert_eq!(o.attack.as_ref().unwrap().damage, damage as f32);
            let s = &host.runtime.skills.skills[&NAPALM];
            assert_eq!(o.body_scale(), diameter as f32 / s.level_data(1, 1, None) as f32);
            fired = true;
            break;
        }
        full |= host.skill_hold(NAPALM).unwrap().progress == 1.;
    }
    assert!(fired);
    Ok(())
}

/// 实际双端的 28、8 两次收包间隔相差一帧。只认同一次松手与同一条运动创建。
#[test]
fn napalm_peer_state_interval() -> Result<()> {
    let a = crate::test_archive()?;
    for (female, gap) in [(false, 40), (true, 40), (false, -40), (true, -40)] {
        let actor = |remote| {
            if female {
                at_spitfire_photon::goddess(&a, remote, 1)
            } else {
                player(&a, 1, true, remote)
            }
        };
        let mut host = actor(false)?;
        let mut peer = actor(true)?;
        let mut keys = BindingInputContext::default();
        let mut shift = 0;
        let mut counts = [0; 3];
        let seat = u8::from(female);
        let release = 40 + if female { 800 } else { 520 };
        for now in (40..=1200).step_by(40) {
            sample(&mut host, &mut keys, now, now < release)?;
            let mut out = vec![];
            host.apply_notifications(Some(&mut out))?;
            host.objects.publish_creations(seat, &mut out)?;
            for msg in out {
                match msg.opcode {
                    SET_STATE => {
                        let s = SetStatePacket::decode_body(&msg.body)?;
                        if s.state == CharacterState::NormalAttack.native_code() as u8 {
                            shift = gap;
                        }
                        peer.update(now + shift, &Default::default(), None)?;
                        peer.receive_state(&StateRequest {
                            state: CharacterState::from_native(i32::from(s.state)),
                            arguments: s.arguments,
                            priority: 1,
                            sent: true,
                        })?;
                        counts[0] += 1;
                    }
                    CHANGE_SKILL_EFFECT => {
                        let p = SkillEffectPacket::<4>::decode_body(&msg.body)?;
                        assert!(peer.receive_napalm_release(p.clone())?);
                        assert!(!peer.receive_napalm_release(p)?);
                        counts[1] += 1;
                    }
                    CREATE_PASSIVE_OBJECT if PassiveObjectHeader::decode(&msg.body)?.moving => {
                        let p = Packet::decode_particle(&msg.body)?;
                        // 15h 迟到时观察席已播枪口光，必须保留当次属性快照，仍然只能建一枚。
                        if gap < 0 {
                            peer.update(now + shift, &Default::default(), None)?;
                            let launch = peer.profession.gunner().unwrap().napalm.as_ref().unwrap()
                                .expected.as_ref().unwrap();
                            let mut mixed = p.clone();
                            let low = launch.columns.words(*launch.possible.start())?;
                            let high = launch.columns.words(*launch.possible.end())?;
                            assert_ne!(&low[..2], &high[..2]);
                            mixed.data[..2].copy_from_slice(&low[..2]);
                            mixed.data[2..6].copy_from_slice(&high[2..6]);
                            assert!(!peer.receive_napalm(mixed, seat, now + shift)?);
                        }
                        let mut bad = p.clone();
                        bad.data[3] ^= 1;
                        assert!(!peer.receive_napalm(bad, seat, now + shift)?);
                        let mut bad = p.clone();
                        bad.data.pop();
                        assert!(!peer.receive_napalm(bad, seat, now + shift)?);
                        assert!(!peer.receive_napalm(p.clone(), 1 - seat, now + shift)?);
                        assert!(peer.receive_napalm(p.clone(), seat, now + shift)?, "female={female} gap={gap}");
                        assert!(!peer.receive_napalm(p, seat, now + shift)?);
                        counts[2] += 1;
                    }
                    _ => {}
                }
            }
            if counts[2] > 0 {
                break;
            }
        }
        assert_eq!(counts, [2, 1, 1]);
    }
    Ok(())
}
