/// 确认前只持有预览，退出学习时同时收回弹窗和计划，不能提前写入角色技能。
#[test]
fn pending_skill_purchase() -> Result<()> {
    let mut ui = GameUi::default();
    let plan = Learned { sp: 20, slot: 0, id: 5, level: 1 };
    let position = [120, 80];
    crate::global::window::requestBuySkill(&mut ui, plan, position)?;
    let handle = ui.manager.find(CONFIRM).context("missing confirmation")?;
    assert_eq!(ui.manager.window(handle)?.position, position);
    assert_eq!(ui.learning.pending, Some(plan));
    assert!(ui.data.skill_info.is_none());
    ui.close_learning()?;
    assert!(ui.manager.find(CONFIRM).is_none());
    assert!(ui.learning.pending.is_none());
    assert!(ui.data.skill_info.is_none());
    Ok(())
}
