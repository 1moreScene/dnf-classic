//! 只在一次角色装载事务中共享职业列表与 SKL。技能数值、指令和场景选择各由原消费者解释。
use anyhow::{Context, Result};
use dnf_pvf::{Archive, appearance::numbered_paths, skill::SkillDocument};
use std::collections::{BTreeMap, btree_map::Entry};

pub(crate) struct SkillDocuments<'a> {
    archive: &'a Archive,
    list: &'a str,
    paths: Option<BTreeMap<u32, String>>,
    documents: BTreeMap<i32, SkillDocument>,
}

impl<'a> SkillDocuments<'a> {
    /// 仅在存在新技能或新指令时读取职业表。重复详情通知不做归档访问。
    pub(crate) fn new(archive: &'a Archive, list: &'a str) -> Self {
        Self {
            archive,
            list,
            paths: None,
            documents: BTreeMap::new(),
        }
    }

    /// skilllist.lst 按 CHR 的职业编号选择职业表。
    pub(crate) fn list_path(archive: &Archive, job: u8) -> Result<String> {
        let lists = numbered_paths(&archive.read("skill/skilllist.lst")?)?;
        let list = lists.get(&u32::from(job)).context("unknown job")?;
        Ok(format!("skill/{list}"))
    }

    /// 完整装载和场景重读逐项释放原文，避免在角色中缓存整棵技能树。
    pub(crate) fn read(archive: &Archive, path: &str) -> Result<SkillDocument> {
        let path = format!("skill/{path}");
        SkillDocument::parse(&archive.read(&path)?).with_context(|| format!("load {path}"))
    }

    /// 4D5000 首次学习时，生成数据表和安装指令读取同一份原文。
    pub(crate) fn get(&mut self, index: i32) -> Result<&SkillDocument> {
        match self.documents.entry(index) {
            Entry::Occupied(entry) => Ok(entry.into_mut()),
            Entry::Vacant(entry) => {
                if self.paths.is_none() {
                    self.paths = Some(numbered_paths(&self.archive.read(self.list)?)?);
                }
                let path = self
                    .paths
                    .as_ref()
                    .and_then(|paths| paths.get(&(index as u32)))
                    .context("unknown learned skill")?;
                Ok(entry.insert(Self::read(self.archive, path)?))
            }
        }
    }
}
