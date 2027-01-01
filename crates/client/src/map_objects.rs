//! MAP 被动对象的场景外观入口；只创建经过同版本 EXE 核对的初始动画附件。
use crate::{
    assets::Assets,
    scene::{ControlId, Scene},
    town::MapScene,
};
use anyhow::{Context, Result, ensure};
use dnf_game::{
    passive_object::ObjectAction,
    passive_object::visibility::{
        FrameBounds, ObjectScene, Transparency, transparent_on_meet_player,
    },
    world::PassiveObjectCollision,
};
use dnf_pvf::passive_object::{PassiveObjectDocument, relative};
use dnf_pvf::town::{Layer, MapAnimation, ObjectVisuals, resolve};
use serde::Serialize;

#[cfg(test)]
mod removal_test;

/// 4911EC 的 MAP 平铺与 61D8C0 的 CNGravityChangeBack 共用 ANI 时钟和绘制器。
#[derive(Clone, Copy)]
pub(crate) enum BackgroundRepeat {
    Viewport(i32),
    GravityChangeBack { step: i32, limit: i32, height: i32 },
}

impl BackgroundRepeat {
    /// 610710 → 60F980 的完整编号表。相邻的固定障碍物不参与云层运动。
    fn gravity_change_back(id: u32) -> bool {
        matches!(id, 319..=323 | 326..=330 | 333..=337 | 702..=706 | 709..=713 | 716..=720)
    }

    /// 61D7C0 → 4A2510、BD2E80。先截断两个振幅端点，再对整数度数查单精度余弦。
    pub(crate) fn height(self, elapsed: u64, gravity: dnf_game::passive_object::MapGravity) -> Result<i32> {
        let Self::GravityChangeBack { height, .. } = self else {
            return Ok(0);
        };
        let elapsed = gravity.wave_time(elapsed);
        let lower = (f64::from(height) * f64::from(0.01f32)) as i32;
        let upper = (f64::from(height) * f64::from(0.08f32)) as i32;
        let phase = crate::animation::triangle_phase(elapsed, 20_000)?;
        let amplitude = dnf_game::random::interpolate_range(
            lower as f32, upper as f32, phase as i32, 20_000,
        ) as i32;
        let degrees = (elapsed % 5000) * 360 / 5000;
        let cosine = dnf_game::global::math::Cos(dnf_game::global::math::ToRadian(degrees as f64)) as f32;
        let wave = ((1. - f64::from(cosine)) * f64::from(amplitude) * 0.5) as i32;
        Ok(gravity.offset(height, wave))
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct MapObject {
    pub id: u32,
    #[serde(skip)]
    pub(crate) agit_open: bool,
    #[serde(skip)]
    pub(crate) last_scream: Option<i32>,
    pub path: String,
    pub position: [i32; 3],
    pub declaration: ObjectVisuals,
    pub animations: Vec<MapAnimation>,
    pub particles: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) collision: Option<PassiveObjectCollision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) visibility: Option<ObjectVisibility>,
    #[serde(skip)]
    pub(crate) observer_alpha: Option<i16>,
    #[serde(skip)]
    pub(crate) trap: bool,
    #[serde(skip)]
    pub(crate) team: i32,
    #[serde(skip)]
    pub(crate) map_row: Option<u16>,
    #[serde(skip)]
    pub(crate) damageable: bool,
    #[serde(skip)]
    pub(crate) initial_height: i32,
    #[serde(skip)]
    pub(crate) must_be_destroyed: bool,
}

/// 状态属于物件实例，不能随每帧重建的控件或共享的 ANI 资源重置。
#[derive(Clone, Debug, Serialize)]
pub(crate) struct ObjectVisibility {
    primary: usize,
    #[serde(flatten)]
    transparency: Transparency,
}
impl MapObject {
    /// 61D93B…61D9BE 的附层从一个步距开始，原位置已有主体和各 ETC 的第零列。
    pub(crate) fn background_repeat(&self, tile_count: usize) -> Option<BackgroundRepeat> {
        if !BackgroundRepeat::gravity_change_back(self.id) {
            return None;
        }
        let step = self.declaration.int_data[0];
        Some(BackgroundRepeat::GravityChangeBack {
            step,
            limit: tile_count as i32 * crate::town::TILE_WIDTH + 2 * step,
            height: self.declaration.int_data[1],
        })
    }

    /// 62F2F0 严格超过 OBJ 首项才重置计时。62F110 在控制权检查前播放场景声音。
    pub(crate) fn siroco_scream(&mut self, now: i32, cleared: bool) -> bool {
        let Some(&interval) = self.declaration.int_data.first() else { return false };
        let last = self.last_scream.get_or_insert(now);
        if now.wrapping_sub(*last) <= interval { return false; }
        *last = now;
        !cleared
    }

    /// 61DC80 只在公会基地状态改变时替换门扇，模式 0 的底图始终保留。
    pub(crate) fn sync_agit_gate(&mut self, open: bool) -> Result<()> {
        if self.id != 690 { return Ok(()); }
        let mode = if open { 2 } else { 1 };
        let visible = self.declaration.string_data.iter()
            .zip(self.declaration.int_data.as_chunks::<2>().0)
            .filter(|(_, row)| row[0] == 0 || row[0] == mode);
        if self.agit_open == open { return Ok(()); }
        self.animations = visible.map(|(motion,_)| Ok(MapAnimation {
            path: resolve(&self.path, motion)?,
            layer: self.declaration.layer,
            position: self.position,
        })).collect::<Result<_>>()?;
        self.agit_open = open;
        Ok(())
    }

    /// 按 MAP 登记的可受击对象和机关交给房间时钟，通道等额外附件没有原始行号。
    pub(crate) fn dynamic(&self) -> bool {
        self.map_row.is_some()
            && (self.trap || self.damageable || dnf_game::passive_object::breakable::gate_keeper(self.id))
    }
    /// 区域内全部对象共用一份 passiveobject.lst，地图中没有对象时无需解析。
    pub fn load_area(assets: &mut Assets, rows: &[[i32; 4]]) -> Result<Vec<Self>> {
        Self::load_in_scene(assets, rows, ObjectScene::default())
    }
    /// 4AC73C 在加载动画、攻击信息和通行属性前判定活动限制。
    pub(crate) fn load_in_scene(
        assets: &mut Assets,
        rows: &[[i32; 4]],
        scene: ObjectScene,
    ) -> Result<Vec<Self>> {
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let paths = dnf_pvf::appearance::numbered_paths(
            &assets.pvf.read("passiveobject/passiveobject.lst")?,
        )?;
        let mut objects = Vec::with_capacity(rows.len());
        for (ordinal, &row) in rows.iter().enumerate() {
            let id = row[0].try_into()?;
            let (path, doc) = PassiveObjectDocument::load_indexed(&assets.pvf, id, &paths)?;
            if !scene.admits(&doc) {
                continue;
            }
            // 610BA5…610BC7 对这两段编号均跳转至 6123D8，调用 5EEBB0。
            let mut object = if matches!(id, 0x169..=0x1f4 | 0x259..=0x278) {
                crate::dungeon::pathgate_object(
                    assets,
                    id,
                    path,
                    doc,
                    [row[1], row[2], row[3]],
                    None,
                )?
            } else {
                Self::create(assets, id, path, doc, row, scene)
                    .with_context(|| format!("map object {id}"))?
            };
            if dnf_game::passive_object::breakable::field_object(id)
                || dnf_game::passive_object::native_map_object(id) {
                object.trap = true;
            }
            object.map_row = Some(ordinal.try_into()?);
            objects.push(object);
        }
        Ok(objects)
    }
    /// 5EF130 → 622030 的粒子生成器、普通 OBJ 和 ACT 按对象声明初始化。
    pub(crate) fn create(
        assets: &mut Assets,
        id: u32,
        path: String,
        doc: PassiveObjectDocument,
        row: [i32; 4],
        scene: ObjectScene,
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
        let mut trap = doc.trap;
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
        } else if doc.basic_action.as_ref().is_some_and(|s| !s.is_empty())
            || doc.basic_motion.as_ref().is_some_and(|s| !s.is_empty())
        {
            let layers = ObjectAction::map_layers(&assets.pvf, &path, &doc)?;
            trap |= layers.attack_trigger || layers.external_behavior || layers.custom_summon
                || layers.character_creation || layers.observes_removal;
            primary = layers.primary;
            for path in layers.paths {
                animations.push(MapAnimation {
                    path,
                    layer,
                    position,
                });
            }
            // 612362 → 5EF900，CNBannerObject 在主体之后按通知 155 的层号挂数字。
            if id == 5108 && let Some(floor) = scene.tower_floor {
                attach_banner_digits(&mut animations, &path, &doc.motions, layer, position, floor)?;
            }
            // 61D850 依次装入第 1 至 N 层，4A8C30 对相同层号保留列的插入顺序。
            if BackgroundRepeat::gravity_change_back(id) {
                ensure!(
                    matches!(doc.int_data.as_slice(), [step, _, ..] if *step > 0),
                    "invalid CNGravityChangeBack parameters"
                );
                for motion in &doc.motions {
                    animations.push(MapAnimation {
                        path: relative(&path, motion)?,
                        layer,
                        position,
                    });
                }
            }
        } else if dnf_game::passive_object::breakable::breakable(id).is_none() {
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
        // 60C580 → 62D4B0 在 CNLightBulb 构造时载入，62D400 在入图登记时仅发射一次。
        if id == 1053 {
            particles.push(relative(&path, "Particle/Light.ptl")?);
        }
        // 4ACBBA、AE31C0 都取主体第零帧，经 AD61F0 读取裁剪上沿。
        let initial_height = if let Some(i) = primary.filter(|_| {
            dnf_game::passive_object::breakable::breakable(id).is_some()
                || doc.hp_max.is_some_and(|v| v > 0)
        }) {
            assets
                .animation(&animations[i].path)?
                .frames
                .first()
                .context("missing object frame")?
                .bounds(assets, 1.)?
                .top
        } else {
            0
        };
        let collision = PassiveObjectCollision::from_document(id, position, &doc);
        let must_be_destroyed = doc.must_be_destroyed();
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
            agit_open: false,
            last_scream: None,
            animations,
            particles,
            collision,
            observer_alpha: doc.observer_alpha,
            trap,
            team: doc.team.unwrap_or(200),
            map_row: None,
            initial_height,
            damageable: doc.hp_max.is_some_and(|max| max > 0)
                || dnf_game::passive_object::breakable::breakable(id).is_some(),
            must_be_destroyed,
            visibility: primary
                .filter(|_| transparent_on_meet_player(id, doc.transparent))
                .map(|primary| ObjectVisibility {
                    primary,
                    transparency: Default::default(),
                }),
        })
    }
}

/// 61BC00 从个位开始将 [etc motion] 通过 4A8C30 挂到同一对象，横坐标相对主体锚点。
fn attach_banner_digits(
    animations: &mut Vec<MapAnimation>,
    owner: &str,
    motions: &[String],
    layer: Layer,
    [x, y, z]: [i32; 3],
    mut floor: u16,
) -> Result<()> {
    let mut offset = match floor {
        1..=9 => 0,
        10..=99 => 12,
        100..=999 => 24,
        _ => return Ok(()),
    };
    while floor != 0 {
        let motion = motions.get(usize::from(floor % 10)).context("missing CNBannerObject digit")?;
        animations.push(MapAnimation {
            path: relative(owner, motion)?,
            layer,
            position: [x + offset, y, z],
        });
        floor /= 10;
        offset -= 24;
    }
    Ok(())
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
        // 61D8C0 每帧读取房间重力，同一层上的各列和所有附层共用本帧高度。
        scene.map_gravity = self.traps.as_ref().map(|t| t.world.map_gravity()).unwrap_or_default();
        // 观察者可以没有可见的本地角色。先对声明覆盖的整组 ANI 应用低字节。
        if self.object_scene.observer {
            let mut offset = self.map.animations.len();
            for object in &self.objects {
                let end = offset + object.animations.len();
                if let Some(alpha) = self.object_scene.observer_alpha(object.observer_alpha) {
                    for id in scene.map_animations[offset..end].iter().flatten() {
                        scene.states[id.index()].animation_alpha = Some(alpha);
                    }
                }
                offset = end;
            }
        }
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
            if self
                .object_scene
                .observer_alpha(object.observer_alpha)
                .is_some()
            {
                continue;
            }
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

/// 51FF4C 从 MAP 行识别机关。实例和颗粒随房间一起释放，不带入下一张图。
#[derive(Default)]
pub(crate) struct MapTraps {
    /// 回访只发 29 的公共头，未挑战的特殊物件仍保留之前的预留行。
    pub hell_waves: dnf_game::dungeon::battle::HellWaves,
    pub bound:bool,
    pub dungeon_index: Option<u16>,
    pub minimum_required_level: Option<i32>,
    pub basis_level: Option<i32>,
    pub reference_hp: i32,
    pub contents: std::collections::BTreeMap<u16,dnf_game::dungeon::buildings::Contents>,
    pub world: dnf_game::passive_object::ObjectWorld,
    pub particles: dnf_game::particle_scene::ParticleScene,
    static_collisions: Option<usize>,
    pub field_movement: bool,
    pub egg_fields:
        std::collections::BTreeMap<u16, dnf_game::passive_object::breakable::FieldContact>,
    pub has_eggs: bool,
}

impl MapScene {
    /// 首份活动对象表建立后启动机关。更新通行表时去掉已经回收的机关。
    pub(crate) fn advance_traps(
        &mut self,
        pvf: &dnf_pvf::Archive,
        now: i32,
        scene: std::sync::Arc<[dnf_game::action::Candidate]>,
        remote: bool,
        controller: Option<(u8, &mut dnf_game::passive_object::ObjectWorld)>,
    ) -> Result<()> {
        use dnf_game::passive_object::ObjectDefinition;
        let Some(traps) = &mut self.traps else {
            return Ok(());
        };
        traps.world.install_map_control(scene, remote);
        if traps.static_collisions.is_none() {
            let mut definitions = std::collections::BTreeMap::new();
            for o in self.objects.iter().filter(|o| o.dynamic()) {
                let row = o.map_row.context("missing MAP object ordinal")?;
                // 493BFA 的特殊行回退和 51FC50 的普通行即使编号相同，也不能共享状态基数。
                let special = usize::from(row) >= self.map.passive_objects.len();
                let d = match definitions.entry((o.id, special)) {
                    std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::btree_map::Entry::Vacant(e) => {
                        e.insert(std::sync::Arc::new(ObjectDefinition::load_map(pvf, o.id, special)?))
                    }
                };
                traps.field_movement |= dnf_game::passive_object::breakable::movement_field(o.id);
                traps.has_eggs |= dnf_game::passive_object::breakable::breakable(o.id)
                    == Some(dnf_game::passive_object::breakable::Breakable::StarfishEgg);
                traps.world.create_stationary(
                    d.clone(),
                    o.position,
                    true,
                    if d.uses_dungeon_level() {
                        (if d.uses_basis_level() {
                            traps.basis_level
                        } else {
                            traps.minimum_required_level
                        })
                        .context("missing dungeon level for MAP object")?
                    } else {
                        0
                    },
                    now,
                    (dnf_protocol::peer::MAP_OBJECT_NETWORK, Some(row)),
                )?;
                let instance = traps
                    .world
                    .instances
                    .last_mut()
                    .context("missing MAP instance")?;
                instance.bind_map_geometry(o.initial_height, traps.contents.get(&row));
                instance.bind_map_dungeon(traps.dungeon_index);
                instance.bind_seal(traps.reference_hp)?;
                if let Some(binding) = traps.contents.get_mut(&row) {
                    binding.height = o.initial_height;
                    if let Some((index, level)) = binding.trap {
                        instance.bind_trap(pvf, index, level)?;
                    }
                }
            }
            self.objects.retain(|o| !o.dynamic());
            // 稳定的地图物件只登记一次，后续只替换末尾的动态足迹。
            self.collision_map.passive_objects.clear();
            self.collision_map
                .passive_objects
                .extend(self.objects.iter().filter_map(|o| o.collision.clone()));
            traps.static_collisions = Some(self.collision_map.passive_objects.len());
        }
        traps
            .world
            .advance_on_map(now, [0; 3], true, Some(&self.collision_map))?;
        if let Some((seat, actor)) = controller {
            traps.world.update_devices(pvf, seat, actor, now)?;
            traps.world.route_map_children(seat, actor);
        }
        traps.particles.advance(pvf, &mut traps.world, now)?;
        self.refresh_map_collision();
        Ok(())
    }
    /// 破坏及折返时立即重建动态足迹，避免客户端继续被已移除的木桶阻挡。
    pub(crate) fn refresh_map_collision(&mut self) {
        let Some(traps) = &self.traps else { return };
        if let Some(count) = traps.static_collisions {
            self.collision_map.passive_objects.truncate(count);
        } else {
            return;
        }
        self.collision_map.passive_objects.extend(
            traps
                .world
                .instances
                .iter()
                .filter_map(PassiveObjectCollision::from_instance),
        );
    }
}
