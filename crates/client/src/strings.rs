//! 原 CStringManager::getStr 的编号词条所有者；容器表示适配 Rust，不声称复刻 C++ ABI。
use anyhow::{Context, Result};
use std::{
    collections::BTreeMap,
    ops::{Deref, DerefMut},
};

pub struct CStringManager(BTreeMap<i32, String>);
impl From<BTreeMap<i32, String>> for CStringManager {
    /// 将已经校验的原编号表交给唯一所有者，本地语言覆盖仍写入同一表。
    fn from(entries: BTreeMap<i32, String>) -> Self {
        Self(entries)
    }
}
impl Deref for CStringManager {
    type Target = BTreeMap<i32, String>;
    /// 保留既有清单、加载器和只读遍历的容器访问，不复制另一份编号词条。
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl DerefMut for CStringManager {
    /// 资源安装阶段原位覆盖中文词条，运行时消费者仍读取同一所有者。
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
impl CStringManager {
    /// B2EB90 的日志已确认 CStringManager::getStr 名称；缺失词条作为加载错误交回调用方。
    #[allow(non_snake_case)]
    pub fn getStr(&self, index: i32) -> Result<&str> {
        self.0
            .get(&index)
            .map(String::as_str)
            .with_context(|| format!("CStringManager::getStr({index}) missing"))
    }
}
