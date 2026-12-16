//! 正式角色与动作验证共享的主体、装备层、附加碰撞和效果渲染。
use crate::{
    animation::Frame,
    appearance::AppearanceMotion,
    assets::Assets,
    canvas::{Canvas, SpriteStyle},
    layout,
    scene::{ControlId, Scene},
    town::MapScene,
};
use anyhow::{Context, Result};
use dnf_game::{
    character::{
        action_effects::{ARMOR_DAMAGE, ArmorFrame, CancelFrame},
        action_entry::ActionMotion,
        casting::{GAUGE_HEIGHT_OFFSET, GAUGE_WIDTH},
        motion_player::BodyMotion,
        movement::MovementDirection,
    },
    jobs::player::PlayerCharacter,
};
use dnf_protocol::Character;
use dnf_pvf::{
    town::Layer,
    ui::{Control, Parameters},
};
use std::collections::BTreeMap;

/// 绘制顺序为霸体、取消帧、当前外观。每个对象只记录一次层范围，不复制角色控件。
pub(crate) struct BodyEffects {
    armor: Option<ArmorFrame>,
    cancel: Option<(Frame, CancelFrame)>,
    layers: usize,
    body: usize,
}
impl BodyEffects {
    /// 原 AD8760 从负层遍历到主体、非负层。开启过滤时负层首帧为 LINEARDODGE
    /// 会停止余下负层，非负层则只跳过相应的附加动画。
    pub(crate) fn draw(
        &self,
        scene: &Scene,
        first: usize,
        assets: &mut Assets,
        canvas: &mut Canvas,
    ) -> Result<()> {
        let mirrored = scene.mirrored_animations.contains(&first);
        let position = scene.states[first].position;
        if let Some(armor) = self.armor {
            let mut skip_negative = false;
            let offset = armor.hit_offset.unwrap_or_default();
            let at = std::array::from_fn(|k| position[k].saturating_add(offset[k]));
            for layer in 0..self.layers {
                let player = scene.players[first + layer]
                    .as_ref()
                    .context("missing armor layer")?;
                if layer != self.body && player.clip.frames[0].effect == 2 {
                    skip_negative |= layer < self.body;
                    continue;
                }
                if layer < self.body && skip_negative {
                    continue;
                }
                let raw = &player.clip.frames[player.state.frame];
                let scaled = layer == self.body && armor.scale_delta != 0.;
                // 绝大多数装备层无需插值，直接借用帧，避免每次描边克隆 IMG 路径。
                let mut visual;
                let frame = if raw.interpolate || scaled {
                    visual = player.visual();
                    if scaled {
                        visual.scale = visual.scale.map(|v| v + armor.scale_delta);
                    }
                    &visual
                } else {
                    raw
                };
                draw_silhouette(
                    frame,
                    assets,
                    canvas,
                    at,
                    mirrored,
                    Silhouette::Armor(armor),
                )?;
            }
        }
        if let Some((frame, cancel)) = &self.cancel {
            draw_silhouette(
                frame,
                assets,
                canvas,
                position,
                mirrored,
                Silhouette::Cancel(*cancel),
            )?;
        }
        Ok(())
    }
}

enum Silhouette {
    Armor(ArmorFrame),
    Cancel(CancelFrame),
    Monochrome([u8; 4]),
}

/// 4A7170 → AD8760 按八个偏移分别画完整的当前外观，末参数零保留所有附加层。
/// 普通 Alpha 混合须保留偏移与图层的先后次序，不能使用霸体的加法累积。
pub(crate) fn draw_body_outline(
    scene: &Scene,
    layers: std::ops::Range<usize>,
    assets: &mut Assets,
    canvas: &mut Canvas,
    rgba: [u8; 4],
) -> Result<()> {
    if rgba[3] == 0 {
        return Ok(());
    }
    for dx in -1..=1 {
        for dy in -1..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            for i in layers.clone() {
                let state = &scene.states[i];
                if !state.alive || !state.visible {
                    continue;
                }
                let player = scene.players[i].as_ref().context("missing outline layer")?;
                let raw = &player.clip.frames[player.state.frame];
                let visual;
                let frame = if raw.interpolate {
                    visual = player.visual();
                    &visual
                } else {
                    raw
                };
                let [x, y] = state.position;
                draw_silhouette(
                    frame,
                    assets,
                    canvas,
                    [x.saturating_add(dx), y.saturating_add(dy)],
                    scene.mirrored_animations.contains(&i),
                    Silhouette::Monochrome(rgba),
                )?;
            }
        }
    }
    Ok(())
}

/// AD5DA0 叠加颜色和混合模式。取消使用原帧记录，只有 AD8760 的当前主体路径设置帧裁剪。
fn draw_silhouette(
    frame: &Frame,
    assets: &mut Assets,
    canvas: &mut Canvas,
    at: [i32; 2],
    mirrored: bool,
    mode: Silhouette,
) -> Result<()> {
    let Some((path, index)) = &frame.image else {
        return Ok(());
    };
    let sprite = assets.sprite(path, *index)?;
    let mut scale = frame.scale;
    if mirrored {
        scale[0] = -scale[0];
    }
    let (color, alpha, effect, outline) = match mode {
        Silhouette::Armor(a) => (
            a.color,
            150,
            if a.hit_offset.is_some() { 5 } else { 2 },
            a.hit_offset.is_none(),
        ),
        Silhouette::Cancel(c) => ([c.brightness; 3], c.alpha, 2, false),
        Silhouette::Monochrome([r, g, b, a]) => ([r, g, b], a, 5, false),
    };
    let style = SpriteStyle {
        rgba: [255, 255, 255, alpha],
        scale,
        rotation: frame.rotation,
        flip: frame.flip,
        effect,
        effect_rgb: Some(color),
        alpha_ref: 0,
    };
    let clip = frame
        .clip
        .filter(|_| !matches!(mode, Silhouette::Cancel(_)))
        .map(|[x, y, w, h]| {
            let x = if mirrored {
                -i32::from(x) - i32::from(w)
            } else {
                i32::from(x)
            };
            canvas.intersect_clip([
                at[0].saturating_add(x),
                at[1].saturating_add(y.into()),
                w.into(),
                h.into(),
            ])
        });
    if outline {
        canvas.sprite_outline(&sprite, at, frame.position, style);
    } else {
        canvas.sprite_anchored(&sprite, at, frame.position, style);
    }
    if let Some(previous) = clip {
        canvas.clip(previous);
    }
    Ok(())
}

pub(crate) struct ActorView {
    pub character: Character,
    pub(crate) balloon: crate::game_ui::MessageBalloon,
    appearances: BTreeMap<BodyMotion, AppearanceMotion>,
}
impl ActorView {
    /// 4C2A4A..4C2BB6 在投影后的角色中央绘制原图，只有第 1 帧受水平裁剪。
    fn draw_casting_gauge(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        [cx, cy]: [i32; 2],
        height: i32,
        width: i32,
    ) -> Result<()> {
        const IMAGE: &str = "common/etc/castinggage.img";
        let x = cx - GAUGE_WIDTH / 2;
        let y = cy - height - GAUGE_HEIGHT_OFFSET;
        for (frame, position) in [
            (0, [x - 1, y - 1]),
            (2, [x - 4, y - 3]),
            (1, [x, y]),
            (3, [x + width, y]),
        ] {
            let id = layout::image(
                scene,
                assets,
                &format!(
                    "appearance-{}-{}-casting-{frame}",
                    self.character.slot, self.character.name
                ),
                IMAGE,
                frame,
                position,
            )?;
            if frame == 1 {
                let h = assets.sprite(IMAGE, frame)?.height.try_into()?;
                scene.set_image_clip(id, Some([0, 0, width, h]))?;
            }
        }
        Ok(())
    }

    /// 给当前会话已拥有的角色安装动作层，不替换等级、技能和资源。
    pub fn prepare(
        assets: &mut Assets,
        actor: &mut PlayerCharacter,
        character: Character,
    ) -> Result<Self> {
        let mut appearances = BTreeMap::new();
        for (key, _) in actor.runtime.resources.motions.body_motions() {
            let tag = match key.action {
                ActionMotion::Waiting => "[waiting motion]",
                ActionMotion::Rest => "[rest motion]",
                ActionMotion::Moving => "[move motion]",
                ActionMotion::Sitting => "[sit motion]",
                ActionMotion::Jump => "[jump motion]",
                ActionMotion::JumpAttack => "[jumpattack motion]",
                ActionMotion::Dash => "[dash motion]",
                ActionMotion::DashAttack => "[dashattack motion]",
                ActionMotion::NormalAttack => "[attack motion]",
                ActionMotion::Damage1 => "[damage motion 1]",
                ActionMotion::Damage2 => "[damage motion 2]",
                ActionMotion::DamageDown => "[down motion]",
                ActionMotion::ThrowPrepare => "[throw motion 1-1]",
                ActionMotion::ThrowRelease => "[throw motion 1-2]",
                ActionMotion::Extra => "[etc motion]",
                ActionMotion::Overturn => "[overturn motion]",
            };
            appearances.insert(
                key,
                AppearanceMotion::load_at(
                    assets,
                    &character,
                    tag,
                    matches!(key.action, ActionMotion::NormalAttack | ActionMotion::Extra)
                        .then_some(key.index),
                )?,
            );
        }
        for (&motion, appearance) in &appearances {
            let clips = appearance
                .additional_layers()
                .map(|path| assets.game_animation(path))
                .collect::<Result<Vec<_>>>()?;
            actor
                .runtime
                .resources
                .motions
                .install_additional_bodies(motion, clips)?;
        }
        // 523DDB 调用 +398(0)，AD8030 再取该受击动作的第零帧，装备层不参与。
        if let Some(damage) = appearances.get(&BodyMotion {
            action: ActionMotion::Damage1,
            index: 0,
        }) {
            let clip = assets.animation(&damage.layers[damage.body_layer])?;
            if let Some(frame) = clip.frames.first()
                && let Some((path, number)) = &frame.image
            {
                let sprite = assets.sprite(path, *number)?;
                actor.runtime.resources.statuses.set_freeze_frame(
                    [sprite.width.try_into()?, sprite.height.try_into()?],
                    frame.scale,
                );
            }
        }
        let waiting = &appearances[&BodyMotion {
            action: ActionMotion::Waiting,
            index: 0,
        }];
        let height = assets
            .animation(&waiting.layers[waiting.body_layer])?
            .frames[0]
            .bounds(assets, 1.)?
            .top;
        actor.runtime.height = height;
        actor
            .effects
            .body
            .prepare(assets.armor_resources()?, height);
        Ok(Self {
            character,
            appearances,
            balloon: Default::default(),
        })
    }
    /// 主体、装备、碰撞和职业特效都读取同一真实对象，不用独立绘制计时器制造受击动画。
    pub fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
        actor: &PlayerCharacter,
        local: bool,
    ) -> Result<()> {
        let character = &self.character;
        let appearances = &self.appearances;
        let screen = world.screen_position(actor.runtime.position(), Layer::Normal);
        let mirrored = actor.runtime.resources.facing == MovementDirection::Left;
        let (motion, clock) = actor
            .runtime
            .resources
            .motions
            .current()
            .context("actor body missing")?;
        let appearance = appearances
            .get(&motion)
            .context("actor appearance missing")?;
        // 状态的后层和前层不能插入装备与主体的连续层索引。
        let draw_status = |scene: &mut Scene, assets: &mut Assets, back: bool| -> Result<()> {
            let layers = actor
                .runtime
                .resources
                .statuses
                .layers()
                .chain(actor.runtime.appendages.layers());
            for (index, layer) in layers.enumerate() {
                if layer.back != back {
                    continue;
                }
                let mut point = [screen[0], screen[1] - layer.z];
                if layer.owner == Some(dnf_game::character::active_status::ActiveStatus::Sleep) {
                    // 52697B..526A88 的睡眠气泡只在状态四显示，依据当前受击帧而非站立身高。
                    if actor.runtime.action.state
                        != dnf_game::character::state::CharacterState::Damage
                    {
                        continue;
                    }
                    let Some(frame) = clock.frame else { continue };
                    let clip = assets.animation(&appearance.layers[appearance.body_layer])?;
                    let bounds = clip
                        .frames
                        .get(frame)
                        .context("missing sleep body frame")?
                        .bounds(assets, 1.)?;
                    let side = if mirrored { 0.75 } else { -0.75 };
                    point = [
                        dnf_game::numeric::truncate_i32(
                            f64::from(screen[0]) + side * f64::from(bounds.right),
                        ),
                        dnf_game::numeric::truncate_i32(
                            f64::from(screen[1]) - 0.5 * f64::from(bounds.top),
                        ),
                    ];
                }
                let id = scene.add_control(
                    Control::new(
                        format!("actor-status-{}-{index}", character.slot),
                        point,
                        Parameters::Animation {
                            path: layer.path.clone(),
                        },
                    )?,
                    assets,
                )?;
                scene.sync_game_animation(id, &layer.animation, false, 1.)?;
            }
            Ok(())
        };
        draw_status(scene, assets, true)?;
        let first = scene.document().controls.len();
        appearance.add(scene, assets, character, screen, false, false)?;
        for number in 0..appearance.layers.len() {
            let id = ControlId(first + number);
            let color = actor
                .effects
                .action_color
                .and_then(|v| v.sample(actor.skill_environment.now_ms));
            scene.sync_game_animation(id, clock, mirrored, color.map_or(1., |v| v.1))?;
            scene.states[id.index()].animation_color = color.map(|v| v.0);
            if let Some(alpha) = actor.effects.equipment_alpha {
                scene.set_alpha(id, alpha)?;
            }
            if local && number == appearance.body_layer {
                scene.local_body = Some((id, actor.runtime.position()));
            }
        }
        draw_status(scene, assets, false)?;
        let effects = &actor.effects.body;
        let cancel = effects
            .cancel_frame(actor.runtime.elapsed_ms())
            .filter(|c| c.alpha != 0);
        if effects.armor.is_some() || cancel.is_some() {
            let cancel = if let Some(c) = cancel {
                let previous = appearances.get(&c.motion).context("cancel body missing")?;
                let clip = assets.animation(&previous.layers[previous.body_layer])?;
                let mut frame = clip
                    .frames
                    .get(c.frame)
                    .context("cancel frame missing")?
                    .clone();
                frame.scale = [c.scale; 2];
                Some((frame, c))
            } else {
                None
            };
            scene.actor_effects.insert(
                first,
                BodyEffects {
                    armor: effects.armor,
                    cancel,
                    layers: appearance.layers.len(),
                    body: appearance.body_layer,
                },
            );
        }
        if let Some(light) = &effects.light {
            let id = scene.add_control(
                Control::new(
                    format!(
                        "appearance-{}-{}-armor-damage",
                        character.slot, character.name
                    ),
                    screen,
                    Parameters::Animation {
                        path: ARMOR_DAMAGE.into(),
                    },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, light, mirrored, 1.)?;
        }
        for (index, effect) in actor
            .objects
            .effects
            .iter()
            .chain(
                actor
                    .objects
                    .instances
                    .iter()
                    .filter(|o| !o.dead)
                    .flat_map(|o| o.tail()),
            )
            .enumerate()
        {
            let id = scene.add_control(
                Control::new(
                    format!("actor-effect-{}-{index}", character.slot),
                    world.screen_position(effect.position, Layer::Normal),
                    Parameters::Animation {
                        path: effect.path.into(),
                    },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, &effect.animation, !effect.right, 1.)?;
        }
        for (index, particle) in actor.particles.particles.iter().enumerate() {
            use dnf_game::particle_scene::Visual;
            use dnf_pvf::ui::parameters::{Image, SpriteRef};
            let screen = world.screen_position(
                particle
                    .motion
                    .position
                    .map(dnf_game::physics::round_coordinate),
                particle
                    .document
                    .layer
                    .as_deref()
                    .map(Layer::parse)
                    .transpose()?
                    .unwrap_or(Layer::Normal),
            );
            let params = match &particle.visual {
                Visual::Image(path, frame) => Parameters::Image(Image {
                    sprite: SpriteRef {
                        path: path.clone(),
                        frame: *frame,
                    },
                    effect: 0,
                }),
                Visual::Animation(path, _) => Parameters::Animation { path: path.clone() },
            };
            let id = scene.add_control(
                Control::new(
                    format!("action-test-particle-{}-{index}", character.slot),
                    screen,
                    params,
                )?,
                assets,
            )?;
            if let Visual::Animation(_, clock) = &particle.visual {
                scene.sync_game_animation(id, clock, !particle.motion.right, 1.)?;
            }
            scene.set_alpha(
                id,
                (particle.motion.alpha.clamp(0., 1.) * 255.).round() as u8,
            )?;
        }
        let mut objects = actor
            .objects
            .instances
            .iter()
            .filter(|v| !v.dead)
            .map(|v| {
                Ok((
                    v,
                    v.definition
                        .document
                        .layer
                        .as_deref()
                        .map(Layer::parse)
                        .transpose()?
                        .unwrap_or(Layer::Normal),
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        objects.sort_by_key(|(o, layer)| {
            (
                layer.draw_order(),
                o.definition.document.layer_level.unwrap_or_default(),
                o.position()[1],
            )
        });
        for (object, layer) in objects {
            let mut layers = object
                .attached
                .iter()
                .map(|s| (s.layer, s.path.as_str(), &s.clock, false))
                .collect::<Vec<_>>();
            if let Some(clock) = &object.animation {
                layers.push((0, object.animation_path(), clock, true));
            }
            layers.sort_by_key(|(order, _, _, _)| *order);
            let start = scene.document().controls.len();
            let mut primary = None;
            for (n, (_, path, clock, main)) in layers.into_iter().enumerate() {
                let id = scene.add_control(
                    Control::new(
                        format!("action-test-object-{}-{}-{n}", character.slot, object.id),
                        world.screen_position(object.position(), layer),
                        Parameters::Animation {
                            path: path.to_owned(),
                        },
                    )?,
                    assets,
                )?;
                scene.sync_game_animation(id, clock, !object.motion.right, 1.)?;
                if main {
                    scene.states[id.index()].animation_color = object.action_color();
                }
                if main {
                    primary = Some(id);
                }
            }
            let definition = &object.definition;
            if let Some(primary) = primary
                && dnf_game::passive_object::visibility::transparent_on_meet_player(
                    definition.index,
                    definition.document.transparent,
                )
            {
                let layers = start..scene.document().controls.len();
                scene.actor_objects.insert(
                    (character.slot, object.id),
                    crate::map_objects::ActorObjectView {
                        primary,
                        layers,
                        position: object.position(),
                    },
                );
            }
        }
        for (index, effect) in actor.effects.following.iter().enumerate() {
            let base = actor.runtime.position();
            let position = std::array::from_fn(|i| base[i] + effect.offset[i]);
            let id = scene.add_control(
                Control::new(
                    format!("action-test-following-{}-{index}", character.slot),
                    world.screen_position(position, Layer::Normal),
                    Parameters::Animation {
                        path: assets.varied_animation(
                            &effect.path,
                            effect.variation,
                            &effect.path,
                        )?,
                    },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, &effect.animation, effect.mirrored, 1.)?;
        }
        for (index, effect) in actor
            .effects
            .animations
            .iter()
            .enumerate()
            .filter(|(_, effect)| effect.attached)
        {
            let id = scene.add_control(
                Control::new(
                    format!("action-test-effect-{}-{index}", character.slot),
                    [
                        screen[0]
                            + if mirrored {
                                -effect.offset[0]
                            } else {
                                effect.offset[0]
                            },
                        screen[1] + effect.offset[1],
                    ],
                    Parameters::Animation {
                        path: effect.path.clone(),
                    },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, &effect.animation, mirrored, effect.scale)?;
        }
        if let Some(width) = actor.runtime.casting_gauge_width() {
            self.draw_casting_gauge(scene, assets, screen, actor.runtime.height, width)?;
        }
        Ok(())
    }
}

/// 已解码的命中特效沿用碰撞时坐标，生命周期不依赖受击者切帧或子弹回收。
pub struct Impact {
    pub position: [i32; 3],
    pub mirrored: bool,
    pub path: String,
    pub animation: dnf_game::animation::CNRDAnimation,
}
impl Impact {
    /// 双角色验证与地下城共用接触框定位、动画时钟和结束回收。
    pub(crate) fn advance(
        impacts: &mut Vec<Self>,
        pending: impl IntoIterator<Item = dnf_game::combat::hit_effect::HitEffect>,
        assets: &mut Assets,
        now: i32,
    ) -> Result<()> {
        for effect in pending {
            for path in effect.paths {
                let animation =
                    dnf_game::animation::CNRDAnimation::new(assets.game_animation(&path)?, now)?;
                impacts.push(Impact {
                    path,
                    position: effect.position,
                    mirrored: effect.mirrored,
                    animation,
                });
            }
        }
        for effect in impacts.iter_mut() {
            effect.animation.advance(now)?;
        }
        impacts.retain(|e| !e.animation.finished);
        Ok(())
    }
    /// 接触点保持世界坐标，屏幕跟随摄像机移动。
    pub(crate) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
        name: String,
    ) -> Result<()> {
        let screen = world.screen_position(self.position, Layer::Normal);
        let id = scene.add_control(
            Control::new(
                name,
                screen,
                Parameters::Animation {
                    path: self.path.clone(),
                },
            )?,
            assets,
        )?;
        scene.sync_game_animation(id, &self.animation, self.mirrored, 1.)?;
        Ok(())
    }
}
