/// 鬼剑士重甲优先取狂战士专精，未学习时仍走原重甲分支。
#[test]
fn berserker_armor() {
    assert_eq!(select_armor(0, 3, |id| id == 56 || id == 173), Some((56, true)));
    assert_eq!(select_armor(0, 3, |id| id == 173), Some((173, true)));
    assert_eq!(select_armor(0, 3, |_| false), Some((173, false)));
}

/// 4E24F0 同时赠送的两项布甲技能按职业候选顺序生效，皮甲仍独立读取。
#[test]
fn mechanic_cloth_and_leather(){
    for job in [2,5] {
        assert_eq!(select_armor(job,0,|i|matches!(i,91|187)),Some((91,true)));
        assert_eq!(select_armor(job,0,|i|i==187),Some((187,true)));
        assert_eq!(select_armor(job,1,|i|i==185),Some((185,true)));
    }
}
