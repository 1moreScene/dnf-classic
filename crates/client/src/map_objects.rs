//! MAP 被动对象的场景外观入口；只创建经过同版本 EXE 核对的初始动画附件。
use crate::assets::Assets;
use anyhow::{Context, Result, ensure};
use dnf_game::action::Program;
use dnf_pvf::town::{Layer, MapAnimation, ObjectVisuals, resolve};
use dnf_pvf::{
    action::ActionDocument,
    passive_object::{PassiveObjectDocument, relative},
};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct MapObject {
    pub id: u32,
    pub path: String,
    pub position: [i32; 3],
    pub declaration: ObjectVisuals,
    pub animations: Vec<MapAnimation>,
    pub particles: Vec<String>,
}
impl MapObject {
    /// 区域内全部对象共用一份 passiveobject.lst，地图中没有对象时无需解析。
    pub fn load_area(assets: &Assets, rows: &[[i32; 4]]) -> Result<Vec<Self>> {
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let paths = dnf_pvf::appearance::numbered_paths(
            &assets.pvf.read("passiveobject/passiveobject.lst")?,
        )?;
        rows.iter()
            .map(|&row| {
                let id = row[0].try_into()?;
                let (path, doc) = PassiveObjectDocument::load_indexed(&assets.pvf, id, &paths)?;
                Self::create(assets, id, path, doc, row)
            })
            .collect()
    }
    /// 5EF130 → 622030 的粒子生成器、普通 OBJ 和 ACT 按对象声明初始化。
    fn create(
        assets: &Assets,
        id: u32,
        path: String,
        doc: PassiveObjectDocument,
        row: [i32; 4],
    ) -> Result<Self> {
        let position = [row[1], row[2], row[3]];
        let layer = doc
            .layer
            .as_deref()
            .map(Layer::parse)
            .transpose()?
            .unwrap_or(Layer::Normal);
        let mut animations = Vec::new();
        let mut particles = Vec::new();
        // 610710 case 0x2B2 调用 610580，CNGuildAgitEntrance 具有独立的模式表。
        if id == 690 {
            ensure!(
                doc.basic_motion.is_none(),
                "guild entrance basic motion consumer differs"
            );
            ensure!(
                doc.int_data.len() == doc.string_data.len() * 2,
                "incomplete guild entrance animation parameters"
            );

            // 61DB00 初始关闭；61DCD0 将模式 0/1 的动画附到公共对象，模式 2 等待公会开门状态。
            for (motion, parameters) in doc.string_data.iter().zip(doc.int_data.as_chunks::<2>().0)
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
                        layer,
                        position,
                    });
                }
            }
        } else if let Some(motion) = &doc.basic_motion {
            animations.push(MapAnimation {
                path: relative(&path, motion)?,
                layer,
                position,
            });
        } else if let Some(action) = &doc.basic_action {
            let act = relative(&path, action)?;
            let motion = ActionDocument::parse(&assets.pvf.read(&act)?)?;
            let program = Program::compile(&motion)?;
            let base = motion
                .base_animation()
                .context("missing scene ACT animation")?;
            let mut attachments = vec![(0, relative(&act, base)?)];
            for sub in program.sub {
                ensure!(
                    sub.frame == 0,
                    "delayed map attachment requires ACT playback"
                );
                attachments.push((sub.layer, relative(&act, &sub.path)?));
            }
            attachments.sort_by_key(|a| a.0);
            for (_, path) in attachments {
                animations.push(MapAnimation {
                    path,
                    layer,
                    position,
                });
            }
        } else {
            ensure!(
                !doc.string_data.is_empty(),
                "scene object without visual declaration"
            );
            for p in &doc.string_data {
                ensure!(
                    p.to_ascii_lowercase().ends_with(".ptl"),
                    "unknown map object attachment"
                );
                particles.push(relative(&path, p)?);
            }
        }
        let declaration = ObjectVisuals {
            layer,
            basic_motion: doc.basic_motion,
            string_data: doc.string_data,
            int_data: doc.int_data,
            name: doc.name,
        };
        Ok(Self {
            id,
            path,
            position,
            declaration,
            animations,
            particles,
        })
    }
}
