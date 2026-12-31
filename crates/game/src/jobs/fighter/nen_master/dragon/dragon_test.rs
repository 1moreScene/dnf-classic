/// 原 6504C0 对十个当前朝向及九种键组合逐项执行，覆盖两个方向同样近的转向选择。
#[test]
fn fighter_nen_attack_dragon_turns() -> Result<()> {
    let rows: Vec<[u8; 4]> = serde_json::from_str(include_str!(
        "../../../../../../../docs/pvf-script/evidence/nen-dragon.json"
    ))?;
    assert_eq!(rows.len(), 90);
    let axes = [
        Direction::Left,
        Direction::Right,
        Direction::Up,
        Direction::Down,
        Direction::Stopped,
    ];
    for [heading, x, y, result] in rows {
        let target = requested(heading, [axes[x as usize], axes[y as usize]]);
        assert_eq!(turn(heading, target), result, "{heading} {x} {y}");
    }
    Ok(())
}
