//! MAP 被动对象的场景外观入口；只创建经过同版本 EXE 核对的初始动画附件。
use crate::assets::Assets;
use anyhow::{Context, Result, ensure};
use dnf_pvf::town::{MapAnimation, ObjectVisuals, resolve};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct MapObject {
    pub id: u32,
    pub path: String,
    pub position: [i32; 3],
    pub declaration: ObjectVisuals,
    pub animations: Vec<MapAnimation>,
}
impl MapObject {
    /// 由官方编号清单定位 OBJ，再进入实际对象类型的外观初始化，不按场景文件名特判。
    pub fn load(assets: &mut Assets, row: [i32; 4]) -> Result<Self> {
        let id = row[0].try_into()?;
        // 610710 的 case 0x2B2 进入 610580（CNGuildAgitEntrance）。其余对象须先调研。
        ensure!(id == 690, "unsupported scene passive object {id}");
        let listing = dnf_pvf::appearance::numbered_paths(
            &assets.pvf.read("passiveobject/passiveobject.lst")?,
        )?;
        let path = format!(
            "passiveobject/{}",
            listing.get(&id).context("passive object id missing")?
        );
        let declaration = ObjectVisuals::parse(&assets.pvf.read(&path)?)?;
        ensure!(
            declaration.basic_motion.is_none(),
            "guild entrance basic motion consumer differs"
        );
        ensure!(
            declaration.int_data.len() == declaration.string_data.len() * 2,
            "incomplete guild entrance animation parameters"
        );
        let position = [row[1], row[2], row[3]];
        let mut animations = Vec::new();
        // 61DB00 初始关闭；61DCD0 将模式 0/1 的动画附到公共对象，模式 2 等待公会开门状态。
        for (motion, parameters) in declaration
            .string_data
            .iter()
            .zip(declaration.int_data.as_chunks::<2>().0)
        {
            ensure!(
                (0..=2).contains(&parameters[0]),
                "unknown guild entrance attachment mode"
            );
            // 当前来源路径不含变化占位符，第二参数仍完整保留，不能当作 ANI 帧号。
            ensure!(
                !motion.contains('%'),
                "guild entrance path variation is not implemented"
            );
            if parameters[0] <= 1 {
                animations.push(MapAnimation {
                    path: resolve(&path, motion)?,
                    layer: declaration.layer,
                    position,
                });
            }
        }
        Ok(Self {
            id,
            path,
            position,
            declaration,
            animations,
        })
    }
}
