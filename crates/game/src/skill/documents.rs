//! 只在一次角色装载、说明页或频道请求中共享职业列表与 SKL。技能数值、指令和场景选择各由原消费者解释。
use anyhow::{Context, Result};
use dnf_pvf::{Archive, appearance::numbered_paths, skill::SkillDocument};
use std::borrow::Cow;
use std::collections::{BTreeMap, btree_map::Entry};

pub struct SkillDocuments<'a> {
    archive: &'a Archive,
    list: Cow<'a, str>,
    paths: Option<BTreeMap<u32, String>>,
    documents: BTreeMap<i32, SkillDocument>,
}

impl<'a> SkillDocuments<'a> {
    /// 仅在存在新技能或新指令时读取职业表。重复详情通知不做归档访问。
    pub(crate) fn new(archive: &'a Archive, list: &'a str) -> Self {
        Self {
            archive,
            list: Cow::Borrowed(list),
            paths: None,
            documents: BTreeMap::new(),
        }
    }

    /// 从职业编号取得原始职业表路径。可选说明引用找不到职业时不占行。
    fn registered_list(archive: &Archive, job: u32) -> Result<Option<String>> {
        let lists = numbered_paths(&archive.read("skill/skilllist.lst")?)?;
        Ok(lists.get(&job).map(|list| format!("skill/{list}")))
    }

    /// skilllist.lst 按 CHR 的职业编号选择职业表。
    pub(crate) fn list_path(archive: &Archive, job: u8) -> Result<String> {
        Self::registered_list(archive, job.into())?.context("unknown job")
    }

    /// 按本次请求的职业装载一次 LST。必需引用由调用方给出缺失时的处理。
    pub fn for_job(archive: &'a Archive, job: u32) -> Result<Option<Self>> {
        let Some(list) = Self::registered_list(archive, job)? else {
            return Ok(None);
        };
        let mut docs = Self {
            archive,
            list: Cow::Owned(list),
            paths: None,
            documents: BTreeMap::new(),
        };
        docs.paths()?;
        Ok(Some(docs))
    }

    /// 在技能表和指令都无需重读时，不触碰原归档。
    fn paths(&mut self) -> Result<&BTreeMap<u32, String>> {
        if self.paths.is_none() {
            self.paths = Some(numbered_paths(&self.archive.read(&self.list)?)?);
        }
        Ok(self.paths.as_ref().expect("skill paths initialized above"))
    }

    /// 物品说明只取名称，保留原文读取并允许未登记的引用。
    pub fn script(&mut self, index: u32) -> Result<Option<Vec<u8>>> {
        let archive = self.archive;
        self.paths()?
            .get(&index)
            .map(|path| archive.read(&format!("skill/{path}")))
            .transpose()
    }

    /// 完整装载和场景重读逐项释放原文，避免在角色中缓存整棵技能树。
    pub(crate) fn read(archive: &Archive, path: &str) -> Result<SkillDocument> {
        let path = format!("skill/{path}");
        SkillDocument::parse(&archive.read(&path)?).with_context(|| format!("load {path}"))
    }

    /// 4D5000 首次学习时，生成数据表和安装指令读取同一份原文。
    pub fn get(&mut self, index: i32) -> Result<&SkillDocument> {
        self.paths()?;
        match self.documents.entry(index) {
            Entry::Occupied(entry) => Ok(entry.into_mut()),
            Entry::Vacant(entry) => {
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
