use super::*;

#[test]
/// 使用归档目录覆盖 LST 以外的样例，并且逐份调用语义读取器。
fn mob_archive() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &crate::KeyMaterial::default(),
    )?;
    let mut counts = [0usize; 7];
    let mut errors = Vec::new();
    for entry in pvf
        .entries()
        .iter()
        .filter(|e| e.path.to_ascii_lowercase().ends_with(".mob"))
    {
        let doc =
            MonsterDocument::parse(&pvf.read_entry(entry)?).with_context(|| entry.path.clone())?;
        counts[0] += 1;
        let mut check = || -> Result<()> {
            doc.durability()?;
            doc.facing()?;
            for field in doc.additional() {
                field?;
            }
            doc.name()?;
            doc.face()?;
            doc.die_effect()?;
            doc.ability_table()?;
            doc.ability_category()?;
            doc.summon_skill_status_up_rate()?;
            doc.elemental_resistances(doc.field("[level]")?.integer(0)?)?;
            doc.equipment()?;
            let drops = doc.drops()?;
            counts[1] += drops.independent.len();
            counts[2] += drops
                .independent
                .iter()
                .filter(|d| d.choices.is_some())
                .count();
            let throws = doc.throws()?;
            counts[3] += throws.len();
            counts[4] += throws.iter().map(|t| t.objects.len()).sum::<usize>();
            counts[5] += doc.cooltimes()?.len();
            counts[6] += doc
                .pattern(&entry.path)?
                .scripts
                .iter()
                .map(Vec::len)
                .sum::<usize>();
            doc.attack_kinds()?;
            Ok(())
        };
        if let Err(e) = check() {
            errors.push(format!("{}: {e:#}", entry.path));
        }
    }
    println!("MOB {counts:?}");
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    assert_eq!(counts, [856, 775, 78, 51, 128, 2024, 7024]);
    Ok(())
}

/// 使用归档近身攻击判定验证左右朝向、边界、冷却和难度回退。
#[test]
fn mob_ai() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &crate::KeyMaterial::default(),
    )?;
    let path = "monster/newmonsters/aganzo/pubman/gang3.mob";
    let pattern = MonsterDocument::parse(&pvf.read(path)?)?.pattern(path)?;
    assert_eq!(pattern.intelligence, [50, 50, 5000]);
    let file = pattern.scripts(0)?[2].as_ref().unwrap();
    let tree = ai::Decision::parse(&pvf.read(file)?)?.unwrap();
    for right in [true, false] {
        let run = |x: i32, y, cooling| {
            tree.run(
                ai::Context {
                    from: [0; 3],
                    to: [if right { x } else { -x }, y, 0],
                    right,
                    hp: [1, 1],
                    state: 0,
                    target_state: 0,
                    level: 1,
                    random: 0,
                    command: -1,
                },
                || panic!(),
                |index| {
                    assert_eq!(index, 0);
                    cooling
                },
                |_| panic!(),
            )
        };
        assert_eq!(run(100, 20, false), 0);
        assert_eq!(run(100, -20, true), -1);
        assert_eq!(run(-1, 0, false), -1);
        assert_eq!(run(100, 21, false), -1);
    }
    let doc = MonsterDocument::parse(b"[ai pattern] [normal] `a.ai` [king] `` [/ai pattern]")?;
    let pattern = doc.pattern(path)?;
    assert_eq!(pattern.intelligence, [100, 100, 5000]);
    assert_eq!(pattern.think_term, 1000);
    assert_eq!(pattern.scripts(1)?, pattern.scripts(0)?);
    assert_eq!(pattern.scripts(3)?, &[None]);
    assert!(ai::Decision::parse(b"[ai pattern] [return] 2 [return] 3 [/ai pattern]")?.is_none());
    Ok(())
}

#[test]
/// 同级端点优先取上界，负差值向零截断，空资源占位与覆盖后的下标保持一致。
fn mob_fields() -> Result<()> {
    let doc = MonsterDocument::parse(b"[level] 3 3 [move speed] 10 20 [move speed] 30 40 [attack info] `a.atk` [attack info] `` `b.atk`")?;
    assert_eq!(doc.scaled("[move speed]", 2)?, 30);
    assert_eq!(doc.scaled("[move speed]", 3)?, 40);
    assert_eq!(doc.resource("monster/m.mob", "[attack info]", 0)?, None);
    assert_eq!(
        doc.resource("monster/m.mob", "[attack info]", 1)?
            .as_deref(),
        Some("monster/b.atk")
    );
    let doc = MonsterDocument::parse(
        b"[level] 2 5 [fire resistance] 20 9 [water resistance] -20 -9 [light resistance] 10 13",
    )?;
    assert_eq!(doc.elemental_resistances(3)?, [17, -17, 0, 11]);
    Ok(())
}

#[test]
/// 独立列表的闭合标签可紧接下一行，缺列不得从下一段借值。
fn mob_lists() -> Result<()> {
    let doc = MonsterDocument::parse(
        b"[item] 1 5 [/item] [item] 2 7 [/item]
        [independent drop] 0 1 2 3 4 5 6 7 8 9 1 [list] 3 2 4 3 [/list]
        5 10 11 12 13 1 2 3 4 1 0 [/independent drop]",
    )?;
    let drops = doc.drops()?;
    assert_eq!(drops.items.select(5), Some(2));
    assert_eq!(drops.items.select(12), None);
    assert_eq!(drops.independent.len(), 2);
    assert_eq!(drops.independent[1].item, 5);
    assert_eq!(
        drops.independent[0].choices.as_ref().unwrap().select(2),
        Some(4)
    );
    for bad in [
        "[independent drop] 1 2",
        "[independent drop] 0 1 2 3 4 5 6 7 8 9 1 [list] 1 2",
        "[independent drop] 0 1 2 3 4 5 6 7 8 9 1 [list] 1 0 [/list]",
    ] {
        assert!(MonsterDocument::parse(bad.as_bytes())?.drops().is_err());
    }
    Ok(())
}

/// 与 542830 指令样本共用边界。读取上次结果不得重新抽取或越过上界。
#[test]
fn mob_ai_random() -> Result<()> {
    let test = ai::Decision::parse(
        b"[ai pattern] [think] [void] `check random()` 70 100
        [true] [return] 1 [false] [return] 0 [/think] [/ai pattern]",
    )?
    .unwrap();
    let value = ai::Decision::parse(
        b"[ai pattern] [think] [void] `get random()` 10 100
        [think] [last result] `<=` 10 [true] [return] 1 [false] [return] 0
        [/think] [/think] [/ai pattern]",
    )?
    .unwrap();
    for (tree, roll, expected) in [
        (&test, 169, 1),
        (&test, 170, 0),
        (&value, 179, 0),
        (&value, 180, 1),
    ] {
        let mut source = Some(roll);
        assert_eq!(
            tree.run(
                ai::Context {
                    from: [0; 3],
                    to: [0; 3],
                    right: true,
                    hp: [1, 1],
                    state: 0,
                    target_state: 0,
                    level: 1,
                    random: 0,
                    command: -1
                },
                || source.take().unwrap(),
                |_| panic!(),
                |_| panic!()
            ),
            expected
        );
        assert!(source.is_none());
    }
    Ok(())
}

/// 分支顺序由标记指定，缺省一支保留 542550 的 -1。只有执行到范围计数才访问场景。
#[test]
fn mob_ai_conditions() -> Result<()> {
    let tree = ai::Decision::parse(
        b"[ai pattern] [think] [hp] `%<=` 70 [false] [return] 7 [true]
        [think] [void] `number of in attack area()` 20 0 4 6 -1 2 100
        [think] [last result] `>=` 1 [true] [return] 2 [/think] [/think] [/think] [/ai pattern]",
    )?
    .unwrap();
    let env = ai::Context {
        from: [50, 20, 0],
        to: [30, 16, 0],
        right: false,
        hp: [7, 10],
        level: 1,
        state: 0,
        target_state: 8,
        random: 0,
        command: -1,
    };
    for count in [0, 1] {
        let result = tree.run(
            env,
            || panic!(),
            |_| panic!(),
            |q| {
                let ai::Query::Count {
                    area,
                    team: -1,
                    kind: 2,
                    index: 100,
                } = q
                else {
                    panic!()
                };
                assert!(area.contains(env.from, env.to, false));
                assert!(!area.contains(env.from, env.to, true));
                count
            },
        );
        assert_eq!(result, if count == 0 { -1 } else { 2 });
    }
    assert_eq!(
        tree.run(
            ai::Context { hp: [8, 10], ..env },
            || panic!(),
            |_| panic!(),
            |_| panic!()
        ),
        7
    );
    Ok(())
}

/// 区段列数或嵌套参数损坏时提供错误，不让下一段的值补入。
#[test]
fn mob_nested_fields() -> Result<()> {
    use additional::Field;
    let doc=MonsterDocument::parse(b"[targeting bonus] 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 100 `[stand]` `[dash]` 20 `[hold]` 0 0
    [ready action] `[motion index]` 3 `[effect ani file & layer index]` 1 `x.ani` 9 [/ready action]
    [event super on scr] `[on hp]` 50 -1 1 2 `[half]` -1 -1 -1 -1 [/event super on scr]")?;
    let fields = doc.additional().collect::<Result<Vec<_>>>()?;
    let Field::Targeting(t) = &fields[0].1 else {
        panic!()
    };
    assert_eq!(t.states, ["[stand]", "[dash]"]);
    assert_eq!(t.statuses, ["[hold]"]);
    assert_eq!(t.trailing, ["0", "0"]);
    let Field::Ready(3, layers) = &fields[1].1 else {
        panic!()
    };
    assert_eq!(layers, &[("x.ani", 9)]);
    let Field::Super(rows) = &fields[3].1 else {
        panic!()
    };
    assert_eq!(rows[0].extra, ["2"]);
    assert_eq!(rows[0].kind, "[half]");
    for raw in [
        "[reflection object] 1",
        "[ready action] `[motion index]` 0 `[effect ani file & layer index]` 2 `a` 1",
        "[speech on situation] `[on appear]` 1",
    ] {
        assert!(
            MonsterDocument::parse(raw.as_bytes())?
                .additional()
                .next()
                .unwrap()
                .is_err()
        );
    }
    Ok(())
}
