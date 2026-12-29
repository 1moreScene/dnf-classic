//! 实际快捷键与技能环经触点采样驱动男女枪手的重火器，不注入动作请求。
use super::*;
use dnf_game::jobs::player::PlayerCharacter;

/// 手炮装配下的单次射击、连续喷火及蓄力。结束和系统取消均不得保留旧触点。
#[test]
fn at_launcher_roster_mobile() -> Result<()> {
    launcher_mobile(5)
}

/// 男枪使用同一轮盘及独立按钮，保持职业自己的 CHR、MP、粒子和动作层。
#[test]
fn gunner_launcher_roster_mobile() -> Result<()> {
    launcher_mobile(2)
}

/// 对每个职业分别按手炮脚本装配技能和触摸布局。
fn launcher_mobile(job: u8) -> Result<()> {
    let a = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (id, obj, charge) in [
        (62, 0, false),
        (12, 22200, false),
        (13, 22201, true),
        (36, 22204, true),
        (40, 22203, false),
        (73, 22238, true),
    ] {
        for direct in [true, false] {
            let mut p = PlayerCharacter::load_job(&a, job, [300., 300., 0.], 3, 0, 60, 2)?;
            p.runtime.network_identity = Some([0x111, 10000]);
            p.objects.install_scene([0x111, 10000], false, [].into());
            p.install_skills(&a, &[[id as u8, 5], [21, 1], [34, 1], [44, 1], [52, 2]])?;
            p.runtime.skill_input.entries[0] = Some(id);
            p.update(0, &Default::default(), None)?;
            let layout = layout(Mode::Battle(job));
            let mut pad = Pad::default();
            pad.layout(Some(layout));
            let mut geometry = [[0; 3]; ring::GROUPS];
            let group = if direct { ring::WHEELS } else { 0 };
            geometry[group] = [300, 220, 100];
            let mut devices = BindingInputContext::default();
            let mut active = false;
            let mut shot = false;
            let release = if charge {
                if direct { 800 } else { 1500 }
            } else {
                80
            };
            for now in (10..=5600).step_by(10) {
                pad.rings
                    .sync(&mut p, false, std::array::from_fn(|i| i as u8), geometry);
                if now == 10 {
                    let slot = pad.rings.groups()[group].slots[0].as_ref().unwrap();
                    assert_eq!((slot.id, slot.charge, slot.reason), (id, charge, None));
                    assert!(pad.event(2, Started, Some([300, 220])));
                    if !direct {
                        assert!(pad.event(2, Moved, Some([300, 185])));
                    }
                }
                if now == release {
                    if direct && charge {
                        pad.event(2, Cancelled, None);
                    } else {
                        pad.event(2, Ended, Some(if direct { [300, 220] } else { [300, 185] }));
                    }
                }
                let mut input = pad.sample();
                input.bind(&mut devices, &p.skill_environment.bindings);
                let held = p
                    .skill_environment
                    .bindings
                    .sample(&mut devices, &mut p.runtime, true);
                input.apply_context(&mut p, devices.primary.window_active);
                p.update(now, &held, None)?;
                p.apply_local_notifications()?;
                active |= p.skill_hold(id).is_some_and(|h| h.active);
                shot |= if id == 62 {
                    p.runtime
                        .common_skills
                        .timed_statuses(now)
                        .any(|(id, _, _)| id == 62)
                } else {
                    p.objects
                        .instances
                        .iter()
                        .any(|o| o.definition.index == obj)
                };
                if now > release + 50 {
                    assert!(devices.secondary.is_none());
                }
                if now > release + 200
                    && shot
                    && p.objects.instances.is_empty()
                    && p.runtime.action.state
                        == dnf_game::character::state::CharacterState::Standing
                {
                    break;
                }
            }
            assert_eq!(active, charge, "id={id} direct={direct}");
            assert!(shot, "id={id} direct={direct}");
            assert!(!p.skill_hold(id).is_some_and(|h| h.active));
            assert_eq!(
                p.runtime.action.state,
                dnf_game::character::state::CharacterState::Standing,
                "id={id} direct={direct}"
            );
            assert!(p.objects.instances.is_empty());
        }
    }
    Ok(())
}
