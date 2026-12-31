//! 枪神 64 的触点和快捷栏在相同角色帧上采样，首发扣掉最后五个材料，连按仍应被放行。
use super::*;
use dnf_game::{character::state::CharacterState, jobs::player::PlayerCharacter};
use dnf_protocol::peer::{CHANGE_SKILL_EFFECT, SkillEffectPacket};
use dnf_pvf::Archive;

/// 独立键、技能环、摇杆和普攻走真实触点路径。移动射击同为状态 27，但不可取消觉醒。
#[test]
fn gunner_ranger_awakening_touch() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for direct in [true, false] {
        let mut p = PlayerCharacter::load_job(&a, 2, [300., 230., 0.], 0, 0, 60, 1)?;
        p.runtime.network_identity = Some([0x111, 23]);
        p.install_skills(&a, &[[64, 1], [15, 5]])?;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 5,
                ..Default::default()
            });
        let pos = if direct { 0 } else { 8 };
        let slot = usize::from(dnf_protocol::skill::QUICK_SLOTS[pos]);
        let entries = &mut p.runtime.skill_input.entries;
        let old = entries.iter().position(|v| *v == Some(64)).unwrap();
        entries.swap(slot, old);
        let group = if direct { ring::WHEELS } else { pos / 4 };
        let mut geometry = [[0; 3]; ring::GROUPS];
        geometry[group] = [300, 220, 100];
        let mut pad = Pad::default();
        let layout = layout(Mode::Battle(0));
        pad.layout(Some(layout));
        let mut devices = BindingInputContext::default();
        let mut spent = 0;
        let mut pressed = false;
        let mut moving = false;
        let mut distance = 0;
        let mut rates = [false; 2];
        let mut elapsed = 0;
        for t in (10..=30000).step_by(10) {
            pad.rings
                .sync(&mut p, true, std::array::from_fn(|i| i as u8), geometry);
            let state = p.runtime.action.state.native_code();
            let shooting =
                state == 27 || state == 33 && p.runtime.action.first_state_argument == Some(3);
            if shooting {
                let value = pad.rings.groups()[group].slots[0].as_ref().unwrap();
                assert_eq!(value.reason, None);
                assert_eq!(value.mp, 0);
                assert!(p.shortcut_status(15, 1).reason.is_some());
                if state == 27 && elapsed == 0 {
                    assert!(pad.event(9, Started, Some([55, 318])));
                    moving = true;
                }
                elapsed += 10;
                if elapsed == 160 {
                    assert!(pad.event(9, Ended, Some([55, 318])));
                    moving = false;
                }
            }
            let down = t == 10 || shooting && t % 70 == 0;
            if down && !pressed {
                assert!(pad.event(7, Started, Some([300, 220])));
                if !direct {
                    assert!(pad.event(7, Moved, Some([300, 185])));
                }
                pressed = true;
            } else if !down && pressed {
                assert!(pad.event(7, Ended, Some(if direct { [300, 220] } else { [300, 185] })));
                pressed = false;
            }
            pad.sample()
                .bind(&mut devices, &p.skill_environment.bindings);
            let keys = p
                .skill_environment
                .bindings
                .sample(&mut devices, &mut p.runtime, true);
            p.update(t, &keys, None)?;
            let mut wire = Vec::new();
            p.apply_notifications(Some(&mut wire))?;
            for msg in wire {
                if msg.opcode == CHANGE_SKILL_EFFECT && msg.body.get(4) == Some(&64) {
                    let data = SkillEffectPacket::<4>::decode_body(&msg.body)?;
                    rates[usize::from(state == 33)] |= f32::from_le_bytes(data.data) > 0.;
                }
            }
            if let Some(items) = p.skill_environment.inventory.take_request() {
                for item in items {
                    assert_eq!(item.id, 3037);
                    spent += item.amount;
                }
                p.usage.mp.value = 0;
            }
            if moving {
                distance = distance.max((p.runtime.position()[0] - 300).abs());
            }
            if elapsed > 0 && p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        assert_eq!(spent, 5);
        assert!(distance > 0);
        assert_eq!(rates, [true, true]);
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        // 与 ring::refresh 相同，按显示位置查绑定。扩展槽的技能存储下标 218 不能作为第九个快捷键。
        assert_eq!(p.shortcut_status(64, pos).reason, Some("cooldown"));
    }
    Ok(())
}
