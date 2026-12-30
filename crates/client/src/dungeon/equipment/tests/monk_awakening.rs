//! 神之手使用实际技能环与两席洛兰。公共 NUDP 回环把同一数据报投递两次。
use super::*;
use crate::touch_pad::Support;
use dnf_protocol::peer::{MpPacket, SET_MP, SET_STATE, SetStatePacket, USE_SKILL, UseSkillPacket};

/// 意念驱动后按四次原技能，再由未抓人的虎袭接直拳冲击。只有本人有扣料请求。
#[test]
fn monk_awakening_udp() -> Result<()> {
    let mut a = monk_apparition::assets()?;
    for weapon in [0, 35001, 35300, 35600, 35900, 36200] {
        let [(_source, mut leader), (mut peer, mut recipient)] =
            monk_apparition::pair(&mut a, weapon, &[[8, 1], [61, 1], [87, 1], [90, 1]])?;
        let p = &mut leader.player;
        let mut stock = Item {
            slot: 73,
            id: 3037,
            additional: 10,
            ..Default::default()
        };
        p.skill_environment.inventory.observe(&stock);
        let slots = &mut p.runtime.skill_input.entries;
        slots.fill(None);
        for (i, id) in [13, 90, 8, 61].into_iter().enumerate() {
            slots[dnf_protocol::skill::QUICK_SLOTS[i] as usize] = Some(id);
        }
        let mut touch = Support::default();
        let mut pressed = [false; 4];
        let mut phases = vec![];
        let mut skills = vec![];
        let mut smasher = None;
        let mut cancelled = false;
        for now in (110..=10500).step_by(10) {
            let r = &p.runtime;
            let tap = match (now, r.action.state.native_code()) {
                (120, _) => Some(13),
                (1400, _) => Some(90),
                (_, 50) => {
                    let phase = r.action.first_state_argument.unwrap() as usize;
                    let frame = r.resources.motions.motion_snapshot().unwrap().frame;
                    if phase < 4 && !pressed[phase] && frame >= [10, 3, 2, 4][phase] {
                        pressed[phase] = true;
                        Some(90)
                    } else {
                        None
                    }
                }
                (_, 0) if phases.len() == 5 && smasher.is_none() => {
                    smasher = Some(now);
                    Some(8)
                }
                (_, 25) if smasher == Some(now - 20) => Some(61),
                _ => None,
            };
            let before = p.skill_environment.consumed_mp;
            let expected = if let Some(id) = tap {
                touch.start(p, id);
                p.shortcut_status(id, 0).mp
            } else {
                0
            };
            let mut wire = vec![];
            touch.frame(p, now, &mut wire)?;
            assert_eq!(
                p.skill_environment.consumed_mp - before,
                expected,
                "cost {tap:?} {now}"
            );
            p.objects.publish_creations(0, &mut wire)?;
            peer.others[0]
                .active
                .player
                .update(now, &Default::default(), None)?;
            recipient.player.runtime.resources.now_ms = now;
            if wire.is_empty() {
                continue;
            }
            for msg in priest_common::udp(wire)? {
                let opcode = msg.opcode;
                // 4BEC30 的自动恢复先本地写入，4CBD70 在延迟到期后才发 0D。05 本身不携带 MP。
                let mut received_mp = None;
                match opcode {
                    USE_SKILL => {
                        let use_skill = UseSkillPacket::decode_body(&msg.body)?;
                        assert_eq!(use_skill.remaining_mp, p.usage.mp.value);
                        received_mp = Some(use_skill.remaining_mp);
                        if use_skill.skill == 90 {
                            crate::dungeon::skill_render_test::monk_apparition::consume(
                                p, 90, &mut stock,
                            )?;
                        }
                        skills.push(use_skill.skill);
                    }
                    SET_MP => received_mp = Some(MpPacket::decode_body(&msg.body)?.value),
                    SET_STATE => {
                        let state = SetStatePacket::decode_body(&msg.body)?;
                        if state.state == 50 {
                            phases.push(state.arguments);
                        }
                    }
                    _ => {}
                }
                assert!(
                    peer.receive(9, msg, &mut recipient, &a.pvf)?,
                    "{now} {opcode:x}"
                );
                if let Some(mp) = received_mp {
                    assert_eq!(peer.others[0].active.player.usage.mp.value, mp, "mp {now}");
                }
            }
            let q = &mut peer.others[0].active.player;
            let state = p.runtime.action.state.native_code();
            if matches!(state, 50 | 25 | 29) {
                assert_eq!(p.runtime.action.state, q.runtime.action.state);
                assert_eq!(
                    p.runtime.action.first_state_argument,
                    q.runtime.action.first_state_argument
                );
                if p.usage.mp.synchronization_started_ms == -1 {
                    assert_eq!(p.usage.mp.value, q.usage.mp.value, "mp {state} {now}");
                }
            }
            if state == 50 {
                assert_eq!(
                    p.runtime.resources.motions.attack.damage,
                    q.runtime.resources.motions.attack.damage
                );
            } else if state == 29 {
                for actor in [&*p, &*q] {
                    assert!(actor.runtime.skills.skills[&87].is_in_cool_time(now));
                }
                assert!(q.skill_environment.inventory.take_request().is_none());
                cancelled = true;
                break;
            }
        }
        assert_eq!(skills, [13, 90, 8, 61]);
        assert_eq!(
            phases,
            [vec![0], vec![1, 1], vec![2, 1], vec![3, 1], vec![4, 1]]
        );
        assert!(cancelled && p.skill_environment.inventory.take_request().is_none());
    }
    Ok(())
}
