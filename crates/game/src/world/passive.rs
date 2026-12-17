//! 51C640、4FBA80 的角色与被动对象通行判定。物件的世界坐标独立于其渲染层和图像裁剪。
use super::{CNRDMap, CollisionFootprint};
use crate::passive_object::PassiveObject;
use anyhow::Result;
use dnf_pvf::{Archive, appearance::numbered_paths, passive_object::PassiveObjectDocument};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, btree_map::Entry};

/// 900794…900819 写入脚本 +18，4AC84F 将其装入对象 +524。
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PassType {
    PassAll = 0,
    PassOnlyFloatType = 1,
    DoNotPass = 2,
    PassOnlyRedTeam = 3,
    PassOnlyBlueTeam = 4,
}

impl PassType {
    /// 90DBB5 初值为 0，900813 未匹配的文本不改写默认值。
    pub fn from_script(value: Option<&str>) -> Self {
        match value {
            Some("[pass only float type]") => Self::PassOnlyFloatType,
            Some("[do not pass]") => Self::DoNotPass,
            Some("[pass only red team]") => Self::PassOnlyRedTeam,
            Some("[pass only blue team]") => Self::PassOnlyBlueTeam,
            _ => Self::PassAll,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct PassiveObjectCollision {
    pub footprint: CollisionFootprint,
    pub pass_type: PassType,
}

impl PassiveObjectCollision {
    /// 4AC159 初始化被动对象的队伍。只保留可能阻挡角色的实例，尺寸任一为零时 4FBA80 跳过。
    pub fn new(
        position: [i32; 3],
        width: Option<[i32; 2]>,
        declared: Option<&str>,
        team: Option<i32>,
    ) -> Option<Self> {
        let [width, depth] = width?;
        let pass_type = PassType::from_script(declared);
        if width == 0 || depth == 0 || pass_type == PassType::PassAll {
            return None;
        }
        Some(Self {
            footprint: CollisionFootprint {
                position,
                width,
                depth,
                team: team.unwrap_or(200),
                bounded_by_map: false,
            },
            pass_type,
        })
    }

    /// 场景渲染与独立建房使用同一个 OBJ 声明转换，不依赖基本动画是否存在。
    pub fn from_document(position: [i32; 3], doc: &PassiveObjectDocument) -> Option<Self> {
        Self::new(position, doc.width, doc.pass_type.as_deref(), doc.team)
    }

    /// 51FC50…520044 按登记表创建 MAP 中每一行的实例，重复编号只读一次声明，位置分开保存。
    pub fn load_area(archive: &Archive, rows: &[[i32; 4]]) -> Result<Vec<Self>> {
        if rows.is_empty() {
            return Ok(vec![]);
        }
        let paths = numbered_paths(&archive.read("passiveobject/passiveobject.lst")?)?;
        let mut declarations = BTreeMap::new();
        let mut objects = vec![];
        for &[index, x, y, z] in rows {
            let index = u32::try_from(index)?;
            let entry = declarations.entry(index);
            let doc = match entry {
                Entry::Occupied(row) => row.into_mut(),
                Entry::Vacant(row) => {
                    row.insert(PassiveObjectDocument::load_indexed(archive, index, &paths)?.1)
                }
            };
            if crate::passive_object::visibility::ObjectScene::default().admits(doc)
                && let Some(object) = Self::from_document([x, y, z], doc)
            {
                objects.push(object);
            }
        }
        Ok(objects)
    }

    /// 动作可改变实例的宽度、位置或 SET PASSTYPE，不能复用初始 OBJ 声明。
    pub fn from_instance(object: &PassiveObject) -> Option<Self> {
        if object.dead {
            return None;
        }
        Self::new(
            object.position(),
            object.width,
            object.pass_type.as_deref(),
            object.candidate().team,
        )
    }

    /// 4FBA80 的角色对物件分支。+210 读取浮空类型高度，+1D0 比较实际队伍。
    pub fn blocks_character(&self, actor: &CollisionFootprint, floating_height: i32) -> bool {
        if actor.width == 0
            || actor.depth == 0
            || self.footprint.width == 0
            || self.footprint.depth == 0
            || !actor.overlaps(&self.footprint)
        {
            return false;
        }
        match self.pass_type {
            PassType::PassAll => false,
            PassType::PassOnlyFloatType => floating_height <= 0,
            PassType::DoNotPass => true,
            PassType::PassOnlyRedTeam | PassType::PassOnlyBlueTeam => {
                actor.team != self.footprint.team
            }
        }
    }
}

impl CNRDMap {
    /// 4BF1CC → 4F81E0 先检查被动对象，通过后才查询 4905E0。出生和逐轴移动共用。
    pub fn can_place_character(
        &self,
        actor: &CollisionFootprint,
        floating_height: i32,
        active: &[PassiveObjectCollision],
    ) -> bool {
        if self
            .passive_objects
            .iter()
            .chain(active)
            .any(|object| object.blocks_character(actor, floating_height))
        {
            return false;
        }
        // 49086D 的 +214 与 4FBB96 的 +210 对普通角色同为 43E430，均读 +1F0。
        self.can_place_on_tiles(actor, floating_height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{jobs::player::PlayerCharacter, passive_object::ObjectDefinition};
    use dnf_pvf::KeyMaterial;
    use std::collections::BTreeSet;

    /// 同一真实 OBJ 经过动作实例创建、切换通行类型和销毁后，角色每帧使用最新的有效列表。
    #[test]
    fn active_passage() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &KeyMaterial::default(),
        )?;
        let map = CNRDMap {
            tiles: vec![vec![[0; 14]; 10]],
            extended_tiles: vec![],
            virtual_movable_area: vec![],
            passive_objects: vec![],
        };
        let mut player = PlayerCharacter::load_job(&pvf, 0, [180., 60., 0.], 0, 0, 1, 0)?;
        player.objects.create(
            ObjectDefinition::load(&pvf, 273)?.into(),
            [110., 60., 0.],
            true,
            0,
        )?;
        for (now, expected) in [(100, 171), (200, 160), (300, 171), (400, 160)] {
            if now == 200 {
                player.objects.instances[0].pass_type = Some("[pass all]".into());
            } else if now == 300 {
                player.objects.instances[0].pass_type = Some("[do not pass]".into());
            } else if now == 400 {
                player.objects.instances[0].destroy()?;
            }
            player.runtime.physics.axes[0].position = 180.;
            player.runtime.physics.axes[0].velocity = -200.;
            player.update(now, &BTreeSet::new(), Some(&map))?;
            assert_eq!(player.runtime.position()[0], expected, "time {now}");
        }
        Ok(())
    }
}
