use super::*;

/// 分别统计主体、完整编译和回放入口，防止把回放忽略的行为算作完整支持。
#[test]
fn act_archive() -> Result<()> {
    use crate::action::{Motion, Program};
    use dnf_pvf::action::ActionDocument;
    let pvf = crate::test_archive()?;
    let mut counts = [[0usize; 4]; 2];
    let mut failures = Vec::new();
    let mut reasons = BTreeMap::new();
    for e in pvf.entries().iter().filter(|e| e.path.ends_with(".act")) {
        let row = &mut counts[usize::from(!e.path.starts_with("monster/"))];
        let raw = pvf.read_entry(e)?;
        let doc = crate::action::playback_document(&raw)?;
        row[0] += 1;
        match Motion::playback(&doc) {
            Ok(_) => row[1] += 1,
            Err(err) => failures.push(format!("{} {err}", e.path)),
        }
        row[2] += usize::from(Program::compile(&ActionDocument::parse(&raw)?).is_ok());
        match Program::compile_for_playback(&doc) {
            Ok(_) => row[3] += 1,
            Err(error) => {
                let message = error.to_string();
                let reason = message
                    .split_once(": ")
                    .map_or(message.as_str(), |(_, tail)| tail);
                *reasons.entry(reason.to_owned()).or_insert(0) += 1;
            }
        }
    }
    println!(
        "ACT total, motion, strict, playback {counts:?} errors {:?}",
        &failures[..failures.len().min(12)]
    );
    assert_eq!([counts[0][0], counts[1][0]], [4346, 3222]);
    assert!(failures.is_empty());
    assert!(reasons.is_empty(), "ACT playback diagnostics {reasons:?}");
    for row in counts {
        assert_eq!(row[0], row[1]);
        assert_eq!(row[3], row[0]);
    }
    Ok(())
}

/// 全归档检查实际引用的普通难度动作树，以及含攻击指令的怪物 ACT 及其 ATK 依赖。
#[test]
fn mob_action_archive() -> Result<()> {
    let pvf = crate::test_archive()?;
    let values = OperatingValues::load(&pvf)?;
    let mut coverage = [[[0; 3]; 4]; 4];
    let mut actions = 0;
    let mut missing = 0;
    let mut decisions = 0;
    let mut messages = [0usize; 2];
    let mut resets = 0;
    let mut changes = 0;
    for entry in pvf.entries() {
        let p = &entry.path;
        if p.ends_with(".mob") {
            let doc = Doc::parse(&pvf.read_entry(entry)?)?;
            let pattern = doc.pattern(p)?;
            for (difficulty, slots) in coverage.iter_mut().enumerate() {
                for (slot, file) in pattern
                    .scripts(difficulty as u8)?
                    .iter()
                    .take(4)
                    .enumerate()
                {
                    let Some(file) = file else { continue };
                    let missing_entry = pvf.find(file).is_err();
                    let compiled = Decision::load(&pvf, &values, p, file)?.is_some();
                    slots[slot][0] += 1;
                    slots[slot][1] += usize::from(missing_entry);
                    slots[slot][2] += usize::from(compiled);
                    if slot != 2 {
                        continue;
                    }
                    if difficulty == 0 {
                        actions += 1;
                        missing += usize::from(missing_entry);
                        decisions += usize::from(compiled);
                    }
                    let installed = Action::load(&pvf, &doc, p, difficulty as u8, &values)?;
                    if missing_entry {
                        assert!(
                            matches!(
                                installed.as_ref().map(|a| a.tree.as_ref()),
                                Some(Decision::Return(-1))
                            ),
                            "{file}"
                        );
                    } else if !compiled {
                        println!("unhandled {difficulty} {p} -> {file}");
                    } else {
                        assert!(installed.is_some(), "{file}");
                    }
                }
            }
        } else if p.starts_with("monster/") && p.ends_with(".act") {
            let raw = pvf.read_entry(entry)?;
            let doc = crate::action::playback_document(&raw)
                .with_context(|| p.clone())?;
            crate::action::FrameTriggers::read(&doc).with_context(|| p.clone())?;
            if doc
                .behaviors
                .iter()
                .flatten()
                .any(|r| r.tag == "[ETC_COMMAND]")
            {
                messages[0] += 1;
                messages[1] +=
                    usize::from(crate::action::Program::monster_messages(&doc).is_some());
            }
            let frames =
                crate::action::Program::frame_attacks(&doc).with_context(|| p.clone())?;
            resets += frames.resets.len();
            changes += frames.files.len();
            for name in frames.files.values() {
                let path = relative(p, name)?;
                AttackInfo::from_script(&pvf.read(&path)?).with_context(|| path)?;
            }
        }
    }
    println!(
        "MOB AI {decisions}/{actions}, missing {missing}, ACT resets {resets}, ATK changes {changes}"
    );
    println!("MOB slots {coverage:?}, ACT ETC_COMMAND {messages:?}");
    assert_eq!(coverage[0][2], [actions, missing, decisions]);
    assert_eq!(missing, 10);
    assert_eq!(messages[0], 40);
    assert_eq!(messages[1], 40);
    for slots in coverage {
        assert_eq!(slots[0], [440, 10, 430]);
        assert_eq!(slots[1], [440, 3, 437]);
        assert_eq!(slots[2], [440, 10, 430]);
        assert_eq!(slots[3], [440, 2, 438]);
    }
    assert_eq!(actions, 440);
    assert!(decisions == 430 && resets >= 467 && changes >= 19);
    Ok(())
}

/// 原始动作脚本的冷却、概率和计时均由实例处理，测试不依赖系统时钟。
#[test]
fn mob_ai_action() -> Result<()> {
    assert_eq!(attack_success(Some(Event::Attack(false))), 1.);
    assert_eq!(attack_success(None), -1.);
    assert_eq!(attack_success(Some(Event::Attack(true))), -1.);
    assert_eq!(attack_success(Some(Event::Hit(false))), -1.);
    let pvf = crate::test_archive()?;
    let path = "monster/newmonsters/aganzo/pubman/gang3.mob";
    let doc = Doc::parse(&pvf.read(path)?)?;
    let action = Action::load(&pvf, &doc, path, 0, &OperatingValues::load(&pvf)?)?
        .context("missing AI action")?;
    assert_eq!((action.term, action.probability), (500, 50));
    assert_eq!(
        action.tree.run(
            AiContext {
                from: [0; 3],
                to: [100, 0, 0],
                right: true,
                hp: [1, 1],
                state: 0,
                target_state: 0,
                level: 1,
                random: 0,
                command: -1
            },
            || panic!(),
            |_| false,
            |_| panic!()
        ),
        0
    );
    Ok(())
}

/// 逐一装载原档中写累计窗口的四个动作。LIMIT 1 不随动画回环重启。
#[test]
fn mob_damage_trigger_archive() -> Result<()> {
    use crate::action::{Event, FrameTriggers, TriggerAction, TriggerOverrides};
    let pvf = crate::test_archive()?;
    let mut facing = Doc::parse(b"[is direction to move] 0")?.facing()?;
    for (file, enter, frame, repeat) in [
        ("bwanga/action/move.act", None, Some(5000), Some(5000)),
        ("bwanga/action/move2.act", None, Some(5000), Some(5000)),
        (
            "bantu/_buffalomalaga/action/move.act",
            Some(2000),
            None,
            None,
        ),
        (
            "goblinkingdom/golgo/action/nochair_stay.act",
            None,
            Some(3000),
            None,
        ),
    ] {
        let path = format!("monster/newmonsters/{file}");
        let doc = crate::action::playback_document(&pvf.read(&path)?)?;
        let triggers = FrameTriggers::read(&doc)?;
        let mut flags = TriggerOverrides::default();
        let mut dispatch = |event, now, frame| {
            triggers.dispatch(
                &mut flags,
                &mut facing,
                TriggerAction::Move,
                event,
                frame,
                now,
                0,
                0.,
            )
        };
        assert_eq!(dispatch(Event::Enter, 0, 0), enter, "{file}");
        assert_eq!(dispatch(Event::Frame(0), 0, 0), frame, "{file}");
        // AE788A 同帧重复采样不能重置。观察到非零帧后再回零才是新一轮。
        assert_eq!(dispatch(Event::Frame(0), 100, 0), None, "{file}");
        dispatch(Event::Tick, 250, 1);
        assert_eq!(dispatch(Event::Frame(0), 500, 0), repeat, "{file}");
        assert_eq!(dispatch(Event::Enter, 1000, 0), enter, "{file}");
        assert_eq!(dispatch(Event::Frame(0), 1000, 0), frame, "{file}");
    }
    Ok(())
}

/// 同一 ACT 的两个实例分别持有开关。前一个实例关闭自身后，另一个仍可触发。
#[test]
fn mob_act_flags() -> Result<()> {
    use crate::action::{FrameTriggers, TriggerAction, TriggerOverrides};
    let pvf = crate::test_archive()?;
    let doc = crate::action::playback_document(
        &pvf.read("monster/newmonsters/snowman/frenken/action/howl.act")?,
    )?;
    let triggers = FrameTriggers::read(&doc)?;
    let action = TriggerAction::Attack(5);
    let mut facing = Doc::parse(b"[is direction to move] 0")?.facing()?;
    let mut first = TriggerOverrides::default();
    let second = TriggerOverrides::default();
    assert!(triggers.enabled(&first, action, 0));
    assert!(!triggers.enabled(&first, action, 1));
    triggers.enter(&mut first, &mut facing, action, 0);
    assert!(triggers.enabled(&first, action, 0));
    triggers.enter(&mut first, &mut facing, action, 1);
    assert!(!triggers.enabled(&first, action, 0));
    assert!(triggers.enabled(&second, action, 0));
    let doc = crate::action::playback_document(
        &pvf.read("monster/newmonsters/ranjerus/jeff/action/oder_comeon.act")?,
    )?;
    let triggers = FrameTriggers::read(&doc)?;
    assert!(facing.by_target);
    triggers.enter(&mut first, &mut facing, TriggerAction::Attack(0), 1);
    assert!(!facing.by_target);
    let mob = Doc::parse(&pvf.read("monster/newmonsters/slime/slime_firm/slime_firm.mob")?)?;
    let dur = mob.durability()?;
    assert_eq!(dur.initial(400), 5);
    assert_eq!(dur.hit(100), 1);
    Ok(())
}
