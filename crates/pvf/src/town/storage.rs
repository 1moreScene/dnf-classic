//! MAP 的 NPC 实例经 npc.lst 定位个人金库脚本。
use super::*;

#[derive(Debug)]
pub struct StorageNpc {
    pub position: [i32; 3],
    pub normal: String,
    pub diamond: String,
}

impl StorageNpc {
    /// 频道验证个人金库使用地点时同样按 NPC 登记表和角色取实例。
    pub fn find(archive: &Archive, map: &Map) -> Result<Option<Self>> {
        for row in &map.npcs {
            let npc = crate::npc::Npc::load(archive, row.id.try_into()?)?;
            if npc.role("[item storage]") == Some(0) {
                return Self::from_npc(npc, row.position).map(Some);
            }
        }
        Ok(None)
    }

    /// 8FA924 的角色 9。个人金库将 [field name] 用作钻石金库动画路径。
    pub fn from_npc(npc: crate::npc::Npc, position: [i32; 3]) -> Result<Self> {
        ensure!(
            npc.role("[item storage]") == Some(0),
            "missing item storage role"
        );
        let Some(crate::character::TextValue::Literal { text }) = npc.field_name else {
            bail!("missing diamond animation");
        };
        Ok(Self {
            position,
            normal: npc.animation,
            diamond: resolve(&npc.path, &text)?,
        })
    }
}
