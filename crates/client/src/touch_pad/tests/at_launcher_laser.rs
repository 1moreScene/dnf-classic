//! 女枪激光炮和 X-1 共用触点所有权、键组与状态时钟。测试不向角色注入技能或动作请求。
use super::*;
use dnf_game::jobs::player::PlayerCharacter;

/// 独立键、技能环和摇杆指令均从 Pad::event 开始，保留本次技能发动键直至松开或系统取消。
#[test]
fn at_launcher_laser_and_extruder_mobile_hold() -> Result<()> {
    let a = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (id, ring, command, full) in [
        (39, false, false, false),
        (39, true, false, true),
        (39, false, true, true),
        (71, true, false, false),
        (71, false, false, true),
        (71, false, true, true),
    ] {
        let mut p = PlayerCharacter::load_job(&a, 5, [300., 300., 0.], 0, 0, 60, 2)?;
        p.runtime.network_identity = Some([0x111, 10000]);
        p.objects.install_scene([0x111, 10000], false, [].into());
        let mut skills = vec![[id as u8, 1], [93, 1]];
        if id == 39 {
            skills.push([41, 1]);
        }
        p.install_skills(&a, &skills)?;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 10,
                ..Default::default()
            });
        p.runtime.skill_input.entries[0] = Some(id);
        p.update(0, &Default::default(), None)?;
        let layout = layout(Mode::Battle(5));
        let mut pad = Pad::default();
        pad.layout(Some(layout));
        let mut devices = BindingInputContext::default();
        let mut geometry = [[0; 3]; ring::GROUPS];
        let group = if ring { 0 } else { ring::WHEELS };
        geometry[group] = [300, 220, 100];
        let mut fired = None;
        let mut release = None;
        let mut active = false;
        let mut peak = 0_f32;
        let mut key = false;
        let mut pause = None;
        for now in (10..=4400).step_by(10) {
            pad.rings
                .sync(&mut p, false, std::array::from_fn(|i| i as u8), geometry);
            if now == 10 {
                let slot = pad.rings.groups()[group].slots[0].as_ref().unwrap();
                assert_eq!((slot.id, slot.charge, slot.reason), (id, true, None));
            }
            if command && id == 71 && now == 10 {
                assert!(pad.event(1, Started, Some(layout.center)));
                assert!(pad.event(1, Moved, Some([layout.center[0] - 30, layout.center[1]])));
            }
            if command && matches!(now, 30 | 50) {
                assert!(pad.event(1, Started, Some(layout.center)));
                assert!(pad.event(1, Moved, Some([layout.center[0] + 30, layout.center[1]])));
            }
            if command && (id == 71 && now == 20 || matches!(now, 40 | 60)) {
                assert!(pad.event(1, Ended, None));
            }
            if now == 70 {
                if command {
                    assert!(pad.event(2, Started, Some(layout.buttons[2])));
                } else {
                    assert!(pad.event(2, Started, Some([300, 220])));
                    if ring {
                        assert!(pad.event(2, Moved, Some([300, 185])));
                    }
                }
                key = true;
            }
            if key
                && let Some(t) = release
                && now >= t
            {
                let point = if command {
                    layout.buttons[2]
                } else {
                    [300, 185]
                };
                assert!(pad.event(
                    2,
                    if full { Ended } else { Cancelled },
                    full.then_some(point)
                ));
                key = false;
            }
            let mut event = pad.sample();
            event.bind(&mut devices, &p.skill_environment.bindings);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut devices, &mut p.runtime, true);
            event.apply_context(&mut p, devices.primary.window_active);
            p.runtime
                .set_stick(event.stick.filter(|_| !held.is_empty()));
            p.update(now, &held, None)?;
            p.apply_local_notifications()?;
            let hold = p.skill_hold(id).unwrap();
            if hold.active {
                active = true;
                peak = peak.max(hold.progress);
                if pause.is_none() && hold.progress > 0.1 {
                    p.runtime.pause_for_hit(100)?;
                    pause = Some((now, hold.progress));
                }
                if let Some((start, value)) = pause
                    && now == start + 100
                {
                    assert_eq!(hold.progress, value);
                }
                if hold.progress >= if full { 1. } else { 0.32 } {
                    release.get_or_insert(now + 70);
                }
            }
            if p.objects.instances.iter().any(|o| {
                o.definition.index == 22017
                    || o.definition.index == 22237 && o.received_state == Some(3)
            }) {
                fired.get_or_insert(now);
            }
            if fired.is_some() && !key {
                break;
            }
        }
        assert!(
            active && pause.is_some() && release.is_some(),
            "id={id} ring={ring} command={command} peak={peak}"
        );
        assert_eq!(peak == 1., full);
        assert_eq!(release, fired, "id={id} ring={ring} command={command}");
    }
    Ok(())
}
