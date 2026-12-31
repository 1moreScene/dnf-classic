/// 鹰犬首房喷火兵同一行为关掉目标转向并切换攻击，两套执行状态都必须保留。
#[test]
fn fireman_shoot_facing_and_attack() -> Result<()> {
    use crate::action::{FrameTriggers, TriggerAction, TriggerOverrides};
    let pvf = crate::test_archive()?;
    let doc = crate::action::playback_document(
        &pvf.read("monster/newmonsters/ranjerus/fireman/action/shoot.act")?,
    )?;
    let triggers = FrameTriggers::read(&doc)?;
    let mut facing = Doc::parse(b"[is direction to move] 0")?.facing()?;
    let mut state = TriggerOverrides::default();
    triggers.enter(&mut state, &mut facing, TriggerAction::Attack(0), 0);
    assert!(facing.by_target);
    triggers.enter(&mut state, &mut facing, TriggerAction::Attack(0), 1);
    assert!(!facing.by_target);
    assert!(movement(&doc, false)?.unwrap().attack_successor(1));
    Ok(())
}
