//! 原控制席离场和 06 交接均保留 15h 的双标识。控制权变化不能重置运动或重复命中。
use super::*;
use crate::action::Identity;
use dnf_protocol::party::Party;
use std::collections::BTreeSet;

struct Flight {
    room: Room,
    group: Party,
    observer: Battle,
    player: PlayerCharacter,
    launch: i32,
    ids: BTreeSet<Identity>,
    messages: Vec<(i32, PeerMessage)>,
}

/// 大将尹埃从原图第 3 行发射第一批四枚火石，观察端逐包使用真实 15h 登记。
fn rocks(local: u16, target: bool) -> Result<Flight> {
    launch(local, target, 4605, 3, 28, 0, 30065)
}

/// 只指定 MOB 的实际攻击槽，物件的来源、运动参数与实例号都由本次动作决定。
fn launch(
    local: u16,
    target: bool,
    index: u16,
    row: u8,
    level: u8,
    slot: usize,
    obj: u16,
) -> Result<Flight> {
    let (pvf, maps) = antberr_archive();
    let (room, mut host, mut group) = placement_with_maps(pvf, maps, index, row, level)?;
    group.members[2] = Some(33);
    let map = &room.collision;
    let mut observer = Battle::load(pvf, maps, &room, false, 0)?;
    let [x, y, _] = host.monsters[0].position();
    let first = super::candidate_test::character(11, 0, [x - 150, y, 0]);
    let second = super::candidate_test::character(
        local,
        if local == 22 { 1 } else { 2 },
        [x - 60, y - 15, 0],
    );
    let mut p = actor(pvf, 11, first.position)?;
    let mut q = actor(pvf, local, second.position)?;
    for (b, player, id) in [(&mut host, &mut p, 11), (&mut observer, &mut q, local)] {
        b.install_control(id, Some(group), 0);
        let m = &mut b.monsters[0];
        assert_eq!(
            m.info.monster_index,
            if obj == 30065 { 50062 } else { 61303 }
        );
        m.right = false;
        m.control.target = Some(second.key);
        m.probe_attack(slot, 0)?;
        player.update(0, &Default::default(), Some(map))?;
        player.runtime.attributes.set_base("[hp max]", 1_000_000)?;
        player
            .runtime
            .attributes
            .set_base("[stuck resistance]", -100000)?;
        player.runtime.assign_hp(1_000_000, true);
        player.runtime.damage.random.borrow_mut().seed = 123;
        player.runtime.hit_enabled = id == local && target;
        player
            .objects
            .install_scene([0x111, id], false, Arc::from([first, second]));
    }
    let mut ids = BTreeSet::new();
    for now in (0..=2500).step_by(10) {
        p.runtime.resources.now_ms = now;
        q.runtime.resources.now_ms = now;
        host.monsters[0].next_attack = i32::MAX;
        host.update(&mut p, map, now, &[&q])?;
        observer.update(&mut q, map, now, &[&p])?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            if msg.opcode == DO_BEHAVIOR && obj == 8001 {
                let v = BehaviorPacket::decode_body(&msg.body)?;
                assert!(observer.receive_monster_behavior_in_room(11, &v, now, &q.objects)?);
            }
            if msg.opcode == CREATE_PASSIVE_OBJECT {
                let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                assert_eq!(
                    (packet.index, packet.identity[0]),
                    (obj, passive_network(0))
                );
                if obj == 30065 {
                    assert!(observer.receive_native_throw(11, &packet, map, now)?);
                } else {
                    assert!(observer.receive_monster_creation(
                        11,
                        packet.owner,
                        packet.identity,
                        &msg,
                        now,
                        &q.objects
                    )?);
                }
                assert!(ids.insert(packet.identity));
            }
        }
        if !ids.is_empty() {
            assert_eq!(ids.len(), if obj == 30065 { 4 } else { 1 });
            return Ok(Flight {
                room,
                group,
                observer,
                player: q,
                launch: now,
                ids,
                messages: Vec::new(),
            });
        }
    }
    anyhow::bail!("未发出 {obj}")
}

impl Flight {
    /// 不再选招，只跟踪这一次齐射的对象身份。重发、冒用、提前清空都应失败。
    fn advance(&mut self, range: std::ops::RangeInclusive<i32>) -> Result<BTreeSet<Identity>> {
        let b = &mut self.observer;
        let local = b.local_actor();
        let mut removed = BTreeSet::new();
        for dt in range.step_by(10) {
            let now = self.launch + dt;
            self.player.runtime.resources.now_ms = now;
            b.monsters[0].next_think = i32::MAX;
            b.monsters[0].next_attack = i32::MAX;
            b.update(&mut self.player, &self.room.collision, now, &[])?;
            let mut out = vec![];
            b.collect_peer([0x111, local], [0; 2], now, &mut out)?;
            for msg in out {
                if matches!(msg.opcode, DO_BEHAVIOR | SET_PARTICLE) {
                    self.messages.push((now, msg));
                    continue;
                }
                if msg.opcode == DESTROY_OBJECT {
                    let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                    assert!(self.ids.contains(&id) && removed.insert(id));
                }
            }
        }
        Ok(removed)
    }
}

/// 06 只更换怪物控制者，已飞出的 15h 仍使用原编号。第三席只接收现控制者的一次 17h。
#[test]
fn monster_object_afterlife_transfer() -> Result<()> {
    let mut next = rocks(22, true)?;
    let mut third = rocks(33, false)?;
    assert_eq!(next.ids, third.ids);
    for f in [&mut next, &mut third] {
        let b = &mut f.observer;
        let owner = b.monsters[0].identity();
        let first = b.monsters[0].objects.instances[0].position();
        assert!(b.receive_master(11, owner, 22));
        assert_eq!(first, b.monsters[0].objects.instances[0].position());
        for &id in &f.ids {
            assert!(!b.receive_object(11, ObjectMessage::Destroy(id), &f.room.collision)?);
        }
    }
    let hp = next.player.runtime.hp.value;
    assert_eq!(next.advance(10..=4000)?, next.ids);
    assert!(next.player.runtime.hp.value < hp);
    assert!(third.advance(10..=4000)?.is_empty());
    for id in third.ids {
        for ok in [true, false] {
            assert_eq!(
                third.observer.receive_object(
                    22,
                    ObjectMessage::Destroy(id),
                    &third.room.collision
                )?,
                ok
            );
        }
    }
    Ok(())
}

/// 远端先到达 PTL 终点，旧席掉线后不再有 17h。保留目标和动画终点，接管时只补发一次注销。
#[test]
fn monster_object_afterlife_disconnect() -> Result<()> {
    let mut f = rocks(22, false)?;
    assert!(f.advance(10..=4000)?.is_empty());
    assert_eq!(f.observer.monsters[0].objects.instances.len(), f.ids.len());
    f.group.members[0] = None;
    f.group.leader = 1;
    assert!(f.observer.retain_control(Some(f.group)));
    assert_eq!(f.observer.monsters[0].master(), None);
    assert_eq!(f.advance(4010..=4100)?, f.ids);
    assert!(f.observer.monsters[0].objects.instances.is_empty());
    Ok(())
}

/// 主体进入等待或倒地后，已经投出的物件仍可命中，且只能由当前控制者或来源退出后的房主回收。
#[test]
fn monster_object_afterlife_creator() -> Result<()> {
    for death in [false, true] {
        let mut f = rocks(22, true)?;
        if death {
            f.observer.monsters[0].confirm_death()?;
        } else {
            f.observer.monsters[0].switch(State::Waiting, f.launch)?;
        }
        let hp = f.player.runtime.hp.value;
        assert!(f.advance(10..=4000)?.is_empty());
        assert!(f.player.runtime.hp.value < hp);
        assert_eq!(f.observer.monsters[0].objects.instances.len(), f.ids.len());
        if death {
            assert!(f.observer.monsters[0].death_ready());
            f.group.members[0] = None;
            f.group.leader = 1;
            assert!(f.observer.retain_control(Some(f.group)));
            assert_eq!(f.advance(4010..=4100)?, f.ids);
        } else {
            for id in f.ids {
                assert!(f.observer.receive_object(
                    11,
                    ObjectMessage::Destroy(id),
                    &f.room.collision
                )?);
            }
        }
    }
    Ok(())
}

/// 30065 落地更换运动的 09h 沿用原编号，由接手的控制者发给观察席。运动块不能重复安装。
#[test]
fn monster_object_afterlife_roll() -> Result<()> {
    let mut next = rocks(22, false)?;
    let mut third = rocks(33, false)?;
    for f in [&mut next, &mut third] {
        let owner = f.observer.monsters[0].identity();
        assert!(f.observer.receive_master(11, owner, 22));
    }
    let mut rolls = BTreeSet::new();
    for t in (10..=4000).step_by(10) {
        next.advance(t..=t)?;
        for (now, msg) in next.messages.drain(..) {
            if msg.opcode != SET_PARTICLE {
                continue;
            }
            let packet = SetParticlePacket::decode_body(&msg.body)?;
            assert!(next.ids.contains(&packet.identity) && rolls.insert(packet.identity));
            assert_eq!(
                third
                    .observer
                    .monster_projectile_sender(11, packet.identity),
                Some(false)
            );
            assert_eq!(
                third
                    .observer
                    .monster_projectile_sender(22, packet.identity),
                Some(true)
            );
            let world = &mut third.observer.monsters[0].objects;
            let mut bad = packet.clone();
            bad.motion.as_mut().unwrap().0[..8].fill(0);
            assert!(!world.receive_monster_particle(&bad, &third.room.collision, now)?);
            assert!(world.receive_monster_particle(&packet, &third.room.collision, now)?);
            assert!(!world.receive_monster_particle(&packet, &third.room.collision, now)?);
        }
        third.advance(t..=t)?;
    }
    assert!(!rolls.is_empty());
    Ok(())
}

/// 8001 直接由投掷车发出。换主后自身 Z 条件触发行为 0，在 17h 之前用原双标识交付 33h。
#[test]
fn monster_object_afterlife_brick() -> Result<()> {
    let mut next = launch(22, false, 11107, 0, 60, 1, 8001)?;
    let mut third = launch(33, false, 11107, 0, 60, 1, 8001)?;
    let id = *next.ids.first().unwrap();
    for f in [&mut next, &mut third] {
        let owner = f.observer.monsters[0].identity();
        assert!(f.observer.receive_master(11, owner, 22));
    }
    let mut behaviors = 0;
    for t in (10..=4000).step_by(10) {
        let removed = next.advance(t..=t)?;
        for (now, msg) in next.messages.drain(..) {
            if msg.opcode != DO_BEHAVIOR {
                continue;
            }
            let p = BehaviorPacket::decode_body(&msg.body)?;
            if p.source != id {
                continue;
            }
            assert_eq!(p.targets, [id]);
            assert!(!third.observer.receive_monster_behavior(11, &p, now)?);
            assert!(third.observer.receive_monster_behavior(22, &p, now)?);
            behaviors += 1;
        }
        if removed.contains(&id) {
            assert_eq!(behaviors, 1);
            assert!(third.observer.receive_object(
                22,
                ObjectMessage::Destroy(id),
                &third.room.collision
            )?);
            return Ok(());
        }
        third.advance(t..=t)?;
    }
    anyhow::bail!("未收到 8001 注销")
}
