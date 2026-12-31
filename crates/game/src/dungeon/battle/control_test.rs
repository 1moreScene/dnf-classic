use super::*;

#[derive(serde::Deserialize)]
struct Case {
    players: Vec<(u16, i32, i32, i32)>,
    target: Option<u16>,
    attacker: Option<u16>,
    choice: (u16, i32),
}

/// 与 Python 在隔离映像中执行的 50E422 → 50FC30 共用原始输入、胜出角色和代价。
#[test]
fn original_master_selection() -> Result<()> {
    let cases: Vec<Case> = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/resources/evidence/monster-control.json"
    )))?;
    for case in cases {
        let candidates: Vec<_> = case
            .players
            .into_iter()
            .map(|(actor, x, y, others)| Candidate {
                actor,
                position: Some([x, y, 0]),
                count: 1 + others,
            })
            .collect();
        let control = Master {
            target: case
                .target
                .map(|id| crate::action::Key::Character([0x111, id])),
            attacker: case.attacker,
            ..Default::default()
        };
        let position = [500, 100, 0];
        let winner = choose(position, &control, &candidates).context("no candidate")?;
        let selected = candidates
            .iter()
            .find(|c| c.actor == winner)
            .context("missing actor")?;
        assert_eq!((winner, selected.cost(position, &control)), case.choice);
    }
    Ok(())
}
