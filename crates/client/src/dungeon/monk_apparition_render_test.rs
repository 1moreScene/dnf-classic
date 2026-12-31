//! 经技能环和摇杆进入意念驱动、幻影化身、双重幻影和天谴飓风。
use super::monk_driver::advance;
use super::*;
use crate::{
    touch_pad::{Mode, Pad},
    window::TouchPhase::{Cancelled, Ended, Moved, Started},
};
use dnf_game::input::BindingInputContext;

/// 按技能号查实际环与方向，使用另一个触点保持摇杆。
pub(super) fn drag(pad: &mut Pad, id: i32, cancel: bool) {
    let (group, d, slot) = pad
        .rings
        .groups()
        .iter()
        .find_map(|g| {
            g.slots.iter().enumerate().find_map(|(d, s)| {
                s.as_ref()
                    .filter(|s| i32::from(s.id) == id)
                    .map(|s| (g, d, s))
            })
        })
        .unwrap();
    assert_eq!(slot.reason, None, "{id}");
    let [x, y, size] = group.geometry;
    let [dx, dy] = [[0, -1], [1, 0], [0, 1], [-1, 0]][d];
    let at = [x + dx * size / 3, y + dy * size / 3];
    assert!(pad.event(3, Started, Some([x, y])));
    assert!(pad.event(3, Moved, Some(at)));
    assert!(pad.event(3, if cancel { Cancelled } else { Ended }, Some(at)));
}

/// 按实际 SKL 逐项核对技能提交的材料请求，模拟频道扣除成功后的背包刷新。
pub(in crate::dungeon) fn consume(
    p: &mut dnf_game::jobs::player::PlayerCharacter,
    id: i32,
    stock: &mut dnf_protocol::inventory::Item,
) -> Result<()> {
    let skill = &p.runtime.skills.skills[&id];
    let env = &mut p.skill_environment;
    let cost = skill.consume_items(
        skill.level,
        env.skill_maximum_levels[&id],
        Some(&mut env.modifier),
    )?;
    let rows = env.inventory.take_request().expect("应发起一次扣料请求");
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!((row.slot, row.id), (stock.slot, stock.id));
    assert_eq!(cost, [(row.id as i32, row.amount as i32)]);
    stock.additional -= row.amount;
    env.inventory.refresh(false);
    env.inventory.observe(stock);
    Ok(())
}

/// 空武器槽与五件 EQU，交替两种朝向、桌面与手机宽屏；在准备、持续、结束时对照重绘。
#[test]
fn monk_apparition_render() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for package in [
        "equipment-apc",
        "career",
        "character-effects",
        "common-skill",
        "priest_monk",
        "witch",
    ] {
        assets.mount(&format!("{package}-resources.json"))?;
    }
    assets.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    for (number, id) in [35000, 35001, 35300, 35600, 35900, 36200]
        .into_iter()
        .enumerate()
    {
        let phone = number % 2 != 0;
        assets.touch_controls = true;
        let make_canvas = || {
            if phone {
                crate::town::mobile::configure(20, 9);
                Canvas::mobile()
            } else {
                Canvas::desktop()
            }
        };
        let mut retained = make_canvas()?;
        assert_eq!(
            [retained.width, retained.height],
            [if phone { 1067 } else { 854 }, 480]
        );
        let (mut room, original) =
            benchmark_room::setup_monsters(&mut assets, 0, 0, benchmark_room::LORIEN)?;
        let [x, y] = room.world.ground_position([420, 340]);
        room.world.follow_world([x, y]);
        let mut ch = room.view.character.clone();
        ch.job = 4;
        ch.growth = 2;
        ch.level = 60;
        ch.appearance = dnf_protocol::default_appearance(4)?;
        if number == 0 {
            ch.appearance.retain(|item| item.slot != 9);
        } else {
            ch.appearance
                .iter_mut()
                .find(|item| item.slot == 9)
                .unwrap()
                .item = id;
        }
        let kind = assets.equipment()?.0[&id]
            .parameters
            .as_ref()
            .unwrap()
            .sub_type
            .unwrap();
        assert_eq!(kind, (number as i32 - 1).max(0));
        let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, ch.job)?;
        let mut details = benchmark_room::swordman_details(&assets, original.actor_id, 60)?;
        let stats = dnf_game::character::attribute_record::AttributeRecord::for_level(
            &doc,
            60,
            ch.grow_type(),
        )?;
        details.stats = dnf_protocol::player::CharacterStats::new(stats.wire(100))?;
        if number == 0 {
            details.equipment.clear();
        } else {
            details.equipment[0].id = id;
            details.equipment[0].look = id;
        }
        details.skills = vec![[13, 1], [35, 5], [36, 1], [37, 1]];
        let mut active =
            ActiveCharacter::enter(assets.equipment()?, &assets.pvf, &ch, &details, 0)?;
        assert_eq!(active.bonuses.weapon_sub_type(), kind);
        let identity = [0x111, active.actor_id];
        let p = &mut active.player;
        p.place_in_scene(0, 0, [x, y])?;
        p.runtime.network_identity = Some(identity);
        p.runtime.controlling = true;
        p.runtime.physics.locally_controlled = true;
        let facing = if phone {
            MovementDirection::Left
        } else {
            MovementDirection::Right
        };
        p.runtime.resources.facing = facing;
        p.runtime.skill_input.entries.fill(None);
        let mut stock = dnf_protocol::inventory::Item {
            slot: 73,
            id: 3037,
            additional: 10,
            ..Default::default()
        };
        p.skill_environment.inventory.observe(&stock);
        for (idx, id) in [13, 35, 37].into_iter().enumerate() {
            p.runtime.skill_input.entries[dnf_protocol::skill::QUICK_SLOTS[idx] as usize] =
                Some(id);
        }
        p.objects.install_scene(identity, false, [].into());
        room.view = ActorView::prepare(&mut assets, p, ch.clone())?;

        let mut pad = Pad::default();
        let mut keys = BindingInputContext::default();
        pad.prepare(
            &room.scene(&mut assets, &mut font, &active)?,
            Some(Mode::Battle(4)),
            false,
            4,
        );
        advance(&mut pad, &mut keys, &mut active.player, 0)?;
        drag(&mut pad, 13, false);
        for t in (10..=1200).step_by(10) {
            advance(&mut pad, &mut keys, &mut active.player, t)?;
        }
        assert!(!active.player.runtime.resources.motions.isCarryWeapon());
        drag(&mut pad, 35, true);
        advance(&mut pad, &mut keys, &mut active.player, 1210)?;
        assert_eq!(active.player.runtime.action.state, CharacterState::Standing);
        let center = serde_json::from_value(pad.inspect().unwrap()["center"].clone())?;
        assert!(pad.event(2, Started, Some(center)));
        drag(&mut pad, 35, false);
        let mut seen = [false; 3];
        let mut shadow_end = None;
        let mut storm_end = None;
        let mut times: std::collections::BTreeSet<i32> = (1220..=4600).step_by(10).collect();
        while let Some(now) = times.pop_first() {
            if now == 1240 {
                assert!(pad.event(2, Ended, None));
            }
            if now == 2200 {
                consume(&mut active.player, 35, &mut stock)?;
            }
            if now == 2600 {
                drag(&mut pad, 37, false);
            }
            advance(&mut pad, &mut keys, &mut active.player, now)?;
            let shadows = active.player.effects.shadow_boxers.len();
            let p = &mut active.player;
            if shadow_end.is_none()
                && let Some((_, remaining, _)) = p
                    .runtime
                    .common_skills
                    .timed_statuses(now)
                    .find(|s| s.0 == 35)
            {
                let end = now + remaining;
                shadow_end = Some(end);
                times.extend([end - 100, end - 80, end, end + 600]);
            }
            let wind = p
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 24008 && !o.dead);
            if storm_end.is_none()
                && let Some(o) = wind
            {
                let s = &p.runtime.skills.skills[&37];
                let end = o.motion.spawn.at
                    + s.level_data(2, s.level, Some(&mut p.skill_environment.modifier));
                storm_end = Some(end);
                times.extend([end - 100, end + 1]);
            }
            let storm = wind.is_some();
            if shadow_end == Some(now + 80) {
                assert_eq!(shadows, 0);
                assert_eq!(
                    p.objects
                        .effects
                        .iter()
                        .filter(|fx| fx.path.ends_with("shadowboxer/end.ani"))
                        .count(),
                    2
                );
            }
            if shadow_end == Some(now) {
                assert!(!p.runtime.common_skills.active(35));
            }
            if storm_end == Some(now - 1) {
                assert!(!storm);
            }
            seen[0] |= active.player.runtime.action.state == CharacterState::Casting;
            seen[1] |= shadows == 2;
            seen[2] |= storm;
            if now <= 4600 && !matches!(now, 1260 | 1450 | 2220 | 2900 | 3400 | 4000 | 4600) {
                continue;
            }
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            super::monk_driver::overlay(
                phone,
                &room,
                &active,
                &mut pad,
                &mut scene,
                &mut assets,
                &mut font,
            )?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            let mut full = make_canvas()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            assert!(retained.pixels == full.pixels, "{id} at {now}");
            let [sx, sy] = room.world.screen_position(
                active.player.runtime.position(),
                dnf_pvf::town::Layer::Normal,
            );
            let left = (sx - 128).clamp(
                -full.ime_origin_x(),
                full.width as i32 - full.ime_origin_x() - 256,
            );
            crate::dungeon::wide_effects_test::check_region(
                &mut scene,
                &mut assets,
                &mut font,
                &full,
                [left, (sy - 202).clamp(0, 240), 256, 240],
            )?;
            if shadows > 0 {
                let body = scene
                    .find(&format!("actor-shadow-boxer-{}-true-0", ch.slot))
                    .or_else(|_| scene.find(&format!("actor-shadow-boxer-{}-false-0", ch.slot)))?;
                assert!(scene.state(body)?.visible);
            }
        }
        consume(&mut active.player, 37, &mut stock)?;
        assert_eq!(seen, [true; 3], "{id}");
    }
    Ok(())
}
