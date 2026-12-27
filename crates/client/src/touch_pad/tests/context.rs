//! 经正式受击通知及按键采样检查受身蹲伏，不借用攻击键或修改技能栏。
use super::*;
use dnf_game::{
    character::{StateRequest, state::CharacterState},
    jobs::player::PlayerCharacter,
};
use dnf_pvf::{Archive, KeyMaterial};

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
