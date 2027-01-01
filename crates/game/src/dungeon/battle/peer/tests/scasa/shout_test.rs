//! 斯卡萨的吼叫使用实际 ANI 判交，只有碰到目标才会执行第五号触发器。
use super::*;
use crate::character::active_status::ActiveStatus;
use dnf_protocol::peer::{HIT, HitPacket, SET_STATE, SetStatePacket};

/// 原 80_hp.ai 在 11 处于冷却时选 5。两秒内分开核对没有判交、STUCK 和正常判交。
#[test]
fn scasa_shout_branch() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for (enabled, guard, dodge, next) in [
        (false, false, false, 8),
        (true, true, false, 8),
        (true, false, true, 20),
        (true, false, false, 20),
    ] {
        let contact = enabled && !guard;
        let (room, mut b, _) = placement_with_maps(pvf, maps, 9310, 0, 60)?;
        b.install_control(11, None, 0);
        let m = &mut b.monsters[0];
        m.hp = m.max_hp() / 2;
        let mut p = defender(pvf, &room, 11, [470, 285, 0], dodge)?;
        if guard {
            crate::global::attack::SetCustomDamageType(
                &mut p.runtime.resources.motions,
                Some(2),
                0,
            )?;
        }
        let before = p.runtime.hp.value;
        let mut sequence = Vec::new();
        let mut start = None;
        let mut hits = 0;
        let mut stunned = false;
        for now in (0..=15000).step_by(20) {
            p.runtime.resources.now_ms = now;
            p.runtime.hit_enabled = enabled && b.monsters[0].state == State::Attack(6);
            b.update(&mut p, &room.collision, now, &[])?;
            if guard {
                assert_eq!(p.runtime.hit_damage_type(), 2);
            }
            let m = &b.monsters[0];
            if let State::Attack(i) = m.state {
                let slot = m.data.skills[i].index;
                if sequence.last() != Some(&slot) {
                    sequence.push(slot);
                }
                if slot == 6 {
                    start.get_or_insert(now);
                    hits += m.act_movement.as_ref().unwrap().successes.len();
                    stunned |= p.runtime.resources.statuses.has(ActiveStatus::Stun);
                }
                if matches!(slot, 8 | 20) {
                    assert_eq!(now - start.unwrap(), 2000);
                    break;
                }
            }
        }
        assert_eq!(sequence, [11, 5, 6, next], "判交 {contact}，STUCK {dodge}");
        assert_eq!(p.runtime.hp.value < before, contact && !dodge);
        assert_eq!(stunned, contact && !dodge);
        // 第零帧有攻击框，第一帧无框。停在同一帧时不会连续触发。
        assert_eq!(hits, if contact { 5 } else { 0 });
    }
    Ok(())
}

/// 怪物控制者在攻击框外，只有队友受击。13h 只回放攻击侧回调，05h 由怪物控制者发出。
#[test]
fn scasa_shout_remote_target() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for (dodge, delay, packet_first) in [
        (false, 0, false),
        (true, 0, false),
        (false, 240, false),
        (false, 0, true),
    ] {
        let (room, mut host, party) = placement_with_maps(pvf, maps, 9310, 0, 60)?;
        let mut peer = Battle::load(pvf, maps, &room, false, 0)?;
        for (b, seat) in [(&mut host, 11), (&mut peer, 22)] {
            b.install_control(seat, Some(party), 0);
            b.monsters[0].set_master(Some(11), 0);
        }
        let mut owner = defender(pvf, &room, 11, [705, 285, 0], false)?;
        let mut target = defender(pvf, &room, 22, [470, 285, 0], dodge)?;
        let mut replica = defender(pvf, &room, 22, [470, 285, 0], dodge)?;
        replica.runtime.controlling = false;
        let before = target.runtime.hp.value;
        host.monsters[0].switch(State::Attack(5), 0)?;
        let mut sequence = vec![];
        let mut contacts = vec![];
        let mut pending = std::collections::VecDeque::new();
        for now in (0..=5000).step_by(20) {
            owner.runtime.resources.now_ms = now;
            target.runtime.resources.now_ms = now;
            host.update(&mut owner, &room.collision, now, &[&replica])?;
            // 同时覆盖本帧已执行战斗更新和已采样时钟、还未更新怪物两种收包顺序。
            if !packet_first {
                peer.update(&mut target, &room.collision, now, &[&owner])?;
            }
            let mut out = vec![];
            host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            for msg in transfer(0, out)? {
                if msg.opcode == SET_STATE {
                    let state = SetStatePacket::decode_body(&msg.body)?;
                    if state.state == 8 {
                        sequence.push(state.arguments[0]);
                    }
                    assert!(peer.receive_object_at(
                        11,
                        ObjectMessage::State(state),
                        &room.collision,
                        Some(now)
                    )?);
                }
            }
            if matches!(sequence.last(), Some(8 | 20)) {
                break;
            }
            if packet_first {
                peer.update(&mut target, &room.collision, now, &[&owner])?;
            }
            let mut out = vec![];
            peer.collect_peer([0x111, 22], [0; 2], now, &mut out)?;
            for msg in transfer(1, out)? {
                if msg.opcode != HIT {
                    continue;
                }
                pending.push_back((now + delay, HitPacket::decode_body(&msg.body)?));
            }
            // 第 0 帧开始后 240 毫秒已是无框的第 1 帧，第五次回报则晚于换招。
            while let Some((_, p)) = pending.pop_front_if(|(time, _)| *time <= now) {
                assert_eq!(p.attacker, host.monsters[0].identity());
                assert_eq!(p.target, [0x111, 22]);
                assert_eq!(p.stuck, dodge);
                let mut invalid = p.clone();
                invalid.contact_x_bits = 900f32.to_bits();
                for (sender, hit, expected) in [
                    (11, &p, false),
                    (22, &invalid, false),
                    (22, &p, true),
                    (22, &p, false),
                ] {
                    assert_eq!(
                        host.receive_native_contact(
                            sender,
                            hit,
                            &mut replica,
                            &room.collision,
                            now
                        )?,
                        Some(expected),
                        "{now} {hit:?}"
                    );
                }
                contacts.push(p);
            }
        }
        assert_eq!(
            contacts.len() + pending.len(),
            5,
            "收到的攻击槽为 {sequence:?}"
        );
        assert_eq!(pending.len(), usize::from(delay > 0));
        for (time, p) in pending {
            assert_ne!(
                host.receive_native_contact(22, &p, &mut replica, &room.collision, time)?,
                Some(true)
            );
        }
        assert_eq!(sequence, [5, 6, 20]);
        assert_eq!(target.runtime.hp.value < before, !dodge);
        assert_eq!(
            (owner.runtime.hp.value, replica.runtime.hp.value),
            (before, before)
        );
        assert_ne!(
            host.receive_native_contact(22, &contacts[0], &mut replica, &room.collision, 5000)?,
            Some(true)
        );
    }
    Ok(())
}
