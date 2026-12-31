/// 在同一个委托人上切换任务分类，核对多条件竞争、教学优先级及邮箱容量边界。
#[test]
fn mark_priority() -> Result<()> {
    use Mark::*;
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let mut ui = GameUi::default();
    ui.data.current = Some(dnf_protocol::player::CurrentCharacterInfo {
        actor_id: 1,
        job: 0,
        growth: 0,
        level: 1,
        expert_job: 0,
        expert_experience: 0,
    });
    ui.install_quest_offers(&assets)?;
    let mut target = NpcTarget {
        control: crate::scene::ControlId(0),
        index: Some(2),
        rect: [0; 4],
        head: 0,
        skills: 0,
        post_box: false,
        quest_cursor: false,
        mark_rect: None,
    };
    ui.quest.offers.insert(2, vec![101]);
    assert_eq!(ui.npc_mark(target), Some(Epic(101)));
    ui.quest.new_offers.insert(101);
    assert_eq!(ui.npc_mark(target), Some(NewEpic(101)));
    for (grade, job, event, mark) in [
        (Grade::Daily, None, false, Daily(101)),
        (Grade::Daily, Some(1), false, Change),
        (Grade::Daily, Some(10), false, Evolve(101)),
        (Grade::Epic, Some(1), true, Event(101)),
        (Grade::CommonUnique, None, false, NewCommon),
    ] {
        let q = Arc::get_mut(&mut ui.quest.table)
            .unwrap()
            .get_mut(&101)
            .unwrap();
        q.definition.grade = Some(grade);
        q.definition.job_change = job;
        q.definition.event = Some(event);
        assert_eq!(ui.npc_mark(target), Some(mark));
    }
    ui.quest.new_offers.clear();
    assert_eq!(ui.npc_mark(target), Some(List));
    let q = Arc::get_mut(&mut ui.quest.table)
        .unwrap()
        .get_mut(&101)
        .unwrap();
    q.definition.job_change = Some(2);
    ui.data.current.as_mut().unwrap().growth = 1;
    assert_eq!(ui.npc_mark(target), Some(Awaken(101)));
    ui.quest.offers.clear();
    target.index = Some(1);
    target.skills = 1;
    ui.data.current.as_mut().unwrap().level = 3;
    assert_eq!(ui.npc_mark(target), Some(Teacher));
    ui.quest.order.push(101);
    ui.quest.active.insert(101, 0);
    assert_eq!(ui.npc_mark(target), Some(Complete(101)));
    ui.completed_modules.insert(16);
    assert_eq!(ui.npc_mark(target), Some(Teacher));
    ui.completed_modules.insert(17);
    assert_eq!(ui.npc_mark(target), Some(Complete(101)));
    ui.quest.in_dungeon = true;
    assert_eq!(ui.npc_mark(target), None);
    ui.quest.in_dungeon = false;
    target.index = Some(2);
    target.skills = 0;
    target.post_box = true;
    for (n, mark) in [
        (0i16, None),
        (1, Some(Mail)),
        (20, Some(Mail)),
        (21, Some(MailFull)),
    ] {
        ui.mail_notification(&assets, &n.to_le_bytes())?;
        assert_eq!(ui.npc_mark(target), mark);
    }
    ui.quest.active.insert(105, 1);
    assert_eq!(ui.npc_tutorial(1000), Some(51));
    for module in [17, 51, 64] {
        ui.completed_modules.remove(&module);
        assert!(ui.open_tutorial(&mut assets, i32::from(module), 0)?);
        ui.advance_dialog(true)?;
        assert!(ui.completed_modules.contains(&module));
    }
    assert_eq!(ui.npc_tutorial(1000), None);
    Ok(())
}
