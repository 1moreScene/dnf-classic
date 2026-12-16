//! MAP 被动对象的场景外观入口；只创建经过同版本 EXE 核对的初始动画附件。
use crate::{
    assets::Assets,
    scene::{ControlId, Scene},
    town::MapScene,
};
use anyhow::{Context, Result, ensure};
use dnf_game::{
    action::Motion,
    passive_object::visibility::{FrameBounds, Transparency, transparent_on_meet_player},
    world::PassiveObjectCollision,
};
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) collision: Option<PassiveObjectCollision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) visibility: Option<ObjectVisibility>,
}

/// 状态属于物件实例，不能随每帧重建的控件或共享的 ANI 资源重置。
#[derive(Clone, Debug, Serialize)]
pub(crate) struct ObjectVisibility {
    primary: usize,
    #[serde(flatten)]
    transparency: Transparency,
}
impl MapObject {
    /// 区域内全部对象共用一份 passiveobject.lst，地图中没有对象时无需解析。
    pub fn load_area(assets: &mut Assets, rows: &[[i32; 4]]) -> Result<Vec<Self>> {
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
                // 610BA5…610BC7 对这两段编号均跳转至 6123D8，调用 5EEBB0。
                if matches!(id, 0x169..=0x1f4 | 0x259..=0x278) {
                    return crate::dungeon::pathgate_object(
                        assets,
                        id,
                        path,
                        doc,
                        [row[1], row[2], row[3]],
                        None,
                    );
                }
                Self::create(assets, id, path, doc, row).with_context(|| format!("map object {id}"))
            })
            .collect()
    }
    /// 5EF130 → 622030 的粒子生成器、普通 OBJ 和 ACT 按对象声明初始化。
    pub(crate) fn create(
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
        let mut primary = None;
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
            primary = Some(0);
            animations.push(MapAnimation {
                path: relative(&path, motion)?,
                layer,
                position,
            });
        } else if let Some(action) = &doc.basic_action {
            let act = relative(&path, action)?;
            let motion = ActionDocument::parse(&assets.pvf.read(&act)?)?;
            let program = Motion::parse(&motion)?;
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
            // 主体先入列，稳定排序保证它在零层的所有附加动画之前。
            primary = Some(attachments.partition_point(|(layer, _)| *layer < 0));
            for (_, path) in attachments {
                animations.push(MapAnimation {
                    path,
                    layer,
                    position,
                });
            }
        } else {
            ensure!(
                // 仅有整数参数的对象不声明初始图像。保留其参数，不生成替代动画。
                !doc.string_data.is_empty() || !doc.int_data.is_empty(),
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
        let collision = PassiveObjectCollision::from_document(position, &doc);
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
            collision,
            visibility: primary
                .filter(|_| transparent_on_meet_player(id, doc.transparent))
                .map(|primary| ObjectVisibility {
                    primary,
                    transparency: Default::default(),
                }),
        })
    }
}

/// 角色生成的对象拥有独立操作编号，主体和附加层在当前场景连续安装。
pub(crate) struct ActorObjectView {
    pub primary: ControlId,
    pub layers: std::ops::Range<usize>,
    pub position: [i32; 3],
}

/// 4A6B90 只取当前主体帧，动画缺失时不以其他控件的画面代替。
fn bounds(scene: &Scene, assets: &mut Assets, id: ControlId) -> Result<FrameBounds> {
    let player = scene.players[id.index()]
        .as_ref()
        .context("missing map body animation")?;
    player.visual().bounds(assets, player.visual_scale)
}

impl MapScene {
    /// 4AB81A 先统计同屏本地玩家和全部物件的相交数，再由各物件将同一次统计用于颜色更新。
    pub(crate) fn update_object_alpha(
        &mut self,
        scene: &mut Scene,
        assets: &mut Assets,
    ) -> Result<()> {
        let Some((body, position)) = scene.local_body else {
            return Ok(());
        };
        self.actor_visibility
            .retain(|key, _| scene.actor_objects.contains_key(key));
        if scene.actor_objects.is_empty() && !self.objects.iter().any(|o| o.visibility.is_some()) {
            return Ok(());
        }
        let player = bounds(scene, assets, body)?;
        let now = scene.elapsed_ms as u32;
        let mut count = 0;
        // 动作生成的物件和地图声明物件共享本地玩家及同一次相交计数。
        for (&key, view) in &scene.actor_objects {
            let overlap =
                bounds(scene, assets, view.primary)?.meets(view.position, player, position);
            self.actor_visibility
                .entry(key)
                .or_default()
                .observe(now, overlap);
            count += u32::from(overlap);
        }
        let mut offset = self.map.animations.len();
        let mut pending = Vec::new();
        for object in &mut self.objects {
            let range = offset..offset + object.animations.len();
            offset = range.end;
            let Some(visibility) = &mut object.visibility else {
                continue;
            };
            let primary = scene.map_animations[range.start + visibility.primary]
                .context("missing primary map animation")?;
            let overlap = bounds(scene, assets, primary)?.meets(object.position, player, position);
            count += u32::from(overlap);
            visibility.transparency.observe(now, overlap);
            pending.push((range, &mut visibility.transparency));
        }
        for (key, state) in &mut self.actor_visibility {
            let alpha = state.advance(now, count);
            for id in scene.actor_objects[key].layers.clone() {
                scene.states[id].animation_alpha = Some(alpha);
            }
        }
        for (range, state) in pending {
            let alpha = state.advance(now, count);
            // AD79D0 对同一实例的附加动画递归应用颜色掩码，保留原 RGB。
            for id in &scene.map_animations[range] {
                let id = id.context("missing map object animation")?;
                scene.states[id.index()].animation_alpha = Some(alpha);
            }
        }
        Ok(())
    }
}
