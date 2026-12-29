//! 触屏长按、双指移动与系统取消，复用真实战斗采样与状态回调。
use super::*;
use anyhow::Context;
use dnf_game::{character::state::CharacterState, jobs::player::PlayerCharacter};
use dnf_protocol::peer::{CHANGE_SKILL_EFFECT, SkillEffectPacket, SkillTargetPacket};

/// 独立键与技能环均从 Pad 触点起步。第二根手指移动准星，抬起不松开技能。
#[test]
fn mechanic_hold_and_aim() -> Result<()> {
    let a = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (id, wheel, cancel) in [
        (28, false, true),
        (28, true, false),
        (50, false, false),
        (50, true, true),
    ] {
        let mut p = PlayerCharacter::load_job(&a, 2, [400., 300., 0.], 0, 0, 60, 3)?;
        p.runtime.network_identity = Some([0x111, 11]);
        p.objects.install_scene([0x111, 11], false, [].into());
        p.install_skills(&a, &[[27, 5], [id as u8, 1]])?;
        p.runtime.skill_input.entries[0] = Some(id);
        p.update(0, &Default::default(), None)?;
        let l = layout(Mode::Battle(2));
        let mut pad = Pad::default();
        pad.layout(Some(l));
        let mut keys = BindingInputContext::default();
        let mut geometry = [[0; 3]; ring::GROUPS];
        geometry[if wheel { 0 } else { ring::WHEELS }] = [300, 220, 100];
        let mut cursor = None;
        let mut emitted = 0;
        let release = if cancel && id == 28 { 130 } else { 1170 };
        for t in (10..=2400).step_by(10) {
            pad.rings
                .sync(&mut p, false, std::array::from_fn(|n| n as u8), geometry);
            if t == 10 {
                assert!(pad.event(2, Started, Some([300, 220])));
                if wheel {
                    assert!(pad.event(2, Moved, Some([300, 185])));
                }
            }
            if id == 50 && t == 700 {
                assert!(pad.event(1, Started, Some(l.center)));
                assert!(pad.event(1, Moved, Some([l.center[0] + 30, l.center[1]])));
            }
            if id == 50 && t == 990 {
                assert!(pad.event(1, Ended, None));
            }
            if t == release {
                assert!(pad.event(2, if cancel { Cancelled } else { Ended }, Some([300, 185])));
            }
            let mut sample = pad.sample();
            if t == 1050 && id == 50 {
                assert_eq!(sample.shortcuts, 1);
            }
            sample.bind(&mut keys, &p.skill_environment.bindings);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut keys, &mut p.runtime, true);
            p.update(t, &held, None)?;
            if let Some(e) = p.runtime.cursor_effects().next() {
                cursor.get_or_insert(e.position);
            }
            let mut out = Vec::new();
            p.apply_notifications(Some(&mut out))?;
            for packet in out
                .into_iter()
                .filter(|p| p.opcode == CHANGE_SKILL_EFFECT && p.body.get(4) == Some(&(id as u8)))
            {
                emitted += 1;
                assert!(t >= release);
                if id == 28 {
                    let charge = SkillEffectPacket::<2>::decode_body(&packet.body)?;
                    let elapsed = i32::from(u16::from_le_bytes(charge.data));
                    if cancel {
                        assert!(elapsed < 10);
                    } else {
                        assert_eq!(elapsed, p.runtime.skills.skills[&28].static_data(0, None));
                    }
                } else {
                    let (_, point) = SkillTargetPacket::decode_detonation(&packet.body)?;
                    assert!(!point.contains(&65535));
                    assert!(point[0] > cursor.context("未显示准星")?[0]);
                }
            }
        }
        assert_eq!(emitted, 1, "id={id} wheel={wheel}");
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(p.runtime.cursor_effects().next().is_none());
    }
    Ok(())
}

/// 27、29、43、46 用同一组触点检查独立键和技能环。首次触发后连按不会重复扣 MP。
#[test]
fn mechanic_touch_quickslot() -> Result<()> {
    let a = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    // 29、43 在地下城另有 [consume item]。同一按键先走一次缺少材料，再提供背包中的无色小晶块。
    for (id, wheel, stock, accepted) in [
        (27, false, false, true),
        (29, true, false, false),
        (29, true, true, true),
        (43, false, false, false),
        (43, false, true, true),
        (46, true, false, true),
    ] {
        let mut p = PlayerCharacter::load_job(&a, 2, [400., 300., 0.], 0, 0, 60, 3)?;
        let owner = [0x111, 11];
        p.runtime.network_identity = Some(owner);
        p.skill_environment.network_identity = Some(owner);
        p.objects.install_scene(owner, false, [].into());
        p.install_skills(&a, &[[id as u8, 1]])?;
        if stock {
            p.skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 169,
                    id: 3037,
                    additional: 9,
                    ..Default::default()
                });
        }
        p.runtime.skill_input.entries[0] = Some(id);
        p.update(0, &Default::default(), None)?;
        let mut pad = Pad::default();
        pad.layout(Some(layout(Mode::Battle(2))));
        let mut keys = BindingInputContext::default();
        let mut geometry = [[0; 3]; ring::GROUPS];
        geometry[if wheel { 0 } else { ring::WHEELS }] = [300, 220, 100];
        let mut costs = 0;
        let mut cooldown = false;
        let mut signalled = false;
        for t in (10..=2400).step_by(10) {
            pad.rings
                .sync(&mut p, false, std::array::from_fn(|n| n as u8), geometry);
            if t == 10 || t == 140 {
                pad.event(2, Started, Some([300, 220]));
                if wheel {
                    pad.event(2, Moved, Some([300, 185]));
                }
            } else if t == 90 || t == 220 {
                pad.event(2, Ended, Some([300, 185]));
            }
            let mut sample = pad.sample();
            sample.bind(&mut keys, &p.skill_environment.bindings);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut keys, &mut p.runtime, true);
            let before = p.usage.mp.value;
            p.update(t, &held, None)?;
            let mut out = Vec::new();
            p.apply_notifications(Some(&mut out))?;
            signalled |= out
                .iter()
                .any(|packet| packet.opcode == dnf_protocol::peer::SET_STATE);
            costs += usize::from(before > p.usage.mp.value);
            cooldown |= p.runtime.skills.skills[&id].is_in_cool_time(t);
        }
        assert_eq!(
            (costs, cooldown, signalled),
            (usize::from(accepted), accepted, accepted),
            "skill {id} stock {stock}"
        );
        assert_eq!(
            p.runtime.action.state,
            CharacterState::Standing,
            "skill {id}"
        );
    }
    Ok(())
}
