//! 使用本地完整 PVF、中文词条、场景与真实玩家环境，无需接触账号。
use super::*;
use crate::{audio::Command, font::Font, scene::Scene};
use dnf_game::character::{
    item_cool_time::StackableCoolTimes, runtime_resources::ActionOutput, skill_use::SkillUseOptions,
};
use dnf_protocol::inventory::Item;
use std::path::Path;

/// 通过共同使用函数请求真实 SKL，不模拟未实现的职业动作或创建攻击对象。
fn attempt(player: &mut PlayerCharacter, index: i32) -> Result<bool> {
    player.usage.try_use_skill(
        index,
        player.runtime.skills.skills.get(&index),
        SkillUseOptions {
            show_alerts: true,
            consume_mp: true,
            consume_items: true,
        },
        &mut player.skill_environment,
    )
}

/// 首堆不足、在途拒绝与成功分别检查词条、音效、通知及冷却提交时刻。
#[test]
#[ignore]
fn use_feedback() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    let mut font = Font::new(assets.font()?)?;
    let catalog = assets.equipment()?;
    let mut ui = GameUi::default();
    let mut player = PlayerCharacter::load_job(&assets.pvf, 0, [0.; 3], 0, 0, 1, 0)?;
    let index = dnf_pvf::appearance::numbered_paths(&assets.pvf.read("skill/swordmanskill.lst")?)?
        .into_iter()
        .find(|(_, p)| p == "swordman/illusionslash.skl")
        .unwrap()
        .0 as u8;
    player.install_skills(&assets.pvf, &[[index, 1]])?;
    let index = i32::from(index);
    player.skill_environment.network_identity = Some([0, 1]);
    player.runtime.network_identity = Some([0, 1]);
    player.usage.mp.value = 2000;
    let stack = |slot, additional| Item {
        id: 3037,
        slot,
        additional,
        ..Default::default()
    };
    let inv = &mut player.skill_environment.inventory;
    inv.observe(&stack(74, 50));
    inv.observe(&stack(73, 1));
    assert!(!attempt(&mut player, index)?);
    assert_eq!(player.usage.mp.value, 2000);
    assert!(player.skill_environment.inventory.take_request().is_none());
    ui.skill_notices(&assets, &player)?;
    ui.chatting.update(&mut font, 0, true, false)?;
    let name = assets.script_text(
        catalog
            .item_info(&assets.pvf, 3037)?
            .field("[name]")
            .unwrap()
            .text
            .as_ref()
            .unwrap(),
    )?;
    assert_eq!(
        ui.chatting.last_line().unwrap(),
        assets.strings.getStr(0x357)?.replace("%s", &name)
    );
    assert!(player.apply_notifications(None)?.is_none());
    assert!(
        matches!(player.runtime.resources.outputs.last(), Some(ActionOutput::GlobalSound(tag)) if tag == "SM_NOMANA")
    );
    for blocked in [true, false] {
        let inv = &mut player.skill_environment.inventory;
        inv.refresh(blocked);
        inv.observe(&stack(73, 2));
        assert_eq!(attempt(&mut player, index)?, !blocked);
        if blocked {
            ui.skill_notices(&assets, &player)?;
            ui.chatting.update(&mut font, 1, true, false)?;
            assert_eq!(ui.chatting.last_line(), Some(assets.strings.getStr(0xe0c)?));
            assert!(player.apply_notifications(None)?.is_none());
            assert_eq!(player.usage.mp.value, 2000);
        }
    }
    assert!(!player.runtime.skills.skills[&index].is_in_cool_time(0));
    let rows = player.skill_environment.inventory.take_request().unwrap();
    assert_eq!(
        rows,
        [dnf_protocol::inventory::Material {
            id: 3037,
            slot: 73,
            amount: 2
        }]
    );
    let body = dnf_protocol::inventory::Material::body(&rows, 123)?;
    assert_eq!(
        dnf_protocol::inventory::Material::parse(&body)?,
        (rows, 123)
    );
    let reports = player
        .skill_environment
        .outputs
        .iter()
        .filter_map(|event| {
            if let PlayerSkillOutput::Channel(report) = event {
                Some(*report)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let [report] = reports.as_slice() else {
        panic!("expected one skill report")
    };
    assert_eq!(i32::from(report.skill), index);
    let mut body = report.body();
    assert_eq!(body.len(), 5);
    body.resize(16, 0);
    assert_eq!(dnf_protocol::skill::UseSkill::parse(&body)?, *report);
    body[4] |= 0x80;
    assert!(dnf_protocol::skill::UseSkill::parse(&body).is_err());
    assert!(player.usage.mp.value < 2000);
    let mut sent = Vec::new();
    assert!(player.apply_notifications(Some(&mut sent))?.is_some());
    assert!(player.runtime.skills.skills[&index].is_in_cool_time(0));
    assert!(!sent.is_empty());

    let rule = catalog.1.stackables[&1004].cool_time;
    assert_eq!((rule.duration_ms, rule.group), (10000, Some(1)));
    let mut scene = Scene::from_document(
        "test",
        dnf_pvf::ui::Document {
            encoding: "UTF-8",
            controls: vec![],
        },
        &mut assets,
    )?;
    let mut notification = dnf_protocol::Frame {
        kind: 0,
        opcode: dnf_protocol::inventory::COOLTIME_ITEM_INFO,
        body: [
            vec![2],
            1004u32.to_le_bytes().to_vec(),
            3u32.to_le_bytes().to_vec(),
        ]
        .concat(),
    };
    assert!(
        ui.restore_item_cool_times(&mut assets, &notification, 7000)
            .is_err()
    );
    assert_eq!(ui.stackable_cool_times.time(1004, rule, 7000), None);
    notification.body[0] = 1;
    ui.restore_item_cool_times(&mut assets, &notification, 7000)?;
    assert_eq!(
        ui.stackable_cool_times.time(1004, rule, 7000),
        Some([10000, 3000])
    );
    ui.data.inventory.spaces.entry(0).or_default().insert(
        3,
        Item {
            slot: 3,
            id: 1004,
            additional: 1,
            ..Default::default()
        },
    );
    // 483D1A：用 HUD 实际登记方法绘制图标装饰。剩 3 秒时仅覆盖 28 × 3 / 10 行。
    GameUi::mount(&mut assets)?;
    let icon = catalog.icon(1004)?;
    let owner = crate::layout::image(
        &mut scene,
        &mut assets,
        "test",
        &icon.path,
        icon.frame,
        [0, 0],
    )?;
    scene.item_slot(owner, [0, 0], 0, 0, 3, ui.data.inventory.item(0, 3));
    scene.item_route(owner, 0, None, &catalog);
    let mut canvas = crate::canvas::Canvas::new(28, 28)?;
    let mut frames = Vec::new();
    for now in [7000, 10450] {
        scene
            .items
            .bind_item_cool_times(None, &ui.stackable_cool_times, now);
        canvas.clear(0xffffff);
        scene.draw_item_decorations(owner.0, &mut assets, &mut canvas)?;
        frames.push(canvas.pixels.clone());
    }
    let covered = 28 * (28 * 3000 / rule.duration_ms) as usize;
    assert_ne!(frames[0][..covered], frames[1][..covered]);
    assert_eq!(frames[0][covered..], frames[1][covered..]);
    for now in [9999, 10000] {
        assert!(
            ui.inventory_events(
                &assets,
                &[],
                &mut scene,
                &mut player,
                &mut None,
                Some(3),
                None,
                now
            )?
            .is_none()
        );
        ui.chatting.update(&mut font, now as u64, false, false)?;
        let sounds = scene.audio.drain();
        if now < 10000 {
            assert_eq!(ui.chatting.last_line(), Some(assets.strings.getStr(0x1a0)?));
            assert!(matches!(&sounds[..], [Command::Play { tag, .. }] if tag == "ALERT_1"));
        } else {
            assert!(sounds.is_empty());
        }
        assert_eq!(ui.data.inventory.item(0, 3).unwrap().additional, 1);
    }
    Ok(())
}

/// 独立编号与同值组号不能串表。跨有符号边界、恢复和维持位都使用记录创建时的数据。
#[test]
fn use_feedback_groups() {
    use dnf_pvf::equipment::StackableCoolTime;
    let mut times = StackableCoolTimes::default();
    let mut rule = StackableCoolTime {
        group: Some(1),
        duration_ms: 10000,
        maintenance: [true, false, true],
        ..Default::default()
    };
    let now = i32::MAX - 500;
    times.start(2, rule, now, false, true);
    assert!(!times.cooling(3, rule, now));
    rule.party = true;
    times.start(2, rule, now, false, false);
    assert!(!times.cooling(3, rule, now));
    times.start(2, rule, now, false, true);
    assert!(times.cooling(3, rule, now.wrapping_add(9999)));
    assert!(!times.cooling(3, rule, now.wrapping_add(10000)));
    assert_eq!(
        times.time(3, rule, now.wrapping_add(10001)),
        Some([10000, -1])
    );
    let single = StackableCoolTime {
        group: None,
        ..rule
    };
    assert_eq!(times.time(1, single, now), None);
    times.restore(1, single, 3, now);
    assert_eq!(times.time(1, single, now), Some([10000, 3000]));
    times.restore(1, single, 20, now);
    times.reset(1);
    assert_eq!(times.time(1, single, now), Some([20000, 20000]));
    times.reset(2);
    assert_eq!(times.time(1, single, now), None);
    assert_eq!(times.time(3, rule, now), None);
}
