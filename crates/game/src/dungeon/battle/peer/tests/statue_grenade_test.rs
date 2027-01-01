//! 堕落的盗贼 6204 首行石像。MOB 选择 30536，PTL 只提供运动块。
use super::*;

/// 取 6204 实际摆放和等级，不指定动作或对齐受体。玩家在石像前方站立直到第一枚结束。
#[test]
fn statue_grenade_natural() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, _) = monster_audit::audit_room(pvf, maps, [50, 6204, 0, 1082, 51, 0], 0)?;
    let mut battle = Battle::load(pvf, maps, &room, false, 0)?;
    battle.install_control(11, None, 0);
    let [x, y, _] = battle.monsters[0].position();
    let mut p = actor(pvf, 11, [x + 300, y, 0])?;
    p.runtime.damage.random.borrow_mut().seed = 123;
    p.runtime
        .attributes
        .set_base("[stuck resistance]", -100000)?;
    p.runtime.attributes.set_base("[hp max]", 1_000_000)?;
    p.runtime.assign_hp(1_000_000, true);
    let hp = p.runtime.hp.value;
    let mut fired = false;
    for now in (0..=20000).step_by(20) {
        p.update(now, &Default::default(), Some(&room.collision))?;
        battle.update(&mut p, &room.collision, now, &[])?;
        battle.finish_solo_frame()?;
        let m = &battle.monsters[0];
        if let Some(o) = m
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 30536)
        {
            if !fired {
                assert!(matches!(m.state, State::Attack(i) if m.data.skills[i].index == 0));
                assert_eq!(o.getState(), Some(2));
                assert_eq!(o.position()[2], 97);
                fired = true;
            }
        } else if fired {
            assert!(p.runtime.hp.value < hp);
            return Ok(());
        }
    }
    anyhow::bail!("未观察到自然发射与回收，发射={fired}")
}

/// 真实发射帧和 15h 之后，让两席逐帧推进原弹道并按 05h、09h、17h 换段与回收。
#[test]
fn statue_grenade_party() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut host, party) = placement_with_maps(pvf, maps, 6204, 0, 51)?;
    let map = &room.collision;
    let mut peer = Battle::load(pvf, maps, &room, false, 0)?;
    for (b, seat) in [(&mut host, 11), (&mut peer, 22)] {
        b.install_control(seat, Some(party), 0);
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, 1082);
        m.set_master(Some(11), 0);
        m.right = true;
        m.next_attack = i32::MAX;
        m.switch(State::Attack(m.data.attack_slot(0).context("石像攻击")?), 0)?;
    }
    let [x, y, _] = host.monsters[0].position();
    let mut a = actor(pvf, 11, [x + 140, y, 0])?;
    let mut b = actor(pvf, 22, [x + 140, y, 0])?;
    for actor in [&mut a, &mut b] {
        actor
            .runtime
            .attributes
            .set_base("[stuck resistance]", -100000)?;
    }
    let hp = [a.runtime.hp.value, b.runtime.hp.value];
    let mut born = None;
    let mut identity = None;
    let mut states = Vec::new();
    let mut rebounds = 0;
    let mut removed = None;
    for now in (0..=4200).step_by(10) {
        for (battle, actor) in [(&host, &mut a), (&peer, &mut b)] {
            if let Some(o) = battle.monsters[0].objects.instances.first()
                && o.getState() == Some(3)
            {
                // 让两名受体都在滚动终点，飞行和滚动的 DAMAGE BOX 不能当作攻击框。
                let [x, y, _] = o.position();
                actor.runtime.physics.axes[0].position = x as f32;
                actor.runtime.physics.axes[1].position = y as f32;
            }
            actor.update(now, &Default::default(), None)?;
        }
        host.update(&mut a, map, now, &[&b])?;
        peer.update(&mut b, map, now, &[&a])?;
        assert!(peer.summons.created.is_empty());
        let mut out = Vec::new();
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            match msg.opcode {
                CREATE_PASSIVE_OBJECT => {
                    let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                    assert_eq!((p.index, p.parameter, p.data.len()), (30536, 0, 0));
                    assert_eq!(p.motion.position, [x, y, 97]);
                    assert_eq!(
                        (p.motion.life, p.motion.landing, p.motion.gravity),
                        (0, 2, 1000)
                    );
                    assert_eq!(p.motion.rotation, [0, 30, 0]);
                    assert_eq!(host.monsters[0].animation.frame, Some(4));
                    assert!(born.replace(now).is_none());
                    identity = Some(p.identity);
                    let mut bad = p.clone();
                    bad.motion.life = 1500;
                    assert!(!peer.receive_native_throw(11, &bad, map, now)?);
                    assert!(!peer.receive_native_throw(22, &p, map, now)?);
                    assert!(peer.receive_native_throw(11, &p, map, now)?);
                    assert!(!peer.receive_native_throw(11, &p, map, now)?);
                }
                SET_STATE => {
                    let s = SetStatePacket::decode_body(&msg.body)?;
                    if Some([s.network_id, s.object_id]) != identity {
                        continue;
                    }
                    states.push(s.state);
                    let exploding = s.state == 4;
                    assert!(peer.receive_object_at(11, ObjectMessage::State(s), map, Some(now))?);
                    if exploding {
                        assert_eq!(now - born.unwrap(), 1500);
                        for battle in [&host, &peer] {
                            let o = &battle.monsters[0].objects.instances[0];
                            assert_eq!(o.peer_id, identity);
                            assert_eq!(o.getState(), Some(4));
                            assert_eq!(o.attack.as_ref().unwrap().damage, 500.);
                            assert!(o.attack_boxes().contains(&[-92, -15, -15, 184, 30, 30]));
                            assert_eq!(o.attached.len(), 1);
                            assert_eq!(o.attached[0].layer, -1);
                            assert!(o.attached[0].path.ends_with("grenadenonebombeffect.ani"));
                        }
                    }
                }
                SET_PARTICLE => {
                    let p = SetParticlePacket::decode_body(&msg.body)?;
                    assert_eq!(Some(p.identity), identity);
                    assert!(
                        peer.monsters[0]
                            .objects
                            .receive_monster_particle(&p, map, now)?
                    );
                    rebounds += 1;
                }
                DESTROY_OBJECT => {
                    let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                    assert_eq!(Some(id), identity);
                    assert!(removed.replace(now).is_none());
                    assert!(peer.receive_object(11, ObjectMessage::Destroy(id), map)?);
                    assert!(!peer.receive_object(11, ObjectMessage::Destroy(id), map)?);
                }
                _ => {}
            }
        }
        if !states.contains(&4) {
            assert_eq!([a.runtime.hp.value, b.runtime.hp.value], hp);
        }
        if removed.is_some_and(|at| now > at) {
            break;
        }
    }
    assert_eq!(states, [3, 4]);
    assert!(rebounds > 0);
    assert!(a.runtime.hp.value < hp[0] && b.runtime.hp.value < hp[1]);
    let id = identity.context("未发射石像手雷")?;
    assert!(removed.is_some() && !host.has_object(id) && !peer.has_object(id));
    Ok(())
}
