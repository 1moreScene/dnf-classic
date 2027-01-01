//! 原 CStringManager::getStr 的编号词条所有者；容器表示适配 Rust，不声称复刻 C++ ABI。
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    ops::{Deref, DerefMut},
};

#[derive(Default)]
pub struct CStringManager {
    entries: BTreeMap<i32, String>,
    labels: BTreeMap<i32, String>,
}
impl From<BTreeMap<i32, String>> for CStringManager {
    /// 将已经校验的原编号表交给唯一所有者，本地语言覆盖仍写入同一表。
    fn from(entries: BTreeMap<i32, String>) -> Self {
        Self {
            entries,
            ..Self::default()
        }
    }
}
impl Deref for CStringManager {
    type Target = BTreeMap<i32, String>;
    /// 保留既有清单、加载器和只读遍历的容器访问，不复制另一份编号词条。
    fn deref(&self) -> &Self::Target {
        &self.entries
    }
}
impl DerefMut for CStringManager {
    /// 资源安装阶段原位覆盖中文词条，运行时消费者仍读取同一所有者。
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.entries
    }
}
impl CStringManager {
    /// 两份原版资源及项目覆盖表共用换行转义，保留文本内的空格和其余分隔符。
    fn decode(value: &str) -> String {
        value.replace("\\n", "\n").replace("\\r", "\r")
    }

    /// 原版编号表允许忽略非词条行，中文表中的同号正文替换原始正文。
    pub(crate) fn install_numbered(&mut self, text: &str) -> Result<()> {
        for line in text.lines() {
            if let Some((id, value)) = line.split_once('>')
                && !id.is_empty()
                && id.bytes().all(|b| b.is_ascii_digit())
            {
                self.entries.insert(id.parse()?, Self::decode(value));
            }
        }
        Ok(())
    }

    /// 没有原编号的图片译文按原图集和帧号取词，独立于原版编号空间。
    pub(crate) fn picture_entries(text: &str) -> Result<BTreeMap<String, String>> {
        let mut entries = BTreeMap::new();
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.trim_start();
            if line.is_empty() || line.starts_with("//") {
                continue;
            }
            let n = i + 1;
            let (key, value) = line
                .split_once('>')
                .with_context(|| format!("图片词条第 {n} 行缺少分隔符 >"))?;
            ensure!(
                !key.trim().is_empty() && !value.trim().is_empty(),
                "图片词条第 {n} 行为空"
            );
            ensure!(
                entries
                    .insert(key.to_owned(), Self::decode(value))
                    .is_none(),
                "图片词条重复 {key}"
            );
        }
        Ok(entries)
    }

    /// 项目覆盖表最后安装，先完整校验，防止拼错编号或重复声明时只生效一部分。
    pub(crate) fn install_overrides(&mut self, text: &str) -> Result<()> {
        let mut pending = Self::default();
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.trim_start();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let n = i + 1;
            let (key, value) = line
                .split_once('>')
                .with_context(|| format!("第 {n} 行缺少词条分隔符 >"))?;
            let (id, target) = match key.strip_suffix(".label") {
                Some(id) => (id, &mut pending.labels),
                None => (key, &mut pending.entries),
            };
            let id = id
                .parse::<i32>()
                .with_context(|| format!("第 {n} 行词条编号无效 {key}"))?;
            ensure!(self.entries.contains_key(&id), "第 {n} 行找不到原词条 {id}");
            ensure!(
                target.insert(id, Self::decode(value)).is_none(),
                "第 {n} 行词条重复 {key}"
            );
        }
        self.entries.extend(pending.entries);
        self.labels = pending.labels;
        Ok(())
    }

    /// 输入框的短标签按原编号单独读取，避免影响同号的错误提示和确认框。
    pub(crate) fn label(&self, index: i32) -> Result<&str> {
        match self.labels.get(&index) {
            Some(label) => Ok(label),
            None => self.getStr(index),
        }
    }

    /// B2EB90 的日志已确认 CStringManager::getStr 名称；缺失词条作为加载错误交回调用方。
    #[allow(non_snake_case)]
    pub fn getStr(&self, index: i32) -> Result<&str> {
        self.entries
            .get(&index)
            .map(String::as_str)
            .with_context(|| format!("CStringManager::getStr({index}) missing"))
    }
}
