//! 用本地 PVF 和实际窗口控件核对每条任务。由 tools/quest_audit.py 生成角色条件并独立比较结果。
use super::*;
use crate::game_ui::WindowKind;
use anyhow::ensure;
use dnf_pvf::quest::{Episode, QuestDefinition};
use serde_json::{Value, json};

/// 每屏使用独立控件表，避免上一条任务的按钮掩盖缺失。
fn screen(a: &mut Assets) -> Result<Scene> {
    Scene::from_document(
        "town",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        a,
    )
}

/// 只给已经建出的按钮派发点击。
fn click(scene: &Scene, name: &str) -> Result<UiEvent> {
    let control = scene.find(name)?;
    ensure!(scene.state(control)?.visible, "hidden {name}");
    Ok(UiEvent {
        control,
        name: name.into(),
        kind: EventKind::Clicked,
        window_generation: None,
    })
}

/// 从列表进入详情，逐段推进 107，核对选择奖励与确认命令。
pub(super) fn dialog(
    ui: &mut GameUi,
    a: &mut Assets,
    font: &mut Font,
    q: &Quest,
    finish: bool,
) -> Result<usize> {
    let id = q.id;
    let owner = if finish { q.complete } else { q.npc };
    ui.quest.owner = Some(owner);
    ui.quest.list_start = ui
        .quest_rows(owner)
        .iter()
        .position(|r| r.id == id)
        .context("NPC 列表")?;
    let mut list = screen(a)?;
    ui.draw_quests(&mut list, a, font)?;
    ui.quest_events(&[click(&list, &format!("quest:row:{id}"))?], a, 0)?;
    // 首次转职先走原右键跳过路径，再审计同一任务的 107 号对白。
    if ui.previewing_class() {
        let mut preview = screen(a)?;
        let handle = ui.manager.find(WindowKind::Popup(107)).context("转职委托")?;
        ui.build_dialog_window(&mut preview, a, font, ui.manager.window(handle)?)?;
        preview.right_mouse(true);
        preview.right_mouse(false);
        ui.events(&preview.drain_events(), &preview, a)?;
        ensure!(!ui.previewing_class(), "转职视频未跳过");
    }
    let mut detail = screen(a)?;
    ui.draw_quests(&mut detail, a, font)?;
    let action = if finish { "finish" } else { "accept" };
    click(&detail, &format!("quest:{action}"))?;
    let mut lines = 0;
    loop {
        let state = ui.quest.dialog.context("对白状态")?;
        ensure!(state.id == id && state.finish == finish, "错误对白阶段");
        let mut s = screen(a)?;
        // 换人后有两个 107，按实际叠放顺序先建听者，再建说话者。
        for window in ui
            .manager
            .visible()
            .filter(|w| w.kind == WindowKind::Popup(107))
        {
            ui.build_dialog_window(&mut s, a, font, window)?;
        }
        s.find("npc-dialog:body")?;
        ui.update_dialog(&mut s, font)?;
        if state.reward {
            ensure!(lines > 0, "空对白");
            let last = q.definition.choices.len().saturating_sub(1);
            if finish {
                for n in 0..q.definition.choices.len() {
                    let event = click(&s, &format!("npc-dialog:choice:pick:{n}"))?;
                    ui.quest_dialog_events(&[event])?;
                    ensure!(
                        ui.quest.dialog.unwrap().choice == Some(n as u16),
                        "选项 {n}"
                    );
                }
            }
            let (_, mut req) =
                ui.quest_dialog_events(&[click(&s, &format!("npc-dialog:{action}"))?])?;
            if ui.quest.repeat.is_some() {
                let mut repeat = screen(a)?;
                ui.draw_repeat(&mut repeat, a, font)?;
                req = ui.repeat_events(&[click(&repeat, "quest-repeat:ok")?])?;
            }
            ensure!(
                match req {
                    Some(Request::Finish(k, n, 1)) => finish && k == id && usize::from(n) == last,
                    Some(Request::Accept(k)) => !finish && k == id,
                    _ => false,
                },
                "错误命令 {req:?}"
            );
            ui.quest_result(req.unwrap(), true);
            return Ok(lines);
        }
        ensure!(
            !ui.npc_dialog.as_ref().unwrap().message.trim().is_empty(),
            "空白行"
        );
        lines += 1;
        ensure!(
            lines
                <= a.script_text(if finish { &q.solve } else { &q.depend })?
                    .lines()
                    .count()
                    * 2
                    + 1,
            "对白未推进"
        );
        let before = ui.dialog_queue.len();
        ui.key("Enter")?;
        if ui.quest.dialog.is_some_and(|d| !d.reward) && ui.dialog_queue.len() == before {
            ui.key("Enter")?;
        }
    }
}

/// 进行中和完成时都检查右栏、追踪窗口与对应的发光帧。
fn progress_windows(
    ui: &mut GameUi,
    a: &mut Assets,
    font: &mut Font,
    q: &Quest,
    ready: bool,
) -> Result<()> {
    ui.sync_navigation_windows()?;
    let mut progress = screen(a)?;
    ui.draw_quests(&mut progress, a, font)?;
    progress.find(&format!("game-window:active:row:{}", q.id))?;
    let guide = ui.manager.find(WindowKind::Popup(0));
    ensure!(
        guide.is_some() == (q.definition.searching_information != Some(false)),
        "追踪开关"
    );
    if let Some(guide) = guide {
        let mut s = screen(a)?;
        ui.draw_navigation_window(&mut s, a, font, ui.manager.window(guide)?)?;
        let row = format!("game-window:guide:row:{}", q.id);
        s.find(&row)?;
        ensure!(
            s.find(&format!("{row}:light")).is_ok() == ready,
            "追踪完成帧"
        );
    }
    Ok(())
}

/// 进度与材料由测试准备，实际接取和交付命令分别走客户端的按钮处理。
fn windows(
    ui: &mut GameUi,
    a: &mut Assets,
    font: &mut Font,
    q: &Quest,
    row: &mut Value,
    cases: &Value,
) -> Result<()> {
    if q.definition.grade == Some(Grade::Epic) {
        let kind = WindowKind::Resident(16);
        ui.open_navigation("myinfo:quests", a, ui.data.current.as_ref().unwrap().job)?;
        let pos = ui
            .handbook_rows()
            .iter()
            .position(|v| v.id == q.id)
            .context("手册缺主线")?;
        let event = UiEvent {
            control: crate::scene::ControlId(0),
            name: "game-window:quests:scroll".into(),
            kind: EventKind::ValueChanged(pos.try_into()?),
            window_generation: None,
        };
        ui.navigation_window_event(kind, &event, a, 0)?;
        let mut book = screen(a)?;
        ui.draw_navigation_window(
            &mut book,
            a,
            font,
            ui.manager
                .window(ui.manager.find(kind).context("手册 16")?)?,
        )?;
        book.find(&format!("game-window:quests:row:{}", q.id))?;
        ensure!(ui.manual_can_accept(q.id), "手册不可接");
        ui.close_navigation_window(kind)?;
    }
    ensure!(!a.script_text(&q.condition)?.trim().is_empty(), "空条件");
    row["preview"] = json!(ui.quest_rewards(q)?);
    row["offer"] = json!(dialog(ui, a, font, q, false).context("委托")?);
    ensure!(ui.quest.active.contains_key(&q.id), "接受后缺进度");
    ui.load_quest_faces(a)?;
    ui.track_quest(a, q.id, true)?;
    ui.show_active_quests(a)?;
    progress_windows(ui, a, font, q, false)?;
    if let Objective::Seeking(items) = &q.objective {
        for (i, &(id, additional)) in items.iter().enumerate() {
            let equipment = a.equipped_catalog()?.0.contains_key(&id);
            let additional = if equipment { 0 } else { additional };
            let slot = if matches!(id, 0 | 2) {
                id as u16
            } else {
                i as u16 + 3
            };
            ui.data.inventory.spaces.entry(0).or_default().insert(
                slot,
                dnf_protocol::inventory::Item {
                    slot,
                    id,
                    additional,
                    ..Default::default()
                },
            );
            if equipment {
                ensure!(ui.quest_held(id) == 1, "零品质装备计数");
            }
        }
    }
    ui.quest.active.insert(q.id, 0);
    progress_windows(ui, a, font, q, true)?;
    ensure!(ui.manual_can_finish(q), "未满足交付条件");
    row["solve"] = json!(dialog(ui, a, font, q, true).context("交付")?);
    // 将频道每个奖励分支的实际命令 36 回包交给协议解析器，避免用预览替代结果。
    use dnf_protocol::quest::Reply;
    let mut results = 0;
    for case in cases.as_array().context("缺少频道结果")? {
        if case["collision"] == true {
            continue;
        }
        let body: Vec<u8> = serde_json::from_value(case["response"].clone())?;
        let reply = Reply::finish_response(q.id, &body)?;
        let popup = matches!(
            q.definition.reward_type,
            RewardType::Item | RewardType::HellChallenge
        );
        ensure!(matches!(reply, Reply::Reward(_)) == popup, "错误奖励类型");
        let Reply::Reward(reward) = reply else {
            continue;
        };
        ensure!(
            case["exp"] == reward.experience
                || (q.definition.reward_type == RewardType::HellChallenge
                    && reward.experience == 0),
            "显示经验"
        );
        ui.open_quest_reward(q.id, reward)?;
        let mut s = screen(a)?;
        let w = ui
            .manager
            .window(ui.manager.find(WindowKind::Popup(55)).context("奖励 55")?)?;
        ui.draw_quest_reward(&mut s, a, font, w)?;
        click(&s, "quest-result:accept")?;
        ui.close_quest_reward()?;
        row["result"] = json!(55);
        results += 1;
    }
    row["popups"] = json!(results);
    Ok(())
}

/// 逐条导出客观结果，个别任务出错时仍继续读取其余登记。
#[test]
#[ignore = "由 tools/quest_audit.py 提供全量角色用例"]
fn quest_catalog_audit() -> Result<()> {
    let root =
        std::path::PathBuf::from(std::env::var_os("DNF_QUEST_AUDIT").context("缺少输出路径")?);
    let mut a =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    a.load_chinese_numbered_strings()?;
    GameUi::mount(&mut a)?;
    let equipment = Arc::new(
        a.equipment()?
            .0
            .iter()
            .map(|(&id, e)| (id, e.avatar.is_some()))
            .collect::<BTreeMap<_, _>>(),
    );
    let mut font = Font::new(a.font()?)?;
    let table = Arc::new(Quest::catalog(&a.pvf)?);
    let episodes = Arc::new(Episode::load(&a.pvf)?);
    let mapping = dnf_pvf::quest::completion_mapping(&a.pvf)?;
    let cases: Value = serde_json::from_slice(&std::fs::read(root.join("cases.json"))?)?;
    let server: Value = serde_json::from_slice(&std::fs::read(root.join("server.json"))?)?;
    let mut names = BTreeMap::new();
    let mut output = BTreeMap::new();
    for (id, d) in QuestDefinition::catalog(&a.pvf)? {
        let mut row = json!({"name":d.name.as_ref().and_then(|t|a.script_text(t).ok()),"mapped":mapping.contains_key(&id),
            "pre":d.prerequisites,"collision":d.collision,"levels":d.levels,"reward":d.reward_data,"choices":d.choices,
            "supply":d.acceptance,"npc":d.npc,"complete":d.complete,"data":d.data,"mail":d.mail_enclose,
            "alt":d.collision_reward.as_ref().map(|r|(&r.quests,r.any,&r.items))});
        if let Some(q) = table.get(&id) {
            let case = &cases[id.to_string()];
            let [job, growth, pvp_grade] =
                serde_json::from_value::<[u8; 3]>(case["actor"].clone())?;
            let mut ui = GameUi::default();
            ui.data.inventory.equipment_types = Some(equipment.clone());
            ui.quest.table = table.clone();
            ui.quest.episodes = episodes.clone();
            ui.completed_quests = serde_json::from_value(case["done"].clone())?;
            ui.quest.creature = d.creature_kind.zip(d.creature_level.map(|v| v as u8));
            ui.quest.pvp_grade = pvp_grade;
            ui.data.current = Some(dnf_protocol::player::CurrentCharacterInfo {
                actor_id: 1,
                job,
                growth,
                level: q.levels[0],
                expert_job: 0,
                expert_experience: 0,
            });
            let mut levels = Vec::new();
            let mut visible = Vec::new();
            let mut all = Vec::new();
            for level in 1..=60 {
                ui.data.current.as_mut().unwrap().level = level;
                if ui.quest_eligible(q) {
                    levels.push(level);
                }
                ui.options.current.game.set_show_all_quests(false);
                if ui.quest_rows(q.npc).iter().any(|v| v.id == id) {
                    visible.push(level);
                }
                ui.options.current.game.set_show_all_quests(true);
                if ui.quest_rows(q.npc).iter().any(|v| v.id == id) {
                    all.push(level);
                }
            }
            ui.options.current.game.set_show_all_quests(true);
            ui.data.current.as_mut().unwrap().level = q.levels[0];
            let mut profiles = Vec::new();
            for j in 0..6 {
                for g in [0, 1, 2, 3, 4, 17, 18, 19, 20] {
                    let actor = QuestCharacter {
                        level: q.levels[0],
                        job: j,
                        growth: g,
                        pvp_grade,
                        creature: ui.quest.creature,
                        ..Default::default()
                    };
                    if q.available(actor, &ui.completed_quests, |_| false) {
                        profiles.push([j, g]);
                    }
                }
            }
            row["profiles"] = json!(profiles);
            row["eligible"] = json!(levels);
            row["visible"] = json!(visible);
            row["all"] = json!(all);
            row["icons_missing"] = json!(
                q.items(&ui.completed_quests)
                    .iter()
                    .chain(&d.choices)
                    .filter_map(|v| a.missing_item_icons.contains(&v[0]).then_some(v[0]))
                    .collect::<Vec<_>>()
            );
            row["npc_name"] = json!(ui.dialog_name(
                &a,
                dnf_pvf::town::tutorial::DialogSpeaker::Npc(q.npc.try_into()?)
            )?);
            row["complete_name"] = json!(ui.dialog_name(
                &a,
                dnf_pvf::town::tutorial::DialogSpeaker::Npc(q.complete.try_into()?)
            )?);
            row["condition"] = json!(a.script_text(&q.condition)?);
            let catalog = a.equipped_catalog()?;
            // 邮件可保留未登记的附件原值，单独报缺，继续回放该任务的普通奖励。
            row["missing_attachments"] = json!(
                d.mail_enclose
                    .iter()
                    .filter(|v| v[0] != 0
                        && !catalog.0.contains_key(&v[0])
                        && !catalog.1.stackables.contains_key(&v[0]))
                    .collect::<Vec<_>>()
            );
            for &[item, _] in q
                .items(&ui.completed_quests)
                .iter()
                .chain(&d.choices)
                .chain(&d.acceptance)
                .chain(d.mail_enclose.iter().filter(|v| {
                    catalog.0.contains_key(&v[0]) || catalog.1.stackables.contains_key(&v[0])
                }))
                .chain(d.collision_reward.iter().flat_map(|r| &r.items))
            {
                if item != 0
                    && let std::collections::btree_map::Entry::Vacant(entry) = names.entry(item)
                {
                    let fields = catalog.item_info(&a.pvf, item)?;
                    entry.insert(crate::game_ui::item_info::instance_name(
                        &a,
                        &fields,
                        catalog.0.get(&item).map(|e| e.slot),
                        0,
                    )?);
                }
            }
            if let Err(e) = windows(
                &mut ui,
                &mut a,
                &mut font,
                q,
                &mut row,
                &server[id.to_string()],
            ) {
                row["error"] = json!(format!("{e:#}"));
            }
        }
        output.insert(id, row);
    }
    std::fs::write(root.join("client.json"), serde_json::to_vec(&output)?)?;
    std::fs::write(root.join("items.json"), serde_json::to_vec(&names)?)?;
    Ok(())
}

/// 直接从本版任务目录选择六职业的转职首任务，核对默认显示和取消勾选后的等级边界。
#[test]
fn career_mentor_lists() -> Result<()> {
    let assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let mut ui = GameUi::default();
    ui.install_quest_offers(&assets)?;
    for job in 0..6 {
        for level in [17, 18, 28, 29, 34, 60] {
            ui.data.current = Some(dnf_protocol::player::CurrentCharacterInfo {
                actor_id: 1,
                job,
                growth: 0,
                level,
                expert_job: 0,
                expert_experience: 0,
            });
            let expected = ui
                .quest
                .table
                .values()
                .filter(|q| q.definition.job_change == Some(1) && ui.quest_eligible(q))
                .map(|q| (q.npc, q.id))
                .collect::<Vec<_>>();
            assert_eq!(
                expected.len(),
                if level < 18 {
                    0
                } else if job == 4 {
                    3
                } else {
                    4
                }
            );
            for (npc, id) in expected {
                assert!(ui.quest_rows(npc).iter().any(|q| q.id == id));
                ui.options.current.game.set_show_all_quests(false);
                assert_eq!(ui.quest_rows(npc).iter().any(|q| q.id == id), level <= 28);
                ui.options.current.game.set_show_all_quests(true);
            }
        }
    }
    Ok(())
}

/// 低等级过滤不能封住菜单入口。选角时未登记的完成位由频道的同等级可接表补足。
#[test]
fn quest_menu_and_relogin() -> Result<()> {
    let a =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let mut ui = GameUi::default();
    ui.data.current = Some(dnf_protocol::player::CurrentCharacterInfo {
        actor_id: 1,
        job: 4,
        growth: 1,
        level: 60,
        expert_job: 0,
        expert_experience: 0,
    });
    ui.install_quest_offers(&a)?;
    ui.completed_quests.insert(5197);
    ensure!(ui.quest_eligible(&ui.quest.table[&5271]));
    let mut payload = vec![60, 2, 0];
    for id in [5272u16, 5273] {
        payload.extend(id.to_le_bytes());
    }
    ui.data
        .receive(dnf_protocol::quest::ACCEPTABLE_QUEST_LIST, &payload)?;
    ensure!(!ui.quest_eligible(&ui.quest.table[&5271]));
    ensure!(ui.quest_eligible(&ui.quest.table[&5272]));
    ensure!(ui.quest_eligible(&ui.quest.table[&5273]));
    ensure!(!ui.quest_eligible(&ui.quest.table[&5274]));
    ui.completed_quests.clear();
    Arc::get_mut(&mut ui.quest.table)
        .unwrap()
        .retain(|id, _| *id == 1059);
    let npc = ui.quest.table[&1059].npc;
    ensure!(ui.quest_rows(npc).len() == 1);
    ui.options.current.game.set_show_all_quests(false);
    ensure!(ui.has_quests(&a, npc)? && ui.quest_rows(npc).is_empty());
    ui.options.current.game.set_show_all_quests(true);
    ensure!(ui.quest_rows(npc).len() == 1);
    Ok(())
}
