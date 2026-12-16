//! 召唤读取 MOB 与 AIC 的编号、待机动作和装备。未消费的原始声明按顺序保留。
use crate::{
    Archive,
    action::ActionDocument,
    appearance::numbered_paths,
    passive_object::{Declaration, declarations, relative},
};
use anyhow::{Context, Result, ensure};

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

impl SummonDocument {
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
        let fields = declarations(&archive.read(&path)?)?;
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
                let waiting = if let Some(action) = find("[waiting action]") {
                    let act = relative(&path, action.first()?)?;
                    let doc = ActionDocument::parse(&archive.read(&act)?)?;
                    relative(
                        &act,
                        doc.base_animation()
                            .context("missing summon waiting animation")?,
                    )?
                } else {
                    relative(
                        &path,
                        find("[waiting motion]")
                            .context("missing summon waiting motion")?
                            .first()?,
                    )?
                };
                (waiting, None)
            }
            Kind::Apc => {
                let info = find("[minimum info]").context("missing APC identity")?;
                let job = info.integer(1)?.try_into()?;
                let growth = info.integer(2)?.try_into()?;
                let mut equipment = vec![];
                if let Some(items) = find("[equipment]") {
                    ensure!(items.values.len() % 3 == 0, "incomplete APC equipment");
                    for i in (0..items.values.len()).step_by(3) {
                        equipment.push([
                            items.integer(i)?,
                            items.integer(i + 1)?,
                            items.integer(i + 2)?,
                        ]);
                    }
                }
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
