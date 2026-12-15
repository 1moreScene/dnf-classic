//! EQU 的少量命名参数采用有序连续存储，保持原键、值、排序和重复键语义。
use serde::{Serialize, Serializer};
use std::fmt;

pub struct SortedMap<V>(Vec<(String, V)>);

impl<V> Default for SortedMap<V> {
    /// 空参数表不分配内存，也不要求参数值实现 Default。
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<V: fmt::Debug> fmt::Debug for SortedMap<V> {
    /// 调试输出仍采用按键排序的映射格式，便于完整目录逐字段核对。
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<V: Serialize> Serialize for SortedMap<V> {
    /// 继续导出原对象格式，不将内部数组布局泄漏到公共 JSON。
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.iter())
    }
}

impl<V> SortedMap<V> {
    /// 二分查询原始键，不改写大小写或内容。
    pub fn get(&self, key: &str) -> Option<&V> {
        self.0
            .binary_search_by(|(k, _)| k.as_str().cmp(key))
            .ok()
            .map(|i| &self.0[i].1)
    }
    /// 插入和覆盖行为与原 BTreeMap 一致，始终保持排序及键唯一。
    pub fn insert(&mut self, key: String, value: V) -> Option<V> {
        match self.0.binary_search_by(|(k, _)| k.cmp(&key)) {
            Ok(i) => Some(std::mem::replace(&mut self.0[i].1, value)),
            Err(i) => {
                self.0.insert(i, (key, value));
                None
            }
        }
    }
    /// 检查参数是否声明，不引入任何默认参数。
    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
    /// 以与原映射相同的键排序遍历参数。
    pub fn iter(&self) -> impl Iterator<Item = (&String, &V)> {
        self.0.iter().map(pair)
    }
    /// 完成解析后释放 Vec 预留容量，不删除任何键值。
    pub(super) fn compact(&mut self) {
        self.0.shrink_to_fit();
    }
    /// 遍历可变参数值，用于压缩嵌套容器的空余容量。
    pub(super) fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.0.iter_mut().map(|(_, v)| v)
    }
}

impl<V: Default> SortedMap<V> {
    /// 重复声明的图片参数仍追加到同一键的列表。
    pub(super) fn get_or_default(&mut self, key: String) -> &mut V {
        let index = match self.0.binary_search_by(|(k, _)| k.cmp(&key)) {
            Ok(i) => i,
            Err(i) => {
                self.0.insert(i, (key, V::default()));
                i
            }
        };
        &mut self.0[index].1
    }
}

/// 将连续存储中的一对值借用为映射迭代项。
fn pair<V>(value: &(String, V)) -> (&String, &V) {
    (&value.0, &value.1)
}

impl<'a, V> IntoIterator for &'a SortedMap<V> {
    type Item = (&'a String, &'a V);
    type IntoIter = std::iter::Map<
        std::slice::Iter<'a, (String, V)>,
        fn(&'a (String, V)) -> (&'a String, &'a V),
    >;
    /// 借用迭代保留键顺序，不复制参数或字符串。
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter().map(pair::<V>)
    }
}

#[cfg(test)]
mod tests {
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
}
