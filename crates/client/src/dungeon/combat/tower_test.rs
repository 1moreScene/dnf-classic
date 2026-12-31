/// 提交清场失败不移动，重发确认后的 5000 毫秒边界和末层均不换房。
#[test]
fn apc_tower_progress() {
    let mut state = Tower::default();
    assert_eq!(state.stage(false), Some(vec![1]));
    assert_eq!(state.stage(true), None);
    state.reply(true, 0);
    assert_eq!(state.stage(false), None);
    state.attacks = [3, 0, 5, 12];
    assert_eq!(
        DeathTowerStage::parse(&state.stage(true).unwrap()).unwrap(),
        DeathTowerStage::Clear(state.attacks)
    );
    state.reply(false, 10);
    assert!(state.movement((1, 2), [1, 0], [30, 40], 6000).is_none());
    assert!(state.stage(true).is_some());
    state.reply(true, 6100);
    state.reply(true, 6200);
    assert!(state.movement((1, 2), [1, 0], [30, 40], 11100).is_none());
    assert!(state.movement((2, 2), [0, 0], [30, 40], 11101).is_none());
    let msg = state.movement((1, 2), [1, 0], [30, 40], 11101).unwrap();
    assert_eq!(msg.position, [1, 0]);
    assert_eq!(msg.values_54, state.attacks);
    assert_eq!(msg.actor_position, [30, 40]);
    assert!(state.movement((1, 2), [1, 0], [30, 40], 11200).is_none());
}

/// 遍历正式 DGN 的 140 条中文词条与发言者。分别检查超时、手动结束、清场和重入。
#[test]
fn apc_tower_dialogues() -> Result<()> {
    use crate::game_ui::GameUi;
    use dnf_pvf::town::dungeon::DungeonScript;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut ui = GameUi::default();
    for (index, last) in [(11000, 45), (11001, 25)] {
        let script = DungeonScript::load(&assets.pvf, index)?;
        for n in 1..=last {
            let mut s = Tower::default();
            assert!(s.dialogue(&mut ui, &assets, &script, n, false, 0, false)?);
            assert!(!ui.npc_dialog.as_ref().unwrap().message.is_empty());
            assert!(s.dialogue(&mut ui, &assets, &script, n, false, 10000, false)?);
            if n % 2 == 1 {
                ui.advance_dialog(true)?;
            }
            assert!(!s.dialogue(&mut ui, &assets, &script, n, false, 10001, false)?);
            assert!(ui.npc_dialog.is_none());
            assert!(!s.dialogue(&mut ui, &assets, &script, n, true, 11000, false)?);
            assert!(!ui.npc_dialog.as_ref().unwrap().message.is_empty());
            assert!(!s.dialogue(&mut ui, &assets, &script, n, true, 16001, false)?);
            assert!(ui.npc_dialog.is_none() && ui.tutorial_flag.is_none());
            assert_eq!(s.recovery(false, 0), None);
            assert_eq!(s.recovery(true, 3000), Some(3000));
            assert_eq!(s.recovery(true, 4000), None);
        }
    }
    Ok(())
}
