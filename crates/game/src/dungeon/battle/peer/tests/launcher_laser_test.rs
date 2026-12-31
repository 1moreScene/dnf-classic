//! 激光、压缩量子炮的真实受体判交。角色与物件由 05、15 重放，怪物只在其控制席扣血。
use super::*;
use crate::{
    character::{StateRequest, movement::MovementDirection},
    input::BindingInputContext,
};

/// 角色、技能装入、手炮、材料和虚拟按键共用正式入口。
fn launcher(
    a: &Archive,
    job: u8,
    id: i32,
    owner: u16,
    at: [f32; 3],
    local: bool,
    right: bool,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, at, 3, 0, 60, 2)?;
    let mut skills = vec![[39, 5], [41, 1], [71, 1]];
    if job == 5 {
        skills.push([93, 1]);
    }
    p.install_skills(a, &skills)?;
    p.runtime.network_identity = Some([0x111, owner]);
    p.skill_environment.network_identity = p.runtime.network_identity;
    p.runtime.controlling = local;
    p.runtime.physics.locally_controlled = local;
    p.objects.install_scene([0x111, owner], !local, [].into());
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.runtime.skill_input.entries[0] = Some(id);
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 10,
            ..Default::default()
        });
    p.runtime.damage.clock = || 0;
    p.runtime.attributes.weapon_attack[0].base = 100;
    p.refresh_attributes()?;
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 通过发起席的同一批通知完成角色动作与物件切段，接收方绝不自行创建。
fn relay(
    p: &mut PlayerCharacter,
    q: &mut PlayerCharacter,
    id: i32,
    seat: u8,
    now: i32,
) -> Result<()> {
    let mut wire = Vec::new();
    p.apply_notifications(Some(&mut wire))?;
    p.objects.publish_creations(seat, &mut wire)?;
    wire.extend(p.objects.take_messages());
    for msg in wire {
        match msg.opcode {
            SET_STATE => {
                let s = SetStatePacket::decode_body(&msg.body)?;
                if Some([s.network_id, s.object_id]) == q.runtime.network_identity {
                    q.receive_state(&StateRequest {
                        state: CharacterState::from_native(s.state.into()),
                        arguments: s.arguments,
                        priority: 1,
                        sent: true,
                    })?;
                } else {
                    q.objects.receive_object_state(&s, now)?;
                }
            }
            CREATE_PASSIVE_OBJECT => {
                if id == 39 {
                    assert!(q.receive_gunner_stationary(
                        StationaryObjectPacket::<0>::decode_body(&msg.body)?,
                        seat
                    )?);
                } else {
                    assert!(q.receive_extruder(
                        StationaryObjectPacket::<12>::decode_body(&msg.body)?,
                        seat
                    )?);
                }
            }
            _ => {}
        }
    }
    assert!(q.objects.take_messages().is_empty());
    Ok(())
}

/// 将同一张地图的施放席和怪物控制席对调，普通光束、球体接触和抓取爆炸分别只接受一次 13。
#[test]
fn gunner_launcher_laser_room_hit() -> Result<()> {
    laser_room_hit(2)
}

/// 女枪两席使用 ATGunner.chr、女枪 SKL、超温重火器和女枪激光炮的发射位置。
#[test]
fn at_launcher_laser_room_hit() -> Result<()> {
    laser_room_hit(5)
}

/// 双端独立实例通过 15、05、1A、13 验证同一抓取目标的移动、爆炸、释放与伤害。
fn laser_room_hit(job: u8) -> Result<()> {
    let (a, maps) = antberr_archive();
    for (id, seat) in [(39, 0), (39, 1), (71, 0), (71, 1)] {
        let (room, mut cast, party) = placement_with_maps(a, maps, 3, 0, 1)?;
        let mut target = Battle::load(a, maps, &room, false, 0)?;
        let (owner, receiver) = if seat == 0 { (11, 22) } else { (22, 11) };
        cast.install_control(owner, Some(party.clone()), 0);
        target.install_control(receiver, Some(party), 0);
        for side in [&mut cast, &mut target] {
            let m = &mut side.monsters[0];
            m.next_think = 10000;
            m.hp = 1000000;
            m.set_master(Some(receiver), 0);
            // 此回放单独推进攻击和抓取，先与正式地图更新一样进入怪物首个有效帧。
            m.animation.advance(0)?;
            assert!(m.has_damage_box());
        }
        let victim = cast.monsters[0].identity();
        let [x, y, _] = cast.monsters[0].position();
        let right = seat == 0;
        let reach = match (job, id) {
            (5, 39) => 270,
            (_, 39) => 303,
            _ => 188,
        };
        let origin = [
            (x + if right { -reach } else { reach }) as f32,
            y as f32,
            0.,
        ];
        let mut p = launcher(a, job, id, owner, origin, true, right)?;
        let mut q = launcher(a, job, id, owner, origin, false, right)?;
        let mut input = BindingInputContext::default();
        let mut first = None;
        let mut late_target = None;
        let mut blast = false;
        let mut held = false;
        for now in (1..=5001).step_by(10) {
            cast.install_native_targets(&mut p, &[])?;
            target.install_native_targets(&mut q, &[])?;
            q.update(now, &Default::default(), None)?;
            let b = &mut p.skill_environment.bindings;
            input.primary.set_key(b.shortcuts[0], now == 1);
            let down = b.sample(&mut input, &mut p.runtime, true);
            p.update(now, &down, None)?;
            relay(&mut p, &mut q, id, seat, now)?;
            if let Some(uid) = first {
                let m = &mut target.monsters[0];
                let suspension = q.body_hold(victim);
                m.sync_wave_hold(suspension, &room.collision, now, true)?;
                m.sync_hold(now, true)?;
                m.animation.advance(now)?;
                held |= m.state == State::Held && m.position()[0] != x;
                let Some(ball) = q
                    .objects
                    .instances
                    .first()
                    .filter(|o| o.extruder_direct(victim))
                else {
                    continue;
                };
                assert_eq!(ball.network_identity(), Some(uid));
                // 令普通抽签必定 STUCK，667BD0 的指定命中必须仍然成功。
                q.runtime.attributes.stuck_on_attack = 1000.;
                cast.resolve_controlled_areas(&mut p, now, true)?;
                assert!(cast.hits.is_empty());
                let before = target.monsters[0].hp;
                target.resolve_controlled_areas(&mut q, now, true)?;
                target.resolve_controlled_areas(&mut q, now, true)?;
                assert_eq!(target.hits.len(), 1);
                let packet = HitPacket::decode_body(&target.hits.pop().unwrap().encode_body())?;
                assert_eq!(
                    (packet.attacker, packet.target, packet.stuck),
                    (uid, victim, false)
                );
                assert!(target.monsters[0].hp < before);
                assert!(!cast.receive_area_hit(owner, &mut p, &packet)?);
                let mut invalid = packet.clone();
                invalid.stuck = true;
                assert!(!cast.receive_area_hit(receiver, &mut p, &invalid)?);
                assert!(!cast.receive_hit(&mut p, packet.clone())?);
                assert!(cast.receive_area_hit(receiver, &mut p, &packet)?);
                assert!(!cast.receive_area_hit(receiver, &mut p, &packet)?);
                assert!(p.body_hold(victim).is_none() && q.body_hold(victim).is_none());
                let m = &mut target.monsters[0];
                m.sync_wave_hold(None, &room.collision, now, true)?;
                m.sync_hold(now, true)?;
                assert_ne!(m.state, State::Held);
                blast = true;
                break;
            }
            let Some(o) = p.objects.instances.first().filter(|o| o.attack_enabled) else {
                continue;
            };
            let m = &cast.monsters[0];
            let frame = m.animation.current_frame().context("未找到怪物受击帧")?;
            let Some(bounds) = crate::collision::intersect_animation_boxes(
                o.attack_box_slice(),
                o.position(),
                o.motion.right,
                &frame.damage_boxes,
                m.position(),
                m.right,
            ) else {
                continue;
            };
            let uid = o.network_identity().context("缺少攻击物件身份")?;
            let packet =
                crate::global::network::SendHitObjectPacketWithNoStuck(&mut p, uid, victim, bounds);
            let packet = HitPacket::decode_body(&packet.encode_body())?;
            for (side, actor) in [(&mut cast, &mut p), (&mut target, &mut q)] {
                assert!(side.receive_hit(actor, packet.clone())?);
                assert!(!side.receive_hit(actor, packet.clone())?);
            }
            first = Some(uid);
            if id == 39 {
                break;
            }
            assert!(p.body_hold(victim).is_some() && q.body_hold(victim).is_none());
            let msg = p
                .objects
                .take_messages()
                .into_iter()
                .find(|v| v.opcode == CHANGE_SKILL_EFFECT)
                .context("未发送抓取身份")?;
            let packet = SkillEffectPacket::<4>::decode_body(&msg.body)?;
            let mut local = actor(a, receiver, [x, y, 0])?;
            assert!(target.receive_remote_skill_effect(owner, seat, &mut q, &mut local, &msg.body, None, now)?);
            assert!(!q.objects.instances[0].receive_extruder_target(packet));
            late_target = Some((local, msg.body));
        }
        let uid = first.context("未发生首次判交")?;
        assert_eq!(
            (held, blast),
            (id == 71, id == 71),
            "job={job}, skill={id}, seat={seat}"
        );
        // 17h 确认回收，更新清出物件表后再交付原来的 1Ah。无受体不能误报双刀解码失败。
        if let Some((mut local, body)) = late_target {
            let now = q.runtime.resources.now_ms + 1;
            q.objects.receive_destroy(uid)?;
            q.update(now, &Default::default(), None)?;
            assert!(q.objects.instances.iter().all(|o| o.network_identity() != Some(uid)));
            assert!(!target.receive_remote_skill_effect(owner, seat, &mut q, &mut local, &body, None, now)?);
            assert!(q.body_hold(victim).is_none());
        }
        assert_eq!(cast.monsters[0].hp, 1000000);
        assert!(cast.monsters[0].take_damage_reports().is_empty());
        assert!(target.monsters[0].hp < 1000000);
        assert_eq!(
            target.monsters[0]
                .take_damage_reports()
                .iter()
                .filter(|r| r.attacker == uid && r.applied > 0)
                .count(),
            1
        );
    }
    Ok(())
}
