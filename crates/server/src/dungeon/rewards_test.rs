/// 固定概率两端，检查人数列、难度列、上限、独立金币、嵌套列表与精英额外一次。
#[test]
fn mob_drop_trials() -> Result<()> {
    use rand::{SeedableRng, rngs::StdRng};
    let doc = Doc::parse(
        b"[item] 12 10001 [/item]
        [common champion drop item] 13 10001 [/common champion drop item]
        [super champion drop item] 14 10001 [/super champion drop item]
        [independent drop]
        0 0 0 0 0 20 30 40 50 0 0
        0 0 1000000 0 0 1 2 3 4 2 1 [list] 15 1 [/list]
        16 1000000 0 0 0 1 1 1 1 1 0 [/independent drop]",
    )?;
    let drops = doc.drops()?;
    let mut rng = StdRng::seed_from_u64(1);
    let mut run = |script: &MonsterDrops, d, n, count, k| -> Result<Vec<_>> {
        let mut out = Vec::new();
        monster_drops(script, d, n, count, k, &mut rng, |id, qty| {
            out.push((id, qty));
            Ok(())
        })?;
        Ok(out)
    };
    assert_eq!(run(&drops, 0, 1, 0, 1)?, [(0, 20), (16, 1), (13, 1)]);
    assert_eq!(
        run(&drops, 1, 4, 1, 2)?,
        [(0, 50), (15, 1), (15, 1), (12, 1), (14, 1)]
    );
    assert_eq!(run(&drops, 2, 3, 0, 0)?, [(0, 40)]);
    assert!(run(&drops, 0, 0, 0, 0).is_err());
    assert!(run(&drops, 4, 1, 0, 0).is_err());
    let special = Doc::parse(b"[specific gen rate item] 1 17 1 [item] 12 10001")?.drops()?;
    assert_eq!(run(&special, 0, 1, 1, 3)?, [(17, 1), (17, 1)]);
    Ok(())
}

impl RewardRules {
    /// 普通表、MOB 独立表、指定表、类型和世界掉落共用地面 UID 与实例登记。
    pub fn drops(
        &mut self,
        pvf: &Archive,
        m: &MapMonster,
        entry: &DungeonEntry,
        counts: [i32; 2],
        members: usize,
        next: &mut u16,
    ) -> Result<Vec<GroundItem>> {
        self.room_drops(pvf, m, entry, counts, members, next, 0)
    }
}
