//! 4A8C30 的附加动画按命中顺序绘制。同一批的同路径 ANI 共用时钟、插值和解码后的帧。
use crate::global::draw::{releaseClip, setClip};
use dnf_game::global::animation::{CreateAnimation, IsEnd, ProcAnimation};
#[cfg(test)]
#[path = "hit_layers/hit_layers_test.rs"]
pub(crate) mod tests;

use crate::{
    animation::Player,
    assets::{Assets, Sprite},
    canvas::{Canvas, HitRaster, SpriteStyle},
    scene::Scene,
    town::MapScene,
};
use anyhow::Result;
use dnf_game::{animation::CNRDAnimation, combat::hit_effect::HitEffect};
use dnf_pvf::town::Layer;
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct HitLayers {
    batches: Vec<Batch>,
    mounted: bool,
    stuck_mounted: bool,
}

#[derive(Default)]
struct Batch {
    tracks: Vec<Track>,
    placements: Vec<Placement>,
}
struct Track {
    uses: usize,
    visual: Option<Arc<LayerFrame>>,
    path: &'static str,
    clock: CNRDAnimation,
    player: Player,
}
struct Placement {
    position: [i32; 3],
    mirrored: bool,
    track: usize,
}

/// 一个场景可多次重绘，保存当前帧的不可变快照，不持有战斗对象。
pub(crate) struct HitDraw {
    pub before: usize,
    pub offset: [i32; 2],
    frames: Vec<Option<Arc<LayerFrame>>>,
    positions: Vec<(usize, [i32; 2], bool)>,
}
struct LayerFrame {
    index: usize,
    raster: Option<std::sync::OnceLock<Option<Arc<HitRaster>>>>,
    sprite: Sprite,
    style: SpriteStyle,
    anchor: [i32; 2],
    clip: Option<[i16; 4]>,
}

impl HitLayers {
    /// 在地下城读图阶段解码公共元素图层，避免首次群体命中时同时解压多张 IMG 和启动工作线程。
    pub(crate) fn preload(&mut self, assets: &mut Assets) -> Result<()> {
        assets.mount("elemental-hit-resources.json")?;
        self.mounted = true;
        for path in HitEffect::elemental_animations() {
            assets.game_animation(path)?;
            let clip = assets.animation(path)?;
            for frame in &clip.frames {
                if let Some((image, index)) = &frame.image {
                    let sprite = assets.sprite(image, *index)?;
                    if frame.effect == 2 && frame.rgba == [255; 4] {
                        sprite.additive_pixels();
                    }
                }
            }
        }
        let _ = rayon::current_num_threads();
        Ok(())
    }

    /// 4A8B20、4A8880 分别推进和回收。相同画面出现多次也不合并落点。
    pub(crate) fn advance(
        &mut self,
        pending: impl IntoIterator<Item = HitEffect>,
        assets: &mut Assets,
        now: i32,
    ) -> Result<()> {
        let mut batch = Batch::default();
        let mut index = std::collections::HashMap::new();
        for effect in pending {
            if effect.is_stuck() && !self.stuck_mounted {
                assets.mount("masteryguard-resources.json")?;
                assets.mount("stuck-resources.json")?;
                self.stuck_mounted = true;
            }
            if effect.element_mask != 0 && !self.mounted {
                assets.mount("elemental-hit-resources.json")?;
                self.mounted = true;
            }
            for path in effect.layers() {
                let track = match index.entry(path) {
                    std::collections::hash_map::Entry::Occupied(e) => *e.get(),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        let id = batch.tracks.len();
                        batch.tracks.push(Track {
                            uses: 0,
                            visual: None,
                            path,
                            clock: CreateAnimation(assets.game_animation(path)?, now)?,
                            player: Player::new(assets.animation(path)?),
                        });
                        *e.insert(id)
                    }
                };
                batch.tracks[track].uses += 1;
                let (position, mirrored) = effect.placement(path);
                batch.placements.push(Placement {
                    position,
                    mirrored,
                    track,
                });
            }
        }
        if !batch.placements.is_empty() {
            self.batches.push(batch);
        }
        for batch in &mut self.batches {
            let mut ended = false;
            for track in &mut batch.tracks {
                if !IsEnd(&track.clock) {
                    ProcAnimation(&mut track.clock, now)?;
                    ended |= IsEnd(&track.clock);
                    if !IsEnd(&track.clock) {
                        track.player.apply_game_frame(&track.clock)?;
                        track.prepare(assets)?;
                    } else {
                        track.visual = None;
                    }
                }
            }
            if ended {
                batch
                    .placements
                    .retain(|p| !IsEnd(&batch.tracks[p.track].clock));
            }
        }
        self.batches.retain(|batch| !batch.placements.is_empty());
        Ok(())
    }

    /// 检查点按有效图层计数，不把共享时钟数当作绘制次数。
    pub(crate) fn len(&self) -> usize {
        self.batches.iter().map(|b| b.placements.len()).sum()
    }

    /// 保留离屏测试逐命中、逐层查询的世界坐标和原始 ANI 帧号。
    pub(crate) fn inspect(&self) -> Vec<serde_json::Value> {
        self.batches
            .iter()
            .flat_map(|b| {
                b.placements.iter().map(|p| {
                    let t = &b.tracks[p.track];
                    serde_json::json!({
                        "path": t.path,
                        "position": p.position,
                        "frame": t.clock.frame,
                        "mirrored": p.mirrored
                    })
                })
            })
            .collect()
    }

    /// 以场景中下一控件的位置为绘制边界，避免为每个接触点反复构造控件和播放状态。
    pub(crate) fn draw(&self, scene: &mut Scene, world: &MapScene) {
        if self.batches.is_empty() {
            return;
        }
        let mut draw = HitDraw {
            before: scene.states.len(),
            offset: [0; 2],
            frames: Vec::new(),
            positions: Vec::with_capacity(self.len()),
        };
        for batch in &self.batches {
            let base = draw.frames.len();
            for track in &batch.tracks {
                draw.frames.push(track.visual.clone());
            }
            for p in &batch.placements {
                let id = base + p.track;
                if draw.frames[id].is_some() {
                    draw.positions.push((
                        id,
                        world.screen_position(p.position, Layer::Normal),
                        p.mirrored,
                    ));
                }
            }
        }
        scene.hit_draws.push(draw);
    }
}

impl Track {
    /// 同帧插值也会改变缩放、位置和透明度。仅在源帧及全部可见参数相同时复用。
    fn prepare(&mut self, assets: &mut Assets) -> Result<()> {
        let index = self.player.state.frame;
        let f = self.player.visual();
        let Some((path, number)) = f.image else {
            self.visual = None;
            return Ok(());
        };
        let style = SpriteStyle {
            rgba: f.rgba,
            scale: f.scale,
            rotation: f.rotation,
            flip: f.flip,
            effect: f.effect,
            effect_rgb: f.effect_rgb,
            ..Default::default()
        };
        if self.visual.as_ref().is_some_and(|v| {
            v.index == index && v.style == style && v.anchor == f.position && v.clip == f.clip
        }) {
            return Ok(());
        }
        let sprite = if let Some(v) = &self.visual
            && v.index == index
        {
            v.sprite.clone()
        } else {
            assets.sprite(&path, number)?
        };
        // 仅软件回放需要预采样。GPU 对每个落点直接引用同一份原纹理。
        let raster = (self.uses > 1).then(std::sync::OnceLock::new);
        self.visual = Some(Arc::new(LayerFrame {
            index,
            sprite,
            style,
            raster,
            anchor: f.position,
            clip: f.clip,
        }));
        Ok(())
    }
}

impl HitDraw {
    /// 4A7240..4A72A5 顺序不按贴图重排。镜像绕 ANI 锚点，裁剪和混色与普通场景共用。
    pub(crate) fn render(&self, canvas: &mut Canvas) -> usize {
        for &(id, [x, y], mirrored) in &self.positions {
            let Some(frame) = &self.frames[id] else {
                continue;
            };
            let x = x.wrapping_add(self.offset[0]);
            let y = y.wrapping_add(self.offset[1]);
            let mut style = frame.style;
            let mut clip = frame.clip;
            if mirrored {
                style.scale[0] = -style.scale[0];
                style.rotation = -style.rotation;
                if let Some(c) = &mut clip {
                    c[0] = c[0].wrapping_neg().wrapping_sub(c[2]);
                }
            }
            let old = clip.map(|[dx, dy, w, h]| {
                setClip(
                    canvas,
                    [
                        x.saturating_add(dx.into()),
                        y.saturating_add(dy.into()),
                        w.into(),
                        h.into(),
                    ],
                )
            });
            if !canvas.gpu_recording && canvas.camera_zoom.is_none()
                && let Some(cache) = &frame.raster
                && let Some(image) = cache.get_or_init(|| {
                    HitRaster::prepare(&frame.sprite, frame.anchor, frame.style).map(Arc::new)
                })
            {
                canvas.hit_raster(image, [x, y], mirrored);
            } else {
                canvas.sprite_anchored(&frame.sprite, [x, y], frame.anchor, style);
            }
            if let Some(old) = old {
                releaseClip(canvas, old);
            }
        }
        self.positions.len()
    }
}
