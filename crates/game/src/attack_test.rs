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
