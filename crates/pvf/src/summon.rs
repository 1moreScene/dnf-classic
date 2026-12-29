//! 召唤读取 MOB 与 AIC 的编号、待机动作和装备。未消费的原始声明按顺序保留。
use crate::{
    Archive,
    action::ActionDocument,
    appearance::numbered_paths,
    passive_object::{Declaration, declarations, relative},
};
use anyhow::{Context, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Monster,
    Apc,
}

#[derive(Debug)]
pub struct SummonDocument {
    pub path: String,
    pub fields: Vec<Declaration>,
    pub waiting: String,
    pub width: Option<[i32; 2]>,
    pub floating_height: Option<i32>,
    pub categories: Vec<String>,
    pub apc: Option<AiCharacter>,
}

#[derive(Debug)]
pub struct AiCharacter {
    pub job: u8,
    pub growth: u8,
    pub equipment: Vec<[i32; 3]>,
}

/// 514BB0、514DF0 先读取 MOB 对应动作；空路径才改取 ACT 的主 ANI。
fn monster_animation(archive: &Archive, path: &str, fields: &[Declaration], motion: &str, action: &str) -> Result<String> {
    let find = |tag: &str| fields.iter().find(|d| d.tag == tag);
    if let Some(d) = find(motion) && !d.first()?.is_empty() {
        return relative(path, d.first()?);
    }
    let act = relative(path, find(action).context("missing monster action")?.first()?)?;
    let doc = ActionDocument::parse(&archive.read(&act)?)?;
    relative(&act, doc.base_animation().context("missing monster base animation")?)
}

impl SummonDocument {
    /// 4B32CE 在城镇变身进入移动时加载，普通召唤无需提前加载移动资源。
    pub fn moving_animation(&self, archive: &Archive) -> Result<String> {
        monster_animation(archive, &self.path, &self.fields, "[move motion]", "[move action]")
    }

    /// 89EC81 的最低资料与 905446 的待机动作分别读取，ACT 的 ANI 仍相对 ACT 所在目录。
    pub fn load(archive: &Archive, kind: Kind, index: u32) -> Result<Self> {
        let root = match kind {
            Kind::Monster => "monster",
            Kind::Apc => "aicharacter",
        };
        let paths = numbered_paths(&archive.read(&format!("{root}/{root}.lst"))?)?;
        let path = format!(
            "{root}/{}",
            paths.get(&index).context("unregistered summon")?
        )
        .to_ascii_lowercase();
        let raw=archive.read(&path)?;
        let fields = declarations(&raw)?;
        let find = |tag: &str| fields.iter().find(|d| d.tag == tag);
        let categories = find("[category]")
            .map(|d| d.values.clone())
            .unwrap_or_default();
        let mut width = find("[width]").map(Declaration::numbers).transpose()?;
        let floating_height = find("[floating height]")
            .map(|d| d.integer(0))
            .transpose()?;
        let (waiting, apc) = match kind {
            Kind::Monster => {
                let waiting = monster_animation(archive, &path, &fields, "[waiting motion]", "[waiting action]")?;
                (waiting, None)
            }
            Kind::Apc => {
                let profile = crate::monster::ai::character::Character::parse(&path, &raw)?.profile;
                let job = profile.identity.job;
                let growth = profile.identity.growth;
                let equipment = profile.equipment;
                let (chr, doc) = crate::character::Document::for_job(archive, job)?;
                width = Some(doc.width);
                let motion = doc
                    .motion("[waiting motion]", None)?
                    .context("missing APC motion")?;
                (
                    crate::character::resolve_path(&chr, motion)?.context("empty APC motion")?,
                    Some(AiCharacter {
                        job,
                        growth,
                        equipment,
                    }),
                )
            }
        };
        Ok(Self {
            path,
            fields,
            waiting,
            width,
            floating_height,
            categories,
            apc,
        })
    }
}
