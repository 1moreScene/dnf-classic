//! 校验 EQU、STK 的能力表及 ATK、EQU 共用的异常参数列。
use super::*;
use crate::attack::{AttackDocument, AttackValue};

/// EQU 常驻与普通能力表的同名分支、独有别名及未命中返回值均按原编号核对。
#[test]
fn change_status_script_tables() {
    for (key, ordinary, permanent) in [
        ("physical attack", 0, 0),
        ("equipment physical attack", 4, 4),
        ("jump power", 8, 4),
        ("all active status resistance", 50, 26),
        ("all activestatus resistance", 26, 50),
        ("hit recovery", 50, 30),
        ("extra speed rate", 30, 50),
        ("stuck resistance", 27, 27),
        ("stuck", 33, 33),
        ("light attack", 45, 50),
        ("mp max", 48, 48),
        ("", 50, 50),
    ] {
        for (fixed, expected) in [(false, ordinary), (true, permanent)] {
            let row = ChangeStatus::from_parts(key, fixed, true, -3.5);
            assert_eq!(
                (row.kind, row.percent, row.value),
                (expected, true, -3.5),
                "{key}"
            );
        }
    }
}

/// ATK 采用带括号的名称，EQU 用短名。weakness 不读持续时间且不占状态槽。
#[test]
fn active_status_parameters() -> Result<()> {
    for (name, values) in [
        ("freeze", vec![]),
        ("bleeding", vec![7]),
        ("blind", vec![7, 8]),
        ("burn", vec![7, 8, 9, 10]),
        ("weakness", vec![7]),
        ("none", vec![]),
        ("unknown", vec![]),
    ] {
        let args = values
            .iter()
            .map(i32::to_string)
            .collect::<Vec<_>>()
            .join(" ");
        let duration = if name == "weakness" { "" } else { "300" };
        let source = format!("[active status] `[{name}]` 50 9 {duration} {args}");
        let doc = AttackDocument::parse(source.as_bytes())?;
        let AttackValue::ActiveStatus(row) = &doc.declarations[0].value else {
            panic!("未读到 ATK 异常");
        };
        assert_eq!(row.status, format!("[{name}]"));
        assert_eq!(row.duration, (name != "weakness").then_some(300));
        assert_eq!(row.parameters, values);

        let source = format!("[active status] `{name}` 9 {args}");
        let doc = ItemFields::parse(source.as_bytes())?;
        let EquipmentEffect::ActiveStatus(key, level, parameters) =
            EquipmentEffect::read(&doc.0[0])?
        else {
            panic!("未读到 EQU 异常");
        };
        assert_eq!(key, name);
        assert_eq!(level, 9);
        assert_eq!(parameters, values);
    }
    Ok(())
}
