/// 56450C 与 5647BD 复制两张上限表，适用性列不能替代上限。
#[test]
fn ai_second_type() {
    let mut l = SkillLearning { growtype_fitness: Some([1; 5]), ..Default::default() };
    assert!(!l.second_type());
    l.second_growtype_maximum_level = Some([[0,0],[0,0],[0,0],[0,0],[0,1]]);
    assert!(l.second_type());
    l.growtype_maximum_level = Some([-1,0,1,0,0]);
    assert!(!l.second_type());
}
