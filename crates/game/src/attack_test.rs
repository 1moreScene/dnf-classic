//! 元素判断使用当前攻击实例，不能改写模板或把未知编号认作第五种元素。
use super::AttackInfo;

/// 无属性按四项标志判断。用无属性编号占位也不算一种攻击属性。
#[test]
fn neutral_element_ignores_non_element_nodes() {
    let mut attack = AttackInfo::default();
    let none = AttackInfo::NO_ELEMENT;
    attack.elemental_properties.extend([-1, none, none + 1]);
    assert!(attack.isValidElement(none));
    assert!(!attack.isValidElement(-1));
    assert!(!attack.isValidElement(none + 1));
    for element in 0..none {
        attack.elemental_properties.insert(element);
        assert!(attack.isValidElement(element));
        assert!(!attack.isValidElement(none));
    }
}

/// 85852B 只覆盖本次攻击，后来的装备附加仍可并存。
#[test]
fn replace_only_the_current_attack() {
    let mut template = AttackInfo::default();
    template.elemental_properties.extend([0, 1]);
    let mut current = template.clone();
    current.setElement(2);
    assert_eq!(current.elemental_properties, [2].into());
    assert_eq!(template.elemental_properties, [0, 1].into());
    current.elemental_properties.insert(3);
    assert!(current.isValidElement(2) && current.isValidElement(3));
}

/// 944324 依次占用三个空槽，不覆盖原有附加参数，空槽号和查询号不能当作异常写入。
#[test]
fn active_status_slot_and_wire_limits() -> anyhow::Result<()> {
    use dnf_protocol::peer::{ActiveStatusPacket, AddAttackActiveStatusPacket};
    let mut attack = AttackInfo::default();
    assert_eq!(attack.active_status.each_ref().map(|s| s.status), [18; 3]);
    attack.active_status[1].duration = 77;
    for status in [18, 19, 255, 0, 17, 11, 3] {
        let request = AddAttackActiveStatusPacket {
            identity: [0, 1],
            status,
            probability: 3000,
            level: 2,
        };
        let wire = AddAttackActiveStatusPacket::decode_body(&request.encode_body());
        assert_eq!(wire.is_ok(), status < 18);
        assert_eq!(attack.add_active_status(request), matches!(status, 0 | 17 | 11));
        let packet = ActiveStatusPacket {
            target: [0, 1],
            status,
            level: 2,
            source: None,
            parent: None,
            duration: 2000,
            parameters: vec![],
        };
        if status < 18 {
            assert_eq!(ActiveStatusPacket::decode_body(&packet.message()?.body)?, packet);
        } else {
            assert!(packet.message().is_err());
        }
    }
    assert!(attack.first_empty_status().is_none());
    assert_eq!(attack.active_status.each_ref().map(|s| s.status), [0, 17, 11]);
    assert_eq!(attack.active_status[1].duration, 77);
    Ok(())
}
