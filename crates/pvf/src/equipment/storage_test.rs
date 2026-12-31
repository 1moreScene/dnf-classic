use super::*;
use std::collections::BTreeMap;
/// 独立对照标准映射的插入、覆盖、查找、排序和调试输出语义。
#[test]
fn map_matches_standard_storage() {
    let mut expected = BTreeMap::new();
    let mut actual = SortedMap::default();
    for (key, value) in [("[z]", 3), ("[a]", 8), ("[m]", 1), ("[a]", 19), ("[Z]", 17)] {
        assert_eq!(
            actual.insert(key.into(), value),
            expected.insert(key.to_owned(), value)
        );
    }
    actual.compact();
    for key in ["[z]", "[a]", "[m]", "[Z]", "missing"] {
        assert_eq!(actual.get(key), expected.get(key));
    }
    assert_eq!(
        actual.iter().collect::<Vec<_>>(),
        expected.iter().collect::<Vec<_>>()
    );
    assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
}
