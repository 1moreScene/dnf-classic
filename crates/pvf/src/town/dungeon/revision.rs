//! 495D1C → 587D80。地下城独立修正表按对象类别保留各等级的十三列倍率。
use super::{Archive, DungeonScript, Parameter, Reader};
use anyhow::{Context, Result, bail, ensure};

#[derive(Clone, Debug, Default)]
pub struct RevisionTable {
    pub character: Vec<[f32; 13]>,
    pub apc: Vec<[f32; 13]>,
    pub monster: Vec<[f32; 13]>,
}

impl RevisionTable {
    /// 587B10…587CAF。逐段读类别，再按 13 个 899610 读取结果分行。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(raw)?;
        let mut table = Self::default();
        while reader.more() {
            ensure!(
                reader.tag()? == "[Revision Table]",
                "invalid revision table"
            );
            let rows = match reader.string()?.as_str() {
                "character" => &mut table.character,
                "apc" => &mut table.apc,
                "monster" => &mut table.monster,
                other => bail!("unknown revision table category {other}"),
            };
            while !reader.ended("[/Revision Table]")? {
                rows.push(reader.floats()?);
            }
        }
        Ok(table)
    }
}

impl DungeonScript {
    /// 8AD906 的路径相对 PVF 根目录，587920 清除上次地下城的登记。
    pub(super) fn load_revision(&self, archive: &Archive) -> Result<Option<RevisionTable>> {
        let Some((_, Parameter::Text(path))) = self
            .parameters
            .iter()
            .rev()
            .find(|(tag, _)| tag == "[revision table]")
        else {
            return Ok(None);
        };
        let table = RevisionTable::parse(&archive.read(path)?).with_context(|| path.clone())?;
        ensure!(
            !table.character.is_empty(),
            "missing character revision rows"
        );
        Ok(Some(table))
    }

    /// 8ACB82 和 8ACEAF 分别读取势力战标志与类型。频道另按参战记录逐席验证资格。
    pub fn power_entry(&self) -> bool {
        let last = |key: &str| {
            self.parameters
                .iter()
                .rev()
                .find(|(tag, _)| tag == key)
                .map(|(_, value)| value)
        };
        matches!(last("[powerwar dungeon]"), Some(Parameter::Integer(flag)) if *flag != 0)
            && matches!(last("[dungeon type]"), Some(Parameter::Text(kind)) if kind == "power dungeon")
            && self.required_item.is_none()
            && self.tower_maps.is_empty()
            && last("[warroom map index]").is_none()
            && last("[join cost gold]").is_none()
            && self.pathgate_object.is_some()
            && self.cutscene_image.is_some()
            && self
                .mazes
                .iter()
                .any(|maze| maze.quest_connection.is_none())
    }
}
