impl std::ops::Index<&i32> for LinkedChanges {
    type Output = Vec<ChangeStatus>;
    /// 与已有按技能号断言共用按身份查找的入口。
    fn index(&self, key: &i32) -> &Self::Output {
        self.get(key).expect("缺少对应的技能附加")
    }
}

impl LinkedChanges {
    /// 回归按缓存身份检查实际挂接的行，不假设其当前顺序。
    pub(crate) fn get(&self, key: &i32) -> Option<&Vec<ChangeStatus>> {
        self.0.iter().find(|v| v.key == *key).map(|v| &v.changes)
    }

    /// 回归区分未挂接与已挂接但没有能力行。
    pub(crate) fn contains_key(&self, key: &i32) -> bool {
        self.get(key).is_some()
    }
}
