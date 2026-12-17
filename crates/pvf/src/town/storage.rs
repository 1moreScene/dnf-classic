//! MAP 的 NPC 实例经 npc.lst 定位个人金库脚本。
use super::*;

#[derive(Debug)]
pub struct StorageNpc {
    pub position: [i32; 3],
    pub normal: String,
    pub diamond: String,
}

impl StorageNpc {
    /// 按登记表匹配地图上的实例，必须有 [role] 中的个人金库声明。
    pub fn find(archive: &Archive, map: &Map) -> Result<Option<Self>> {
        if map.npcs.is_empty() {
            return Ok(None);
        }
        let paths = crate::appearance::numbered_paths(&archive.read("npc/npc.lst")?)?;
        for npc in &map.npcs {
            let Some(path) = paths.get(&(npc.id as u32)) else {
                continue;
            };
            let owner = format!("npc/{path}");
            let raw = archive.read(&owner)?;
            if !raw
                .windows(b"`[item storage]`".len())
                .any(|b| b == b"`[item storage]`")
            {
                continue;
            }
            return Self::parse(&raw, &owner, npc.position).map(Some);
        }
        Ok(None)
    }

    /// 8FA924 的角色 9。两个动画路径均相对 NPC 文件解析。
    fn parse(raw: &[u8], owner: &str, position: [i32; 3]) -> Result<Self> {
        let mut reader = Reader::new(raw)?;
        let (mut normal, mut diamond, mut storage) = (None, None, false);
        while reader.more() {
            match reader.tag()?.as_str() {
                "[name]" => {
                    reader.text()?;
                }
                "[look around]" => {
                    reader.integer()?;
                }
                "[field animation]" => normal = Some(resolve(owner, &reader.string()?)?),
                "[field name]" => diamond = Some(resolve(owner, &reader.string()?)?),
                "[role]" => {
                    while !reader.ended("[/role]")? {
                        let role = reader.string()?;
                        let value = reader.integer()?;
                        storage |= role == "[item storage]" && value == 0;
                    }
                }
                tag => bail!("unknown storage NPC tag {tag}"),
            }
        }
        ensure!(storage, "missing item storage role");
        Ok(Self {
            position,
            normal: normal.context("missing storage animation")?,
            diamond: diamond.context("missing diamond animation")?,
        })
    }
}
