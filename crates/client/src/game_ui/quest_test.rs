/// 用真实任务表和中文词条构建全部副职业详情、开店、机器管理和公会窗口。
#[test]
fn common_skill_town_panels() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    assets.equipment()?;
    let mut font = Font::new(assets.font()?)?;
    let empty = |a: &mut Assets| {
        Scene::from_document(
            "town",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            a,
        )
    };
    let mut ui = GameUi::default();
    ui.data.current = Some(dnf_protocol::player::CurrentCharacterInfo {
        actor_id: 1,
        job: 0,
        growth: 0,
        level: 60,
        expert_job: 0,
        expert_experience: 0,
    });
    let event = |name: &str, kind| UiEvent {
        control: crate::scene::ControlId(0),
        name: name.into(),
        kind,
        window_generation: None,
    };
    // 核对原始发言者表、名称来源、六职业头像和 -2 帧替代，不依赖后续任务刚好使用特定前缀。
    use dnf_pvf::town::tutorial::{DialogSpeaker::*, DialogWindowImageIndex};
    let faces = DialogWindowImageIndex::parse(&assets.pvf.read("etc/dialogwindowimageindex.etc")?)?;
    for (line, speaker, frame) in [
        ("<npc::1>", Npc(1), 0),
        ("<apc::605>", Apc(605), 0),
        ("<monster::22>", Monster(22), 0),
        ("<npc::-1>", Npc(-1), 43),
        ("<monster::-2>", Monster(-2), 48),
        ("<apc::411>", Apc(411), 48),
    ] {
        assert_eq!(
            DialogWindowImageIndex::speaker_line(line)?,
            Some((speaker, ""))
        );
        let (path, actual) = faces.face(speaker, None)?;
        assert_eq!(actual, frame);
        assets.sprite(path, actual)?;
        assert!(!ui.dialog_name(&assets, speaker)?.is_empty());
    }
    for (job, frame) in [51, 53, 55, 52, 54, 49].into_iter().enumerate() {
        let (path, actual) = faces.face(Npc(0), Some(job.try_into()?))?;
        assert_eq!(actual, frame);
        assets.sprite(path, actual)?;
    }
    // 每段对白分别展开和推进，逐项核对本地化文本。最后一段后仅能进入确认页。
    let replay = |ui: &mut GameUi,
                  assets: &mut Assets,
                  font: &mut Font,
                  id: u16,
                  text: &str,
                  finish: bool|
     -> Result<()> {
        let handle = ui
            .manager
            .find(super::WindowKind::Popup(107))
            .context("missing quest dialog")?;
        for (i, line) in text.lines().filter(|line| !line.is_empty()).enumerate() {
            let state = ui.quest.dialog.context("missing dialog state")?;
            assert!(!state.reward && state.finish == finish);
            assert_eq!(ui.npc_dialog.as_ref().unwrap().message, line);
            ui.key("Enter")?;
            let mut scene = empty(assets)?;
            ui.draw_quests(&mut scene, assets, font)?;
            let window = ui.manager.window(handle)?;
            ui.npc_dialog
                .as_ref()
                .unwrap()
                .build(&mut scene, assets, font, window)?;
            ui.quest_dialog_layer(&mut scene, assets, font, window.position)?;
            ui.update_dialog(&mut scene, font)?;
            let key = if finish {
                "quest:finish"
            } else {
                "quest:accept"
            };
            assert!(scene.find(key)?.index() < scene.modal_start);
            assert!(scene.states[scene.find("npc-dialog:arrow")?.index()].visible);
            let name = match (finish, i) {
                (false, 0) => format!("dialog-{id}"),
                (false, _) => format!("depend-{id}-{i}"),
                (true, _) => format!("complete-{id}-{i}"),
            };
            super::window::snapshot(&mut scene, assets, font, &name)?;
            ui.key("Enter")?;
        }
        assert!(ui.quest.dialog.unwrap().reward && ui.dialog_queue.is_empty());
        Ok(())
    };
    // 真实命中框应高于推进对白的透明按钮，避免点击接受时只退出不发包。
    let press = |scene: &mut Scene, font: &mut Font, action: &str| -> Result<Vec<UiEvent>> {
        let x = if action == "npc-dialog:accept" {
            495
        } else {
            549
        };
        scene.pointer_move(Some([13 + x + 20, 297 + 130 + 8]), font)?;
        assert_eq!(scene.hit(), Some((scene.find(action)?.index(), 0)));
        scene.mouse(true, font)?;
        scene.mouse(false, font)?;
        Ok(scene.drain_events())
    };
    let table = Quest::professions(&assets.pvf)?;
    assert_eq!(table.len(), 8);
    // 任务 38 同时有两个固定项和五个可选项，角色有前置完成位且已经拜访交付人。
    ui.quest.table = Arc::new(Quest::catalog(&assets.pvf)?);
    // 索西雅的 1059。隔离频道应答，检查点击帧、拒绝、重试和成功帧。
    {
        let mut npc = GameUi::default();
        npc.data.current = ui.data.current.clone();
        npc.data.current.as_mut().unwrap().level = 3;
        npc.quest.table = ui.quest.table.clone();
        npc.quest.owner = Some(5);
        let accept = event("quest:accept", EventKind::Clicked);
        for ok in [false, true] {
            npc.quest_events(&[event("quest:row:1059", EventKind::Clicked)], &assets, 0)?;
            if npc.npc_dialog.is_some() {
                npc.key("Escape")?;
            }
            assert!(npc.manager.find(WindowKind::Resident(14)).is_none());
            let mut detail = empty(&mut assets)?;
            npc.draw_quests(&mut detail, &mut assets, &mut font)?;
            let label = if ok { "quest-1059" } else { "quest-1059-denied" };
            super::window::snapshot(&mut detail, &mut assets, &mut font, label)?;
            let button = detail.find("quest:accept")?;
            detail.pointer_move(Some([410, 397]), &mut font)?;
            assert_eq!(detail.hit(), Some((button.index(), 0)));
            detail.mouse(true, &mut font)?;
            detail.mouse(false, &mut font)?;
            let request = npc.quest_events(&detail.drain_events(), &assets, 0)?.unwrap();
            assert!(matches!(request, Request::Accept(1059)));
            assert!(npc.quest.pending && npc.quest.selected.is_none());
            assert!(npc.quest_events(std::slice::from_ref(&accept), &assets, 1)?.is_none());
            let mut pending = empty(&mut assets)?;
            npc.draw_quests(&mut pending, &mut assets, &mut font)?;
            pending.find("quest:row:1059")?;
            pending.find("game-window:active:close")?;
            assert!(pending.find("quest:detail:close").is_err());
            assert!(pending.find("game-window:active:row:1059").is_err());
            super::window::snapshot(&mut pending, &mut assets, &mut font, &format!("{label}-pending"))?;
            npc.quest_result(request, ok);
            npc.load_quest_faces(&assets)?;
            let mut done = empty(&mut assets)?;
            npc.draw_quests(&mut done, &mut assets, &mut font)?;
            done.find("game-window:active:close")?;
            assert!(done.find("quest:detail:close").is_err());
            assert_eq!(done.find("game-window:active:row:1059").is_ok(), ok);
            if ok {
                super::window::snapshot(&mut done, &mut assets, &mut font, "quest-1059-accepted")?;
            }
        }
    }
    // 拆毁 818 的任务在 32 号地下城生效，错误物件、错误地下城和超过剩余量的销毁均不得重复扣减。
    ui.quest.active.insert(4410, 1);
    assert!(
        ui.quest
            .building_requests(&assets, 31, 0, &[818])?
            .is_empty()
    );
    assert!(matches!(
        ui.quest
            .building_requests(&assets, 32, 0, &[815, 818, 818])?
            .as_slice(),
        [Request::Building(4410, 0x10)]
    ));
    assert_eq!(ui.quest.active.remove(&4410), Some(1));
    // 26 必须先在 34 触发，再回到交付人 19。
    ui.quest.owner = Some(19);
    ui.quest.active.insert(26, 1);
    ui.quest.order.push(26);
    ui.visit_quest_npc(19);
    assert!(ui.quest.visits.is_empty() && !ui.can_finish(&ui.quest.table[&26]));
    ui.visit_quest_npc(34);
    assert!(matches!(
        ui.quest.visits.as_slice(),
        [Request::Trigger(26, true)]
    ));
    ui.quest_progress_reply(&assets, 26, true, 0, true)?;
    assert!(ui.can_finish(&ui.quest.table[&26]));
    ui.quest.visits.clear();
    ui.quest.active.remove(&26);
    ui.quest.owner = None;
    // 416EDA 的普通物品格式与资格横幅共用 55，关闭时必须释放模态。
    for (id, items, experience) in [
        (91, vec![[0, 100], [1065, 3], [1001, 3]], 20),
        (2601, vec![], 0),
    ] {
        ui.open_quest_reward(id, dnf_protocol::quest::Reward { experience, items })?;
        let mut scene = empty(&mut assets)?;
        let w = ui
            .manager
            .visible()
            .find(|w| w.kind == super::WindowKind::Popup(55))
            .unwrap();
        ui.draw_quest_reward(&mut scene, &mut assets, &mut font, w)?;
        scene.find(if id == 91 {
            "quest-result:exp"
        } else {
            "quest-result:hell"
        })?;
        super::window::snapshot(
            &mut scene,
            &mut assets,
            &mut font,
            &format!("quest-result-{id}"),
        )?;
        assert!(ui.reward_events(&[event("quest-result:accept", EventKind::Clicked)])?);
        assert!(!ui.reward_events(&[])?);
    }
    ui.completed_quests.insert(37);
    ui.quest.active.insert(38, 0);
    ui.quest.owner = Some(12);
    ui.quest.selected = Some(38);
    let mut detail = empty(&mut assets)?;
    ui.draw_quests(&mut detail, &mut assets, &mut font)?;
    super::window::snapshot(&mut detail, &mut assets, &mut font, "quest-choice")?;
    assert!(ui.finish_order(38, None).is_none());
    assert_eq!(ui.quest.notice.take(), Some(4120));
    let button = detail.find("quest:choice:pick:1")?;
    let [x, y, _, _] = detail.activation_rects[&button.index()];
    let hover = &detail.activation_hover[&button.index()];
    assert_eq!(hover.sprite.path, "interface/base.img");
    assert_eq!((hover.sprite.frame, hover.effect), (175, 2));
    assert_eq!(detail.state(button)?.position, [x + 2, y + 2]);
    assert!(detail.find("quest:choice:selected").is_err());
    detail.pointer_move(Some([x + 5, y + 5]), &mut font)?;
    assert_eq!(detail.hit(), Some((button.index(), 0)));
    detail.mouse(true, &mut font)?;
    detail.mouse(false, &mut font)?;
    ui.quest_events(&detail.drain_events(), &assets, 0)?;
    assert!(matches!(
        ui.finish_order(38, ui.quest.choice),
        Some(Request::Finish(38, 1, 1))
    ));
    let mut chosen = empty(&mut assets)?;
    ui.draw_quests(&mut chosen, &mut assets, &mut font)?;
    for (layer, frame, effect) in [("selected-light", 0, 2), ("selected", 1, 0)] {
        let id = chosen.find(&format!("quest:choice:{layer}"))?;
        let dnf_pvf::ui::Parameters::Image(image) = chosen.parameters(id)? else {
            anyhow::bail!("missing reward selection layer");
        };
        assert_eq!(image.sprite.path, "interface/itemselect.img");
        assert_eq!((image.sprite.frame, image.effect), (frame, effect));
        assert_eq!(chosen.state(id)?.position, [x - 2, y - 2]);
    }
    super::window::snapshot(&mut chosen, &mut assets, &mut font, "quest-chosen")?;
    // 任务 407 每份需要十个 3183。按两份打开 105，越界增加仍为两份，取消不应发命令。
    ui.quest.owner = Some(18);
    ui.quest.active.insert(407, 0);
    ui.quest.selected = Some(407);
    ui.data.inventory.spaces.entry(0).or_default().insert(
        73,
        dnf_protocol::inventory::Item {
            id: 3183,
            slot: 73,
            additional: 20,
            ..Default::default()
        },
    );
    let finish = event("quest:finish", EventKind::Clicked);
    assert!(
        ui.quest_events(std::slice::from_ref(&finish), &assets, 0)?
            .is_none()
            && ui.repeating()
    );
    let mut repeat = empty(&mut assets)?;
    ui.draw_quests(&mut repeat, &mut assets, &mut font)?;
    ui.draw_repeat(&mut repeat, &mut assets, &mut font)?;
    super::window::snapshot(&mut repeat, &mut assets, &mut font, "quest-repeat")?;
    ui.key("Escape")?;
    assert!(!ui.repeating() && ui.quest.selected == Some(407));
    ui.quest_events(&[finish], &assets, 0)?;
    ui.quest_events(
        &[event("quest-repeat:plus-ten", EventKind::Clicked)],
        &assets,
        0,
    )?;
    assert!(matches!(
        ui.quest_events(&[event("quest-repeat:ok", EventKind::Clicked)], &assets, 0)?,
        Some(Request::Finish(407, 0, 2))
    ));
    ui.data.inventory.spaces.remove(&0);
    // 神秘的晶体 1 从手册交付，没有 NPC 窗口。固定奖励十个、可选七个均不决定交付次数。
    ui.quest.owner = None;
    ui.quest.pending = false;
    ui.quest.active.insert(1228, 0);
    ui.quest.choice = Some(1);
    ui.data.inventory.spaces.entry(0).or_default().insert(
        73,
        dnf_protocol::inventory::Item {
            id: 3015,
            slot: 73,
            additional: 10,
            ..Default::default()
        },
    );
    assert!(ui.manual_action(1228, "finish"));
    assert!(!ui.repeating());
    assert!(matches!(ui.quest.manual_request.take(), Some(Request::Finish(1228, 1, 1))));
    ui.quest.pending = false;
    ui.data.inventory.spaces.get_mut(&0).unwrap().get_mut(&73).unwrap().additional = 20;
    assert!(ui.manual_action(1228, "finish"));
    assert!(ui.repeating() && ui.npc_modal() && ui.npc_dialog.is_none());
    assert!(ui.quest_dialog_events(&[event("quest-repeat:cancel", EventKind::Clicked)])?.1.is_none());
    assert!(!ui.repeating() && ui.quest.choice == Some(1));
    assert!(ui.manual_action(1228, "finish"));
    let mut count = empty(&mut assets)?;
    ui.draw_repeat(&mut count, &mut assets, &mut font)?;
    super::window::snapshot(&mut count, &mut assets, &mut font, "quest-repeat-manual")?;
    let ok = count.find("quest-repeat:ok")?;
    let [x, y] = count.state(ok)?.position;
    count.pointer_move(Some([x + 5, y + 5]), &mut font)?;
    assert_eq!(count.hit(), Some((ok.index(), 0)));
    count.mouse(true, &mut font)?;
    count.mouse(false, &mut font)?;
    let clicks = count.drain_events();
    assert!(matches!(ui.quest_dialog_events(&clicks)?, (true, Some(Request::Finish(1228, 1, 2)))));
    assert!(ui.quest.pending && !ui.repeating() && ui.quest_dialog_events(&clicks)?.1.is_none());
    ui.data.inventory.spaces.remove(&0);
    ui.quest = QuestWindow::default();
    ui.completed_quests.clear();
    // 副职业专项快照只加载待测的八条，避免其他可接任务改变行号。
    ui.quest.table = Arc::new(table);
    let table = ui.quest.table.clone();
    for (&id, q) in table.iter() {
        ui.completed_quests = q
            .definition
            .prerequisites
            .iter()
            .flatten()
            .copied()
            .collect();
        assert!(ui.has_quests(&assets, q.npc)?);
        ui.quest.owner = Some(q.npc);
        let mut scene = empty(&mut assets)?;
        ui.draw_quests(&mut scene, &mut assets, &mut font)?;
        let row = scene.find(&format!("quest:row:{id}"))?;
        let [x, y, _, _] = scene.activation_rects[&row.index()];
        // 命中区域在绘制时生成，首帧与实际输入使用同一份场景。
        super::window::snapshot(&mut scene, &mut assets, &mut font, &format!("list-{id}"))?;
        scene.pointer_move(Some([x + 1, y + 21]), &mut font)?;
        assert_ne!(scene.hit(), Some((row.index(), 0)));
        scene.pointer_move(Some([x + 1, y + 1]), &mut font)?;
        super::window::snapshot(&mut scene, &mut assets, &mut font, &format!("hover-{id}"))?;
        assert_eq!(scene.hit(), Some((row.index(), 0)));
        scene.mouse(true, &mut font)?;
        scene.mouse(false, &mut font)?;
        ui.quest_events(&scene.drain_events(), &assets, 0)?;
        assert!(
            ui.quest_events(&[event("quest:accept", EventKind::Clicked)], &assets, 1)?
                .is_none()
        );
        let handle = ui.manager.find(super::WindowKind::Popup(107)).unwrap();
        let depend = assets.script_text(&q.depend)?;
        replay(&mut ui, &mut assets, &mut font, id, &depend, false)?;
        let mut reward = empty(&mut assets)?;
        ui.draw_quests(&mut reward, &mut assets, &mut font)?;
        let window = ui.manager.window(handle)?;
        ui.npc_dialog
            .as_ref()
            .unwrap()
            .build(&mut reward, &mut assets, &mut font, window)?;
        ui.quest_dialog_layer(&mut reward, &mut assets, &mut font, window.position)?;
        ui.update_dialog(&mut reward, &mut font)?;
        super::window::snapshot(&mut reward, &mut assets, &mut font, &format!("offer-{id}"))?;
        reward.find("npc-dialog:accept")?;
        reward.find("npc-dialog:decline")?;
        assert!(reward.find("npc-dialog:finish").is_err());
        assert!(!reward.states[reward.find("npc-dialog:body")?.index()].visible);
        // 同一任务分别走退出、拒绝和接受，只有接受会进入等待频道回执的状态。
        for action in ["Escape", "npc-dialog:decline", "npc-dialog:accept"] {
            if action == "Escape" {
                ui.key("Escape")?;
            } else {
                ui.open_quest_dialog(&assets, id, 0)?;
                for _ in 0..2 * (ui.dialog_queue.len() + 1) {
                    ui.key("Enter")?;
                }
                let clicks = press(&mut reward, &mut font, action)?;
                let (consumed, req) = ui.quest_dialog_events(&clicks)?;
                assert!(consumed);
                assert!(ui.quest_dialog_events(&clicks)?.1.is_none());
                if action == "npc-dialog:accept" {
                    assert!(matches!(req, Some(Request::Accept(qid)) if qid == id));
                    ui.quest_result(Request::Accept(id), false);
                } else {
                    assert!(req.is_none() && !ui.quest.pending);
                }
            }
        }
        assert!(
            ui.npc_dialog.is_none() && ui.dialog_queue.is_empty() && ui.quest.selected == Some(id)
        );
        let mut scene = empty(&mut assets)?;
        ui.draw_quests(&mut scene, &mut assets, &mut font)?;
        scene.find("quest:accept")?;
        scene.find(if q.profession.is_some() {
            "quest:reward:profession"
        } else {
            "quest:reward:count"
        })?;
        scene.find(&format!("quest:row:{id}"))?;
        super::window::snapshot(&mut scene, &mut assets, &mut font, &format!("quest-{id}"))?;
        ui.escape_quest();
        assert!(ui.quest.owner.is_some() && ui.quest.selected.is_none());
        ui.quest.active.insert(id, 1);
        ui.open_quest_dialog(&assets, id, 0)?;
        assert!(ui.npc_dialog.is_none());
        if let Objective::Seeking(items) = &q.objective {
            let bag = ui.data.inventory.spaces.entry(0).or_default();
            for (index, &(id, additional)) in items.iter().enumerate() {
                let slot = (index + 10).try_into()?;
                bag.insert(
                    slot,
                    dnf_protocol::inventory::Item {
                        id,
                        slot,
                        additional,
                        ..Default::default()
                    },
                );
            }
        }
        {
            ui.quest.owner = Some(q.complete);
            // 旧测试只切换交付人就视作拜访成功，实际须经过命令 35 的成功响应。
            ui.open_quest_dialog(&assets, id, 0)?;
            assert!(ui.npc_dialog.is_none());
            ui.quest_progress_reply(&assets, id, true, 0, true)?;
            ui.open_quest_dialog(&assets, id, 0)?;
            ui.quest.selected = Some(id);
            let solve = assets.script_text(&q.solve)?;
            replay(&mut ui, &mut assets, &mut font, id, &solve, true)?;
            let mut reward = empty(&mut assets)?;
            ui.draw_quests(&mut reward, &mut assets, &mut font)?;
            let handle = ui.manager.find(super::WindowKind::Popup(107)).unwrap();
            let window = ui.manager.window(handle)?;
            ui.npc_dialog
                .as_ref()
                .unwrap()
                .build(&mut reward, &mut assets, &mut font, window)?;
            ui.quest_dialog_layer(&mut reward, &mut assets, &mut font, window.position)?;
            ui.update_dialog(&mut reward, &mut font)?;
            reward.find("npc-dialog:finish")?;
            super::window::snapshot(&mut reward, &mut assets, &mut font, &format!("solve-{id}"))?;
            let clicks = press(&mut reward, &mut font, "npc-dialog:finish")?;
            assert!(
                matches!(ui.quest_dialog_events(&clicks)?.1, Some(Request::Finish(qid,0,1)) if qid==id)
            );
            assert!(ui.quest_dialog_events(&clicks)?.1.is_none());
            ui.quest_result(Request::Finish(id, 0, 1), false);
        }
        ui.data.inventory.spaces.remove(&0);
        ui.quest.active.remove(&id);
        ui.close_quests();
    }
    ui.open_guild()?;
    use dnf_protocol::guild::Command;
    let mut modal = None;
    let mut scene = empty(&mut assets)?;
    ui.draw_guild(&mut scene, &mut assets, &mut font)?;
    super::window::snapshot(&mut scene, &mut assets, &mut font, "guild-intro")?;
    assert!(matches!(
        ui.guild_events(
            &[event("guild:yes", EventKind::Clicked)],
            0,
            &mut modal,
            &assets
        ),
        Some(Command::OpenRegistration)
    ));
    ui.guild_result(&assets, &Command::OpenRegistration, None, &mut modal)?;
    let mut scene = empty(&mut assets)?;
    ui.draw_guild(&mut scene, &mut assets, &mut font)?;
    super::window::snapshot(&mut scene, &mut assets, &mut font, "guild-create")?;
    let cmd = ui.guild_events(
        &[
            event("guild:name", EventKind::TextChanged("公会".into())),
            event("guild:check-name", EventKind::Clicked),
        ],
        100,
        &mut modal,
        &assets,
    ).context("missing duplicate check")?;
    assert!(matches!(&cmd, Command::CheckName(name) if name == "公会"));
    ui.guild_result(&assets, &cmd, None, &mut modal)?;
    assert!(
        ui.guild_events(
            &[
                event("guild:name", EventKind::TextChanged("公会二".into())),
                event("guild:create", EventKind::Clicked)
            ],
            110,
            &mut modal,
            &assets
        )
        .is_none()
    );
    assert!(
        ui.guild_events(
            &[event("guild:check-name", EventKind::Clicked)],
            3100,
            &mut modal,
            &assets
        )
        .is_none()
    );
    let cmd = ui
        .guild_events(
            &[event("guild:check-name", EventKind::Clicked)],
            3101,
            &mut modal,
            &assets,
        )
        .context("check timeout")?;
    ui.guild_result(&assets, &cmd, None, &mut modal)?;
    assert!(matches!(
        ui.guild_events(
            &[event("guild:create", EventKind::Clicked)],
            3200,
            &mut modal,
            &assets
        ),
        Some(Command::SubmitRegistration)
    ));
    ui.guild_result(&assets, &Command::SubmitRegistration, None, &mut modal)?;
    ui.data.guild = Some(dnf_protocol::guild::GuildInfo {
        name: "公会".into(),
        master: true,
        members: 10,
        experience: 675,
        ..Default::default()
    });
    // 9E73AA 提交后关闭登记窗；重新打开社区页才请求公会成员。
    assert!(!ui.guild_window.open);
    ui.open_guild()?;
    let mut body = vec![1];
    body.extend(42u32.to_le_bytes());
    dnf_protocol::put_string(&mut body, &dnf_protocol::name_bytes("公会")?);
    body.extend(0u32.to_le_bytes());
    body.extend(10u16.to_le_bytes());
    body.push(10);
    for i in 0..10 {
        dnf_protocol::put_string(&mut body, format!("Member{i}").as_bytes());
        dnf_protocol::put_string(&mut body, b"");
        body.extend(60u16.to_le_bytes());
        body.extend([
            0,
            0,
            if i == 0 { 255 } else { 1 },
            0,
            0,
            if i == 1 { 2 } else { 3 },
        ]);
        body.extend(0u32.to_le_bytes());
    }
    ui.guild_page(dnf_protocol::guild::CALL_GUILD_MEMBERS, &body)?;
    let mut scene = empty(&mut assets)?;
    ui.draw_guild(&mut scene, &mut assets, &mut font)?;
    assert!(scene.find("guild:select:0").is_err());
    let member = scene.find("guild:select:1")?;
    let [x, y, _, _] = scene.activation_rects[&member.index()];
    let idle = super::window::snapshot(&mut scene, &mut assets, &mut font, "guild-members")?;
    scene.pointer_move(Some([x + 5, y + 5]), &mut font)?;
    let hover = super::window::snapshot(&mut scene, &mut assets, &mut font, "guild-hover")?;
    assert_ne!(idle, hover);
    assert_eq!(scene.hit(), Some((member.index(), 0)));
    scene.mouse(true, &mut font)?;
    scene.mouse(false, &mut font)?;
    let events = scene.drain_events();
    ui.guild_input(&mut scene, &events, &mut modal, &assets)?;
    let mut menu = empty(&mut assets)?;
    ui.draw_guild(&mut menu, &mut assets, &mut font)?;
    super::window::snapshot(&mut menu, &mut assets, &mut font, "guild-menu")?;
    let commands = [
        "guild:menu",
        "guild:party-whisper",
        "guild:party-friend-add",
        "guild:party-block",
        "guild:kick",
        "guild:delegate",
        "guild:grade:0",
        "guild:grade:4",
        "guild:grade:3",
    ];
    let [left, top, _, _] = layout::command_rect([x + 5, y + 5], commands.len() - 1);
    for (i, name) in commands.iter().enumerate() {
        let control = menu.find(name)?;
        assert_eq!(
            menu.states[control.index()].position,
            [left, top + 21 * i as i32]
        );
    }
    assert_eq!(layout::command_rect([638, 478], 5), [548, 354, 100, 126]);
    assert!(menu.find("guild:select:1")?.index() < menu.modal_start);
    ui.guild_events(
        &[event("guild:delegate", EventKind::Clicked)],
        4001,
        &mut modal,
        &assets,
    );
    let mut question = empty(&mut assets)?;
    ui.draw_guild(&mut question, &mut assets, &mut font)?;
    question.find("guild:yes")?;
    assert!(question.find("guild:select:1").is_err());
    ui.escape_guild();
    assert!(ui.guild_window.open);
    assert!(matches!(ui.guild_events(
        &[event("guild:offline", EventKind::Checked(true))],
        4002,
        &mut modal,
        &assets,
    ), Some(Command::List(true))));
    ui.guild_page(dnf_protocol::guild::CALL_GUILD_ALL_MEMBERS, &body)?;
    ui.guild_result(&assets, &Command::List(true), None, &mut modal)?;
    let mut scene = empty(&mut assets)?;
    ui.draw_guild(&mut scene, &mut assets, &mut font)?;
    assert!(scene.find("guild:select:0").is_err());
    ui.guild_events(
        &[event("guild:scroll", EventKind::ValueChanged(2))],
        4002,
        &mut modal,
        &assets,
    );
    for (n, column) in [(2, "job"), (3, "memo")] {
        ui.guild_events(
            &[event("guild:next", EventKind::Clicked)],
            4003,
            &mut modal,
            &assets,
        );
        let mut scene = empty(&mut assets)?;
        ui.draw_guild(&mut scene, &mut assets, &mut font)?;
        scene.find(&format!("guild:select:0:{column}"))?;
        super::window::snapshot(
            &mut scene,
            &mut assets,
            &mut font,
            &format!("guild-page-{n}"),
        )?;
    }
    ui.close_npc()?;
    ui.data.current.as_mut().unwrap().expert_job = 3;
    ui.data.expert_machine = Some([1, 299]);
    ui.toggle_store(1)?;
    let mut scene = empty(&mut assets)?;
    ui.draw_store(&mut scene, &mut assets, &mut font)?;
    super::window::snapshot(&mut scene, &mut assets, &mut font, "shop")?;
    assert_eq!(scene.focus, Some(scene.find("disjoint:title")?));
    assert!(ui.cycle_store(&mut scene)?);
    assert_eq!(scene.focus, Some(scene.find("disjoint:fee")?));
    assert!(ui.cycle_store(&mut scene)?);
    assert_eq!(scene.focus, Some(scene.find("disjoint:title")?));
    for op in [
        dnf_protocol::production::REPAIR_DISJOINT_MACHINE,
        dnf_protocol::production::UPGRADE_DISJOINT_MACHINE,
        dnf_protocol::production::GIVEUP_EXPERT_JOB,
    ] {
        ui.open_manage(&assets, op)?;
        let mut scene = empty(&mut assets)?;
        ui.draw_store(&mut scene, &mut assets, &mut font)?;
        scene.find("disjoint:ok")?;
    }
    Ok(())
}
