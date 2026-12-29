//! 经正式受击通知及按键采样检查受身蹲伏，不借用攻击键或修改技能栏。
use super::*;
use dnf_game::{
    character::{StateRequest, state::CharacterState},
    jobs::player::PlayerCharacter,
};
use dnf_pvf::{Archive, KeyMaterial};

/// 用已变身的真实角色验证落指、同帧抬起、取消、窗口遮挡和两种指令。触控不得伪造摇杆记录。
#[test]
fn battle_mage_teana_touch() -> Result<()> {
    use dnf_game::jobs::mage::MageState;
    let archive = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for (i, state) in [MageState::BellatrixUpper, MageState::BellatrixSwing]
        .into_iter()
        .enumerate()
    {
        let mut p = PlayerCharacter::load_job(&archive, 3, [300., 230., 0.], 0, 0, 60, 3)?;
        p.install_skills(&archive, &[[5, 1], [12, 5], [13, 5], [83, 1], [84, 1]])?;
        p.runtime.network_identity = Some([0x111, 23]);
        let entries = p.runtime.skill_input.entries.clone();
        let mut pad = Pad::default();
        pad.layout(Some(Layout::placed(Mode::Battle(3), &pad.geo)));
        let sync = |pad: &mut Pad, p: &mut PlayerCharacter| {
            let skills = p.context_skills(true);
            pad.context.sync(p, skills, &pad.geo, [310, 260], 0);
        };
        let receive = |p: &mut PlayerCharacter, state, arguments| {
            p.receive_state(&StateRequest {
                state,
                arguments,
                priority: 0,
                sent: true,
            })
        };
        sync(&mut pad, &mut p);
        assert!(pad.context.commands.is_none());
        for stage in 0..=2 {
            receive(
                &mut p,
                CharacterState::for_job(MageState::ChangeBellatrix),
                vec![stage],
            )?;
            sync(&mut pad, &mut p);
            assert_eq!(pad.context.commands.is_some(), stage == 2);
        }
        let [x, y, _] = pad.context.commands.unwrap()[i].1;
        let point = Some([x, y]);
        assert!(pad.event(1, Started, point));
        receive(&mut p, CharacterState::Standing, vec![])?;
        sync(&mut pad, &mut p);
        assert!(pad.sample().command.is_none());
        assert!(pad.event(2, Started, point));
        assert!(pad.event(2, Cancelled, None));
        assert!(pad.sample().command.is_none());
        assert!(pad.event(3, Started, point));
        pad.restrict(false, |at| at == [x, y]);
        assert!(pad.sample().command.is_none());
        assert!(pad.event(4, Started, point));
        assert!(pad.event(4, Ended, point));
        pad.restrict(true, |_| false);
        assert!(pad.sample().command.is_none());
        pad.restrict(false, |_| false);
        sync(&mut pad, &mut p);
        // 第二个动作在普攻中发动，保留真实朝向与键盘、技能栏。
        if i == 1 {
            receive(&mut p, CharacterState::NormalAttack, vec![0])?;
            sync(&mut pad, &mut p);
        }
        let facing = p.runtime.resources.facing;
        let mp = p.usage.mp.value;
        assert!(pad.event(5, Started, point));
        if i == 0 {
            assert!(pad.event(5, Ended, point));
        }
        let mut input = pad.sample();
        assert!(input.command.is_some() && pad.sample().command.is_none());
        let mut devices = BindingInputContext::default();
        input.bind(&mut devices, &p.skill_environment.bindings);
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut devices, &mut p.runtime, true);
        input.apply_context(&mut p, true);
        p.update(16, &keys, None)?;
        assert!(p.runtime.checker.history.is_empty());
        p.apply_local_notifications()?;
        sync(&mut pad, &mut p);
        assert_eq!(p.runtime.action.state.job::<MageState>(), Some(state));
        assert_eq!(p.runtime.resources.facing, facing);
        assert_eq!(p.usage.mp.value, mp);
        let pair = pad.context.commands.unwrap();
        assert_eq!(pair[i].0.remaining_ms, [2000, 7000][i]);
        assert!(pair[1 - i].0.remaining_ms <= 0);
        receive(&mut p, CharacterState::Standing, vec![])?;
        sync(&mut pad, &mut p);
        assert!(pad.event(6, Started, point));
        assert!(pad.sample().command.is_none());
        assert!(pad.context.commands.unwrap()[1 - i].0.enabled);
        for stage in 0..=1 {
            receive(
                &mut p,
                CharacterState::for_job(MageState::ReturnBellatrix),
                vec![stage],
            )?;
            sync(&mut pad, &mut p);
        }
        assert!(pad.context.commands.is_none());
        assert!(!pad.event(7, Started, point));
        assert_eq!(p.runtime.skill_input.entries, entries);
    }
    Ok(())
}

/// 受击浮空不出按钮，倒地后轻点触发，持续按住超过最短时间仍可保持，松手后恢复站立。
#[test]
fn recovery_touch() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for hold in [false, true] {
        let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], 0, 0, 60, 0)?;
        p.runtime.network_identity = Some([0x111, 23]);
        let damage = |phase, z| StateRequest {
            state: CharacterState::Damage,
            arguments: vec![1, phase, 0, 0, z],
            priority: 3,
            sent: true,
        };
        p.receive_state(&damage(2, 0))?;
        assert_eq!(p.context_skills(true).recovery, None);
        p.install_skills(&a, &[[190, 1]])?;
        p.receive_state(&damage(0, 80))?;
        assert_eq!(p.context_skills(true).recovery, None);
        p.receive_state(&damage(2, 0))?;
        let entries = &mut p.runtime.skill_input.entries;
        let slot = entries.iter().position(|e| *e == Some(190)).unwrap();
        entries.swap(slot, 100);
        let before = entries.clone();
        let mut pad = Pad::default();
        pad.layout(Some(layout(Mode::Battle(0))));
        let mut devices = BindingInputContext::default();
        let skills = p.context_skills(true);
        assert_eq!(skills.recovery, Some(190));
        pad.context.sync(&p, skills, &pad.geo, [310, 260], 0);
        let [x, y, d] = pad.context.recovery.as_ref().unwrap().circle;
        assert_eq!(x, 310);
        assert!(y + d / 2 < 260);
        let at = Some([x, y]);
        assert!(pad.event(7, Started, at));
        assert!(pad.event(7, Cancelled, None));
        assert_eq!(pad.sample().context, (None, false));
        assert!(pad.event(7, Started, at));
        pad.context.restrict(false, &|pos| pos == [x, y]);
        assert_eq!(pad.sample().context, (None, false));
        assert!(pad.event(7, Started, at));
        if !hold {
            assert!(pad.event(7, Ended, at));
        }
        for now in (16..=1200).step_by(16) {
            if hold && now == 800 {
                assert!(pad.event(7, Ended, at));
            }
            let mut input = pad.sample();
            input.bind(&mut devices, &p.skill_environment.bindings);
            let keys = p
                .skill_environment
                .bindings
                .sample(&mut devices, &mut p.runtime, true);
            input.apply_context(&mut p, true);
            p.update(now, &keys, None)?;
            p.apply_local_notifications()?;
            let skills = p.context_skills(true);
            pad.context
                .sync(&p, skills, &pad.geo, [310, 260], now as u64);
            if now == 16 || hold && now < 800 {
                assert_eq!(
                    p.runtime.action.state,
                    CharacterState::QuickStanding,
                    "hold={hold} t={now}"
                );
                assert_eq!(skills.recovery, Some(190));
            }
            if now >= 800 || !hold && now >= 784 {
                assert_eq!(p.runtime.action.state, CharacterState::Standing);
                assert!(pad.context.recovery.is_none());
            }
        }
        assert_eq!(p.runtime.skill_input.entries, before);
    }
    Ok(())
}

/// 与每条回放事件后必采样的场景不同，系统可能一次送来移动、取消或抬起。按下沿只交付一次。
#[test]
fn swipe_before_sample() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], 0, 0, 60, 0)?;
    p.install_skills(&a, &[[169, 1]])?;
    let mut pad = Pad::default();
    pad.layout(Some(Layout::placed(Mode::Battle(0), &pad.geo)));
    let skills = p.context_skills(true);
    assert_eq!(skills.back_step, Some(169));
    pad.context.sync(&p, skills, &pad.geo, [310, 260], 0);
    let [x, y, d] = pad.geo.circles[1];
    let down = Some([x, y + d / 2]);
    for phase in [Cancelled, Ended] {
        assert!(pad.event(7, Started, Some([x, y])));
        assert!(pad.event(7, Moved, down));
        assert!(pad.event(7, Moved, down));
        assert!(pad.event(7, phase, down));
        let input = pad.sample();
        assert!(!input.buttons[0]);
        assert_eq!(
            input.context,
            if phase == Cancelled {
                (None, false)
            } else {
                (Some(169), true)
            }
        );
        assert_eq!(pad.sample().context, (None, false));
    }
    Ok(())
}

/// 逐毫秒检查普攻的确认边界。后跳许可改变时，已经捕获的下滑也不能变成普攻。
#[test]
fn attack_choice() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], 0, 0, 60, 0)?;
    p.install_skills(&a, &[[169, 1]])?;
    let mut pad = Pad::default();
    pad.layout(Some(Layout::placed(Mode::Battle(0), &pad.geo)));
    let skills = p.context_skills(true);
    assert_eq!(skills.back_step, Some(169));
    let [x, y, d] = pad.geo.circles[1];
    let at = Some([x, y]);
    let down = Some([x, y + d / 2]);
    pad.context.sync(&p, skills, &pad.geo, [310, 260], 0);
    assert!(pad.event(7, Started, at));
    for now in 0..ring::HOLD_MS {
        pad.context
            .sync(&p, skills, &pad.geo, [310, 260], now as u64);
        let input = pad.sample();
        assert!(!input.buttons[0], "t={now}");
        assert_eq!(input.context, (None, false));
    }
    let now = ring::HOLD_MS as u64;
    pad.context.sync(&p, skills, &pad.geo, [310, 260], now);
    assert!(pad.sample().buttons[0]);
    for phase in [Moved, Ended] {
        assert!(pad.event(7, phase, down));
        let input = pad.sample();
        assert_eq!(input.buttons[0], phase == Moved);
        assert_eq!(input.context, (None, false));
    }

    // 落指后才失去后跳许可，吞掉这次下滑。下一次落指按普通攻击立即交付。
    assert!(pad.event(8, Started, at));
    pad.context
        .sync(&p, Default::default(), &pad.geo, [310, 260], now);
    assert!(pad.event(8, Ended, down));
    let input = pad.sample();
    assert!(!input.buttons[0]);
    assert_eq!(input.context, (None, false));
    assert!(pad.event(9, Started, at));
    assert!(pad.sample().buttons[0]);
    Ok(())
}
