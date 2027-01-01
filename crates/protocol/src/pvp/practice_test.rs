use super::*;

/// 核对 53 的末位、原版标题类型和空口令段，普通 57 不得切进练习模式。
#[test]
fn practice_flag_is_only_available_on_create() -> Result<()> {
    let cmd = Command::Create {
        title: 0,
        name: "正在进行决斗练习".into(),
        map: 0,
        password: String::new(),
        practice: true,
    };
    let (op, body) = cmd.body()?;
    assert_eq!(op, 53);
    assert_eq!(&body[body.len() - 4..], &[0, 0, 0, 1]);
    let parsed = Command::parse(&Frame {
        kind: 1,
        opcode: op,
        body,
    })?;
    assert!(matches!(
        parsed,
        Command::Create {
            practice: true,
            map: 0,
            title: 0,
            ..
        }
    ));
    assert!(
        Command::parse(&Frame {
            kind: 1,
            opcode: 57,
            body: vec![PRACTICE]
        })
        .is_err()
    );
    Ok(())
}
