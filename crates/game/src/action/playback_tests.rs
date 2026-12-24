//! 逐条检查动作编译结果和分组边界，不能用全库零报错代替语义断言。
use super::*;

/// 两种模式独立切分同一份原文，严格模式必须保留诊断。
fn playback_only(text: &str) -> Result<Program> {
    let doc = crate::action::playback_document(text.as_bytes())?;
    assert!(Program::compile(&ActionDocument::parse(text.as_bytes())?).is_err());
    Program::compile_for_playback(&doc)
}

/// 原程序在未知槽、未知动作和混合大小写开关处结束本组，下一组仍可执行。
#[test]
fn playback_group_boundary() -> Result<()> {
    for invalid in [
        "[CHANGE ACTION FILE] [MOVEBACK] `MoveBack.act`",
        "[SET ACTION] [PATTERN] 0 [NOW]",
        "[TRIGGER] 3 [OFf]",
    ] {
        let p = playback_only(&format!(
            "[BEHAVIOR] [SET FRAME] 3 {invalid} [DESTROY] [/BEHAVIOR] [BEHAVIOR] [DESTROY] [/BEHAVIOR]"
        ))?;
        assert!(matches!(p.behaviors[0].as_slice(), [Command::Frame(3)]));
        assert!(matches!(p.behaviors[1].as_slice(), [Command::Destroy]));
    }
    let p = playback_only("[TRIGGER] [DO BEHAVIOR] 0 [/TRIGGER] [BEHAVIOR] [DESTROY] [/BEHAVIOR]")?;
    assert!(p.triggers[0].steps.is_empty());
    Ok(())
}

/// 两个已知分支都不提交指令。严格入口仍检查参数个数和数值类型。
#[test]
fn playback_discarded_records() -> Result<()> {
    let raw = b"[TRIGGER] [CHECK AREA] 100 0 0 0 [DO BEHAVIOR] [ME] 0 [/TRIGGER]
        [BEHAVIOR] [CHARACTER COOLTIME RESET] 0 [DESTROY] [/BEHAVIOR]";
    for p in [
        Program::compile(&ActionDocument::parse(raw)?)?,
        Program::compile_for_playback(&playback_document(raw)?)?,
    ] {
        assert!(matches!(
            p.triggers[0].steps.as_slice(),
            [Step::Behavior(Selector::Me, _)]
        ));
        assert!(matches!(p.behaviors[0].as_slice(), [Command::Destroy]));
    }
    for invalid in [
        "[TRIGGER] [CHECK AREA] 1 2 3 [/TRIGGER]",
        "[TRIGGER] [CHECK AREA] 1 2 3 4 5 [/TRIGGER]",
        "[BEHAVIOR] [CHARACTER COOLTIME RESET] [/BEHAVIOR]",
        "[BEHAVIOR] [CHARACTER COOLTIME RESET] 0 1 [/BEHAVIOR]",
    ] {
        assert!(Program::compile(&ActionDocument::parse(invalid.as_bytes())?).is_err());
    }
    Ok(())
}

/// 版本不识别的条件会截断本组，不能引入概率、时钟或跟踪开关。
#[test]
fn playback_foreign_tags() -> Result<()> {
    for tag in [
        "[CHECK TIME] 500",
        "[RANDOM CHECK] 5 100",
        "[ON END OF ANIMATION]",
    ] {
        let p = playback_only(&format!(
            "[TRIGGER] [FRAME] 1 1 {tag} [FRAME] 2 2 [/TRIGGER]"
        ))?;
        assert_eq!(p.triggers[0].frames, Some([1, 1]));
        assert!(p.triggers[0].steps.is_empty());
    }
    let p = playback_only("[BEHAVIOR] [SET USE HOMING] 1 [DESTROY] [/BEHAVIOR]")?;
    assert!(p.behaviors[0].is_empty());
    Ok(())
}

/// 子段读取到自己的结束符或文件尾，组结束后的指令从外层重新分派。
#[test]
fn playback_nested_boundaries() -> Result<()> {
    for prefix in [
        "[FALL] [MOTION] [DOWN]",
        "[SUMMON MONSTER] [INDEX] 61136 [LEVEL] 60 [POS] 0 0 0 [NO EFFECT] [/SUMMON MONSETER]",
        "[SET SPEED] [X AXIS] 1",
    ] {
        let raw = format!("[BEHAVIOR] {prefix} [/BEHAVIOR] [BEHAVIOR] [DESTROY] [/BEHAVIOR]");
        let p = playback_only(&raw)?;
        assert_eq!(p.behaviors.len(), 1);
        assert!(!p.destroys(0));
    }
    let p = playback_only(
        "[BEHAVIOR] [SET SAVED TARGET] 0 [MOVE TO TARGET] 500 [TRIGGER] 1 [ON] [/BEHAVIOR]
        [BEHAVIOR] [DESTROY] [/BEHAVIOR]",
    )?;
    assert_eq!(p.triggers.len(), 1);
    assert!(p.triggers[0].steps.is_empty());
    assert!(p.behaviors[0].is_empty() && p.destroys(1));
    let p = playback_only("[BEHAVIOR] [ADD CATEGORY] [FIXTURE] [DESTROY] [/BEHAVIOR]")?;
    assert!(matches!(
        p.behaviors[0].as_slice(),
        [Command::Category(0, true)]
    ));
    Ok(())
}

/// 阅读器按原列表边界恢复后续轴、检查和换招参数。空列表依然是错误。
#[test]
fn playback_parameter_boundaries() -> Result<()> {
    let p = playback_only(
        "[TRIGGER] [IS INDEX] 59001 [IS INDEX] [GET TARGET] 1 [LAST ATTACKSUCCESS] [LOW] [/TRIGGER]
        [BEHAVIOR] [SET SPEED] [X AXIS] [RANDOM SELECT] 50 -50 [RANDOM SELECT]
        [Y AXIS] [RANDOM SELECT] 30 -30 [RANDOM SELECT] [/SET SPEED]
        [SET ACTION] [ATTACK] 1 5 [NOW] [/BEHAVIOR]",
    )?;
    assert!(
        matches!(p.triggers[0].steps.as_slice(), [Step::Filter(selection::Check::Index(v)), Step::RequireCandidate] if v == &[59001])
    );
    assert!(matches!(p.behaviors[0].as_slice(), [
        Command::Speed([Some(Number::Choice(x)), Some(Number::Choice(y)), None], _),
        Command::AttackAction(Number::Fixed(1),false)
    ] if x == &[50,-50] && y == &[30,-30]));
    assert!(playback_only("[BEHAVIOR] [SET SPEED] [X AXIS] [RANDOM SELECT] [/RANDOM SELECT] [/SET SPEED] [/BEHAVIOR]").is_err());
    Ok(())
}

/// 波西克的第七组没有触发器引用，位置仍须保留，不能补造受击方向、硬直和动作下标。
#[test]
fn playback_damage_slot() -> Result<()> {
    let pvf = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for directory in ["captain_berhik", "captain_berhik_boss"] {
        let path = format!("monster/newmonsters/heaven/{directory}/action/grap.act");
        let p =
            Program::compile_for_playback(&crate::action::playback_document(&pvf.read(&path)?)?)?;
        assert!(matches!(p.behaviors[7].as_slice(), [Command::Knockback]));
        assert!(
            !p.triggers
                .iter()
                .flat_map(|t| &t.steps)
                .any(|s| matches!(s,Step::Behavior(_, v) if v.contains(&7)))
        );
    }
    Ok(())
}
