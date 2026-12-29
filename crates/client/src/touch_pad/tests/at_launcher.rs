//! 97 通过实际轮盘输入，另一个触点持续操作摇杆。反复松开后只检查一次材料和冷却。
use super::*;
use crate::{assets::Assets, town::mobile};
use anyhow::Context;
use dnf_game::jobs::player::PlayerCharacter;

/// 物理像素经 Canvas 反算，覆盖奇数列、HUD 右侧预留、额外手指与系统取消。
#[test]
fn at_launcher_touch_repeat() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.touch_controls = true;
    for (width, height, columns, reserve) in [(2400, 1080, 1067, 0), (2868, 1320, 1043, 38)] {
        assert_eq!(mobile::configure(width, height), columns);
        let mut canvas = Canvas::mobile()?;
        canvas.mask_mobile_edges(true);
        let project = |[x, y]: [i32; 2]| -> Option<[i32; 2]> {
            let px = (f64::from(x + canvas.ime_origin_x()) + 0.5) * f64::from(width)
                / canvas.width as f64;
            let py = (f64::from(y) + 0.5) * f64::from(height) / canvas.height as f64;
            canvas.pointer(px, py, width as usize, height as usize)
        };
        let mut scene = Scene::from_document(
            "at_launcher",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        scene.mobile_wide = true;
        scene.hud_right_reserve = reserve;
        let mut pad = Pad::default();
        pad.prepare(&scene, Some(Mode::Battle(5)), false, 5);
        let layout = Layout::placed(Mode::Battle(5), &pad.geo);
        let (order, geometry) = pad.ring_layout();
        let [x, y, d] = geometry[0];
        assert!(x + d / 2 <= columns - canvas.ime_origin_x() - reserve);
        let start = project([x, y]);
        let select = project([x, y - d / 2]);
        assert_eq!(start, Some([x, y]));
        assert_eq!(project(layout.center), Some(layout.center));
        let mut actor = PlayerCharacter::load_job(&assets.pvf, 5, [500., 300., 0.], 0, 0, 60, 2)?;
        actor.install_skills(&assets.pvf, &[[97, 1]])?;
        actor.runtime.network_identity = Some([0x111, 10000]);
        actor
            .objects
            .install_scene([0x111, 10000], false, [].into());
        actor.runtime.skill_input.entries[0] = Some(97);
        let skill = &actor.runtime.skills.skills[&97];
        let costs = skill.consume_items(skill.level, skill.data.maximum_level, None)?;
        let &[(item, amount)] = costs.as_slice() else {
            anyhow::bail!("技能 97 的材料列已变化");
        };
        actor
            .skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: item.try_into()?,
                additional: amount.try_into()?,
                ..Default::default()
            });
        actor.update(0, &Default::default(), None)?;
        let mut devices = BindingInputContext::default();
        let mut main = None;
        let mut repeated = 0;
        let mut spent = Vec::new();
        let mut full = false;
        let count = actor.runtime.skills.skills[&97].static_data(2, None);
        for t in (10..10000).step_by(10) {
            pad.rings.sync(&mut actor, true, order, geometry);
            let slot = pad.rings.groups()[0].slots[0]
                .as_ref()
                .context("97 missing")?
                .clone();
            if t == 10 {
                assert_eq!((slot.id, slot.reason), (97, None));
            }
            if t == 60 {
                assert!(pad.event(1, Started, project(layout.center)));
                assert!(pad.event(1, Moved, project([layout.center[0] + 30, layout.center[1]])));
            }
            let dt = main.map_or(-1, |v| t - v);
            if t == 10 || (dt > 0 && dt % 60 == 0 && dt / 60 <= count) {
                if t != 10 {
                    assert!(
                        slot.remaining_ms > 0 && slot.reason.is_none(),
                        "97 repeat blocked at {t}: {:?}",
                        slot.reason
                    );
                    repeated += 1;
                }
                assert!(pad.event(2, Started, start));
                assert!(pad.event(2, Moved, select));
            }
            if t == 20 || (dt >= 70 && dt % 60 == 10 && dt / 60 <= count) {
                assert!(pad.event(2, Ended, select));
            }
            if dt == 1500 {
                assert!(pad.event(1, Cancelled, None));
            }
            let mut ev = pad.sample();
            ev.bind(&mut devices, &actor.skill_environment.bindings);
            let held =
                actor
                    .skill_environment
                    .bindings
                    .sample(&mut devices, &mut actor.runtime, true);
            ev.apply_context(&mut actor, devices.primary.window_active);
            actor
                .runtime
                .set_stick(ev.stick.filter(|_| !held.is_empty()));
            actor.update(t, &held, None)?;
            actor.apply_local_notifications()?;
            if let Some(payment) = actor.skill_environment.inventory.take_request() {
                spent.extend(payment.into_iter().map(|m| (m.id as i32, m.amount as i32)));
            }
            for o in &actor.objects.instances {
                if o.received_state == Some(5) && o.attack_enabled {
                    main.get_or_insert(t);
                    full |= o
                        .attached
                        .iter()
                        .any(|a| a.path.ends_with("fullshadow.ani"));
                }
            }
        }
        assert_eq!(spent, costs);
        assert_eq!(repeated, count);
        assert!(full && actor.objects.instances.is_empty());
        let slot = pad.rings.groups()[0].slots[0].as_ref().unwrap();
        assert!(slot.remaining_ms > 0 && slot.reason.is_some());
    }
    Ok(())
}
