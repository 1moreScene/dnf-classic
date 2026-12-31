/// 第二设备走真实角色按键采样，比较无输入、快捷键、攻击键的首个速度通知及跳跃取消窗口。
#[test]
fn noirpera_mage_pierce_input() -> Result<()> {
    use crate::{
        character::{StateRequest, input::LogicalKey},
        input::BindingInputContext,
        jobs::player::PlayerCharacter,
    };

    let archive = crate::test_archive()?;
    let state = CharacterState::for_job(super::MageState::RandomPierceStrike);
    let stage = |phase| StateRequest { state, arguments: vec![phase], priority: 1, sent: true };
    for mode in 0..3 {
        let mut p = PlayerCharacter::load_job(&archive, 3, [300., 230., 0.], 4, 0, 60, 3)?;
        p.install_skills(&archive, &[[66, 14]])?;
        p.runtime.network_identity = Some([0x111, 7]);
        let slots = &mut p.runtime.skill_input.entries;
        let slot = slots.iter().position(|id| *id == Some(66)).unwrap();
        slots.swap(0, slot);
        let bindings = &p.skill_environment.bindings;
        let shortcut = bindings.shortcuts[0];
        let attack = bindings.keys[&(LogicalKey::Attack as i32)].key;
        let jump = bindings.keys[&(LogicalKey::Jump as i32)].key;
        let mut device = BindingInputContext { secondary: Some(Default::default()), ..Default::default() };
        let mut step = |p: &mut PlayerCharacter, now: i32, pressed: Option<i32>| {
            for key in [shortcut, attack, jump] {
                device.secondary.as_mut().unwrap().set_key(key, pressed == Some(key));
            }
            let held = p.skill_environment.bindings.sample(&mut device, &mut p.runtime, true);
            p.update(now, &held, None)
        };
        p.receive_state(&stage(0))?;
        step(&mut p, 1, Some(jump))?;
        assert!(p.runtime.pending_request().is_none());
        step(&mut p, 2, None)?;
        p.receive_state(&stage(1))?;
        let key = [None, Some(shortcut), Some(attack)][mode];
        step(&mut p, 3, key)?;
        step(&mut p, 4, key)?;
        step(&mut p, 1002, None)?;
        // 原 pierce_loop 快照中每秒零次、一次分别为 100 和 125，按住两帧也只计一次。
        let effects = p.take_mage_effects();
        assert_eq!(effects.len(), 1);
        assert_eq!(u16::from_le_bytes(effects[0].data), if mode == 0 { 100 } else { 125 });
        step(&mut p, 1003, Some(jump))?;
        assert_eq!(p.runtime.pending_request().unwrap().state, CharacterState::Standing);
        p.apply_local_notifications()?;
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        step(&mut p, 1004, None)?;
        p.receive_state(&stage(2))?;
        step(&mut p, 1005, Some(jump))?;
        assert!(p.runtime.pending_request().is_none());
        assert!(p.take_mage_effects().is_empty());
    }
    Ok(())
}
