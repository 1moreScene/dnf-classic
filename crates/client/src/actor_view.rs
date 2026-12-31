//! 正式角色与动作验证共享的主体、装备层、附加碰撞和效果渲染。
use crate::global::draw::{releaseClip, setClip};
use crate::global::window::SetVisibleControl;
use dnf_game::global::animation::{GetAnimationFrameIndex, GetCurrentAnimation, SetfRotateAngle};
use dnf_game::global::object::{
    GetDirection, GetObjectTime, GetState, GetYPos, GetZPos, IsMyControlObject,
};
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

pub(crate) mod status;
mod at_spitfire_hud;

impl Scene {
    /// 579160、579400 的头顶图标跟随持有者。仅主图逐帧替换，光晕与附层保留原 ANI。
    pub(crate) fn add_common_visual(
        &mut self,
        assets: &mut Assets,
        world: &MapScene,
        name: String,
        base: [i32; 3],
        visual: &dnf_game::jobs::common::Visual,
    ) -> Result<()> {
        self.add_oriented_common_visual(assets, world, name, base, visual, false)
    }

    /// 5DCCFF 按受击方向翻转的层与角色自身朝向独立，继续复用图标和一般附层的绘制器。
    fn add_oriented_common_visual(
        &mut self,
        assets: &mut Assets,
        world: &MapScene,
        name: String,
        base: [i32; 3],
        visual: &dnf_game::jobs::common::Visual,
        mirrored: bool,
    ) -> Result<()> {
        let pos = std::array::from_fn(|i| base[i] + visual.offset[i]);
        let mut screen = world.screen_position(pos, Layer::Normal);
        screen[1] = visual.projected_y(screen[1]);
        let id = self.add_control(
            Control::new(
                name,
                screen,
                Parameters::Animation { path: visual.path.into() },
            )?,
            assets,
        )?;
        self.sync_game_animation(id, &visual.animation, mirrored, 1.)?;
        if let Some(alpha)=visual.alpha {self.set_alpha(id,alpha)?;}
        if let Some(frame) = visual.icon {
            self.players[id.index()].as_mut().context("missing buff animation")?
                .image_override = Some(("Common/CommonEffect/BuffIcon.img".into(), frame));
        }
        Ok(())
    }
}

/// 霸体、取消帧、无敌和显式描边都在当前外观之前，复用同一组已同步的主体和穿戴层。
pub(crate) struct BodyEffects {
    /// 6D9D66 选择 AD8BD0 整套穿戴层或 AD5DA0 主体帧。
    radial_dodge: Option<(i32, u8, bool)>,
    armor: Option<ArmorFrame>,
    invincible: Option<u8>,
    outline: Option<[u8;4]>,
    cancel: Option<(Frame, CancelFrame)>,
    redraw: Option<(usize, [u8; 4])>,
    layers: usize,
    body: usize,
}
impl BodyEffects {
    /// 4087E0 的普通八向描边保留装备层，与霸体的加法剪影分开。
    pub(crate) fn monster(
        monster: &dnf_game::dungeon::battle::Monster, layers: usize, body: usize,
    ) -> Option<Self> {
        let armor = monster.armor;
        let invincible = monster.invincible_brightness();
        let outline = monster.hit_outline();
        (armor.is_some() || invincible.is_some() || outline.is_some()).then_some(Self {
            armor, invincible, outline, cancel: None, redraw: None, radial_dodge: None, layers, body,
        })
    }

    /// 原 AD8760 从负层遍历到主体、非负层。开启过滤时负层首帧为 LINEARDODGE
    /// 会停止余下负层，非负层则只跳过相应的附加动画。
    pub(crate) fn draw(
        &self,
        scene: &Scene,
        first: usize,
        assets: &mut Assets,
        canvas: &mut Canvas,
    ) -> Result<()> {
        if let Some((start, rgba)) = self.redraw {
            if !scene.states[first].visible {
                return Ok(());
            }
            return draw_body_pass(scene, start..start + self.layers, assets, canvas, rgba, [0; 2]);
        }
        let body = first + self.body;
        let mirrored = scene.mirrored_animations.contains(&body);
        let position = scene.states[body].position;
        if let Some((radius, alpha, complete)) = self.radial_dodge && alpha != 0 {
            // 6D9C70..6D9DFD 只改变屏幕偏移，所有副本共享当前帧、方向、裁剪和装备层时钟。
            let layers = if complete { first..first + self.layers } else { body..body + 1 };
            for i in layers {
                let state = &scene.states[i];
                if !state.alive || !state.visible { continue; }
                let player = scene.players[i].as_ref().context("missing radial dodge layer")?;
                let (frame, image) = player.drawing_frame(scene.mirrored_animations.contains(&i));
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        if dx == 0 && dy == 0 { continue; }
                        let at = [state.position[0] + radius * dx, state.position[1] + radius * dy];
                        draw_silhouette(&frame, image, assets, canvas, at, false,
                            Silhouette::Spectrum(crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes()))?;
                    }
                }
            }
        }
        if let Some(armor) = self.armor {
            self.draw_protection(scene, first, assets, canvas, Silhouette::Armor(armor))?;
        }
        if let Some((frame, cancel)) = &self.cancel {
            draw_silhouette(
                frame,
                frame.image.as_ref(),
                assets,
                canvas,
                position,
                mirrored,
                Silhouette::Cancel(*cancel),
            )?;
        }
        if let Some(gray) = self.invincible {
            self.draw_protection(scene, first, assets, canvas, Silhouette::Invincible(gray))?;
        }
        if let Some(rgba) = self.outline {
            draw_body_outline(scene, first..first + self.layers, assets, canvas, rgba)?;
        }
        Ok(())
    }

    /// 取正常绘制同一帧的 IMG、插值、IMAGE RATE、体型和裁剪。仅霸体入场给主体追加倍率。
    fn draw_protection(
        &self, scene: &Scene, first: usize, assets: &mut Assets, canvas: &mut Canvas, mode: Silhouette,
    ) -> Result<()> {
        let mut skip_negative = false;
        for layer in 0..self.layers {
            let index = first + layer;
            let state = &scene.states[index];
            if !state.alive || !state.visible || state.alpha == 0 || (layer < self.body && skip_negative) {
                continue;
            }
            let player = scene.players[index].as_ref().context("missing protection layer")?;
            if layer != self.body && player.clip.frames[0].effect == 2 {
                skip_negative |= layer < self.body;
                continue;
            }
            let mirrored = scene.mirrored_animations.contains(&index);
            let (mut frame, image) = player.drawing_frame(mirrored);
            let mut at = state.position;
            if let Silhouette::Armor(armor) = mode {
                if layer == self.body {
                    frame.scale[0] += if mirrored { -armor.scale_delta } else { armor.scale_delta };
                    frame.scale[1] += armor.scale_delta;
                }
                if let Some(offset) = armor.hit_offset {
                    at = std::array::from_fn(|i| at[i].saturating_add(offset[i]));
                }
            } else if frame.effect == 2 {
                // ARA 单色无敌层不把当前帧的 LINEARDODGE 光效当成实体。
                continue;
            }
            draw_silhouette(&frame, image, assets, canvas, at, false, mode)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Silhouette {
    Armor(ArmorFrame),
    Invincible(u8),
    Cancel(CancelFrame),
    Monochrome([u8; 4]),
    Spectrum([u8; 4]),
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
            draw_body_pass(scene, layers.clone(), assets, canvas, rgba, [dx, dy])?;
        }
    }
    Ok(())
}

/// AD8760 末参数为零时递归绘制全部穿戴层，颜色不继承主体当前的透明度掩码。
fn draw_body_pass(
    scene: &Scene,
    layers: std::ops::Range<usize>,
    assets: &mut Assets,
    canvas: &mut Canvas,
    rgba: [u8; 4],
    [dx, dy]: [i32; 2],
) -> Result<()> {
    for i in layers {
        let state = &scene.states[i];
        if !state.alive || !state.visible {
            continue;
        }
        let player = scene.players[i].as_ref().context("missing body layer")?;
        let [x, y] = state.position;
        let frame = player.silhouette_frame(0.);
        draw_silhouette(
            &frame,
            frame.image.as_ref(),
            assets,
            canvas,
            [x.saturating_add(dx), y.saturating_add(dy)],
            scene.mirrored_animations.contains(&i),
            Silhouette::Monochrome(rgba),
        )?;
    }
    Ok(())
}

/// AD5DA0 叠加颜色和混合模式。取消使用原帧记录，只有 AD8760 的当前主体路径设置帧裁剪。
fn draw_silhouette(
    frame: &Frame,
    image: Option<&(String, i32)>,
    assets: &mut Assets,
    canvas: &mut Canvas,
    at: [i32; 2],
    mirrored: bool,
    mode: Silhouette,
) -> Result<()> {
    let Some((path, index)) = image else {
        return Ok(());
    };
    let mut scale = frame.scale;
    if mirrored {
        scale[0] = -scale[0];
    }
    let (color, alpha, effect, outline) = match mode {
        Silhouette::Armor(a) => (
            a.color,
            150,
            if a.hit_offset.is_some() { 5 } else { 2 },
            u8::from(a.hit_offset.is_none()),
        ),
        // ARA 0246ECD0 的常态八向加法副本，间距是变换后的屏幕像素。
        Silhouette::Invincible(gray) => ([gray; 3], 150, 2, 2),
        Silhouette::Cancel(c) => ([c.brightness; 3], c.alpha, 2, 0),
        Silhouette::Monochrome([r, g, b, a]) => ([r, g, b], a, 5, 0),
        Silhouette::Spectrum([r, g, b, a]) => ([r, g, b], a, 2, 0),
    };
    let style = SpriteStyle {
        rgba: crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
        scale,
        rotation: frame.rotation,
        flip: frame.flip,
        effect,
        effect_rgb: Some(color),
        alpha_ref: 0,
    };
    let Some(sprite) = assets.sprite_if_visible(path, *index, |trim, size| {
        canvas.frame_visible_with_outline(trim, size, at, frame.position, style, outline)
    })? else {
        return Ok(());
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
            setClip(
                canvas,
                [
                    at[0].saturating_add(x),
                    at[1].saturating_add(y.into()),
                    w.into(),
                    h.into(),
                ],
            )
        });
    if outline != 0 {
        canvas.sprite_outline_at_distance(&sprite, at, frame.position, style, outline);
    } else {
        crate::global::draw::drawCurrentFrameEffect_SIMPLE(canvas, &sprite, at, frame.position, style);
    }
    if let Some(previous) = clip {
        releaseClip(canvas, previous);
    }
    Ok(())
}

pub(crate) struct ActorView {
    career: crate::appearance::career::Effects,
    spectrum: History,
    pub character: Character,
    pub(crate) balloon: crate::game_ui::MessageBalloon,
    appearances: BTreeMap<BodyMotion, AppearanceMotion>,
    temporary_appearances:std::cell::RefCell<Option<(u64,BTreeMap<BodyMotion,AppearanceMotion>)>>,
}
impl ActorView {
    /// 双端离屏回放对照实际绘制角色与战斗执行器，避免只检查收包缓存。
    pub(crate) fn inspect_equipment(&self, actor: &PlayerCharacter) -> serde_json::Value {
        let attributes = &actor.runtime.attributes;
        serde_json::json!({
            "appearance": self.character.appearance,
            "weapon": actor.getWeaponSubType(),
            "attack": attributes.weapon_attack.map(|v| v.integer()),
            "defense": attributes.equipment_defense.map(|v| v.integer()),
            "stats": attributes.primary_stats().ok(),
        })
    }

    /// 保留角色座位、气泡和历史残影，只替换装备变化后用于绘制与碰撞的动作层。
    pub(crate) fn refresh_appearance(
        &mut self,
        assets: &mut Assets,
        actor: &mut PlayerCharacter,
        character: &Character,
    ) -> Result<()> {
        if self.character.appearance != character.appearance || self.character.growth != character.growth {
            let mut visual = self.character.clone();
            visual.appearance.clone_from(&character.appearance);
            visual.growth = character.growth;
            let updated = Self::prepare(assets, actor, visual)?;
            self.character = updated.character;
            self.career = updated.career;
            self.appearances = updated.appearances;
            *self.temporary_appearances.borrow_mut()=None;
        }
        Ok(())
    }

    /// A4F785 → 4CE250 按 4D5B41..4D5BDC 的职业偏移裁剪 APC 休息动作头像。
    pub(crate) fn draw_apc_face(&self, scene: &mut Scene, assets: &mut Assets) -> Result<()> {
        const OFFSETS: [[i32; 2]; 6] =
            [[0, 100], [-2, 94], [0, 120], [2, 78], [4, 115], [0, 109]];
        let offset = OFFSETS.get(usize::from(self.character.job)).context("unknown APC job")?;
        // 4EAE65、4F1CB6 的 +2490 关联 CHR 的 [rest motion]。
        let rest = self.appearances.get(&BodyMotion { action: ActionMotion::Rest, index: 0 })
            .context("missing APC rest motion")?;
        rest.draw_preview_rect(
            scene, assets, self.character.slot, "monster_hp_face", [6, 41, 24, 24], *offset,
        )
    }

    /// 4C2A4A..4C2BB6 在投影后的角色中央绘制原图，只有第 1 帧受水平裁剪。
    pub(crate) fn draw_casting_gauge(
        name:&str,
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
                &format!("{name}-casting-{frame}"),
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
        actor.runtime.age_type = assets.age_type;
        let mut appearances = BTreeMap::new();
        let mut source = crate::appearance::AppearanceScripts::load(assets, &character)?;
        for (key, _) in actor.runtime.resources.motions.body_motions() {
            if let Some(layers) = actor.runtime.resources.motions.independent_layers(key) {
                appearances.insert(key, AppearanceMotion::independent(layers));
                continue;
            }
            let tag = match key.action {
                ActionMotion::Waiting => "[waiting motion]",
                ActionMotion::Rest => "[rest motion]",
                ActionMotion::Moving => "[move motion]",
                ActionMotion::GetItem => "[getitem motion]",
                ActionMotion::Buff => "[buff motion]",
                ActionMotion::Sitting => "[sit motion]",
                ActionMotion::Jump => "[jump motion]",
                ActionMotion::JumpAttack => "[jumpattack motion]",
                ActionMotion::Dash => "[dash motion]",
                ActionMotion::DashAttack => "[dashattack motion]",
                ActionMotion::NormalAttack => "[attack motion]",
                ActionMotion::Damage1 => "[damage motion 1]",
                ActionMotion::Damage2 => "[damage motion 2]",
                ActionMotion::DamageDown => "[down motion]",
                ActionMotion::ThrowPrepare if key.index == 1 => "[throw motion 2-1]",
                ActionMotion::ThrowRelease if key.index == 1 => "[throw motion 2-2]",
                ActionMotion::ThrowPrepare if key.index == 2 => "[throw motion 3-1]",
                ActionMotion::ThrowRelease if key.index == 2 => "[throw motion 3-2]",
                ActionMotion::ThrowPrepare if key.index == 3 => "[throw motion 4-1]",
                ActionMotion::ThrowRelease if key.index == 3 => "[throw motion 4-2]",
                ActionMotion::ThrowPrepare => "[throw motion 1-1]",
                ActionMotion::ThrowRelease => "[throw motion 1-2]",
                ActionMotion::Extra => "[etc motion]",
                ActionMotion::Overturn => "[overturn motion]",
            };
            appearances.insert(
                key,
                source.motion(
                    assets,
                    &character,
                    tag,
                    matches!(key.action, ActionMotion::NormalAttack | ActionMotion::Extra)
                        .then_some(key.index),
                )?,
            );
        }
        drop(source);
        for (&motion, appearance) in &appearances {
            let weapon_clips=appearance.weapon_layers.iter().map(|&i|assets.game_animation(&appearance.layers[i]))
                .collect::<Result<Vec<_>>>()?;
            actor.runtime.resources.motions.install_weapon_bodies(motion,weapon_clips)?;
            actor.runtime.resources.motions.measure_weapon_layers(motion, |layer, index| {
                let path = &appearance.layers[appearance.weapon_layers[layer]];
                let clip = assets.animation(path)?;
                clip.frames.get(index).context("missing weapon frame")?.bounds(assets, 1.)
            })?;
            if motion.action == ActionMotion::Extra && motion.index == 12 {
                actor.install_driver_layers(appearance.weapon_layers.iter().zip(&appearance.weapon_priorities)
                    .map(|(&i,&priority)| {
                        let path=&appearance.layers[i];
                        Ok((priority,path.clone(),assets.game_animation(path)?))
                    }))?;
            }
            let clips = appearance
                .additional_layers()
                .map(|path| assets.game_animation(path))
                .collect::<Result<Vec<_>>>()?;
            actor
                .runtime
                .resources
                .motions
                .install_additional_bodies(motion, clips)?;
            // 4C82A0 对第九槽独立撤销。附层表跳过主体，层号须随之减一。
            if character.job == 4 {
                actor.runtime.resources.motions.set_weapon_layers(
                    motion,
                    appearance.weapon_layers.iter().map(|&i| i - usize::from(i > appearance.body_layer)),
                );
            }
        }
        // 6EFAC8 仅取 +39C 主体倒地末帧。换装重新绑定时一并刷新原宽和左边距。
        actor.runtime.resources.motions.down_width_left = None;
        if let Some(down)=appearances.get(&BodyMotion {action:ActionMotion::DamageDown,index:0}) {
            let clip=assets.animation(&down.layers[down.body_layer])?;
            if let Some(frame)=clip.frames.last() && let Some((path,number))=&frame.image {
                let width=assets.sprite(path,*number)?.width.try_into()?;
                actor.runtime.resources.motions.down_width_left=Some([width,frame.bounds(assets,1.)?.left]);
            }
        }
        // 523DDB 调用 +398(0)，AD8030 再取该受击动作的第零帧，装备层不参与。
        if let Some(damage) = appearances.get(&BodyMotion {
            action: ActionMotion::Damage1,
            index: 0,
        }) {
            status::install_freeze_frame(
                assets, &mut actor.runtime.resources.statuses, &damage.layers[damage.body_layer], 1.,
            )?;
        }
        let waiting = &appearances[&BodyMotion {
            action: ActionMotion::Waiting,
            index: 0,
        }];
        let bounds = assets
            .animation(&waiting.layers[waiting.body_layer])?
            .frames[0]
            .bounds(assets, 1.)?;
        actor.runtime.install_waiting_bounds(bounds);
        let height = actor.runtime.height;
        actor
            .effects
            .body
            .prepare(assets.armor_resources()?, height);
        Ok(Self {
            spectrum: Default::default(),
            career: crate::appearance::career::Effects::load(assets, waiting.career)?,
            character,
            appearances,
            temporary_appearances:Default::default(),
            balloon: Default::default(),
        })
    }
    /// 本人和非控制队友按当前动作推进转职表现，不新增战斗对象或发送对等命令。
    pub(crate) fn advance_career(&mut self, actor: &mut PlayerCharacter, now: i32) -> Result<()> {
        let idle = GetCurrentAnimation(&actor.runtime.resources.motions).is_some_and(|(motion, _)|
            matches!(motion.action, ActionMotion::Waiting | ActionMotion::Rest));
        self.career.advance(
            &mut actor.particles,
            now,
            actor.runtime.position(),
            GetDirection(&actor.runtime.resources) == MovementDirection::Left,
            idle,
            actor.runtime.movement.directions[0],
        )?;
        Ok(())
    }
    /// 离屏绘制单个角色时没有地图排序循环，仍复用相同的显示粒子消费者。
    #[cfg(test)]
    pub fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
        actor: &PlayerCharacter,
        local: bool,
    ) -> Result<()> {
        self.draw_in_map(scene, assets, world, actor, local)?;
        for (index, p) in actor.particles.particles.iter().enumerate() {
            world.draw_particle(
                scene,
                assets,
                format!("action-test-particle-{}-{index}", self.character.slot),
                p,
                p.layer()?,
            )?;
        }
        Ok(())
    }

    /// 4A7300 和 4A6E70 的角色附层共用实例颜色、朝向和缩放，区分地面和身体锚点。
    pub(crate) fn draw_attachment(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        actor: &PlayerCharacter,
        index: usize,
        screen: [i32; 2],
    ) -> Result<()> {
        let effect = &actor.effects.animations[index];
        let mirrored = GetDirection(&actor.runtime.resources) == MovementDirection::Left;
        let [dx, dy] = effect.offset;
        let path = if let Some(variation) = effect.variation {
            assets.varied_animation(&effect.path, variation, &effect.path)?
        } else {
            effect.path.clone()
        };
        let id = scene.add_control(
            Control::new(
                format!("action-test-effect-{}-{index}", self.character.slot),
                [screen[0] + if mirrored { -dx } else { dx }, screen[1] + dy],
                Parameters::Animation { path },
            )?,
            assets,
        )?;
        scene.sync_game_animation(id, &effect.animation, mirrored, effect.scale)?;
        scene.states[id.index()].animation_alpha = effect.alpha;
        Ok(())
    }

    /// 4A7300 先画地面附层，4A6E70 只画其余附层和主动画。
    pub(crate) fn draw_object(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
        actor: &PlayerCharacter,
        object: &dnf_game::passive_object::PassiveObject,
        layer: Layer,
        ground: bool,
    ) -> Result<()> {
        let character = &self.character;
        // 64B220 的天眼位置已经是屏幕坐标，不随施法角色或镜头平移。
        if !ground {
            // 65BB49…65BBF6 在屏幕两端按相反锚点绘制 96 和 97；炮体仍按世界坐标绘制。
            for (n, bg) in object.ancient_background().iter().enumerate() {
                let id = scene.add_control(Control::new(
                    format!("ancient-trigger-{}-{}-{n}", character.slot, object.id), bg.offset,
                    Parameters::Animation { path: bg.path.clone() })?, assets)?;
                scene.sync_game_animation(id, &bg.clock, !object.motion.right, bg.scale)?;
                scene.states[id.index()].screen_placement =
                    Some(dnf_game::character::action_effects::ScreenPlacement::Point);
            }
            for (n, eye) in object.wave_eye_layers().enumerate() {
                let id = scene.add_control(
                    Control::new(
                        format!("wave-eye-{}-{}-{n}", character.slot, object.id),
                        eye.position,
                        Parameters::Animation { path: eye.path.clone() },
                    )?,
                    assets,
                )?;
                scene.sync_game_animation(id, &eye.animation, false, eye.scale)?;
                scene.states[id.index()].screen_placement = Some(eye.placement);
                scene.set_alpha(id, eye.alpha)?;
            }
        }
        let mut layers = object
            .attached
            .iter()
            .filter(|s| s.ground == ground)
            .map(|s| (s.layer, s.path.as_str(), &s.clock, false, s.offset, s.scale, None))
            .collect::<Vec<_>>();
        let thrown;
        if !ground && let Some(clock) = &object.animation {
            // 6B2E8B、6B2EB9 按投掷帧属性赋强化光效，单独排序每个装备层，消失阶段不再挂接。
            if let Some((item, upgrade, enhancement, kind)) = object.thrown_weapon() {
                thrown = assets.priest_weapon_layers(item, kind, object.animation_path())?;
                let level = upgrade & 31;
                let aura = (level != 0).then_some((level << 1) | u8::from(enhancement != 0));
                layers.extend(thrown.iter().map(|(order, path)|
                    (*order, path.as_str(), clock, false, [0; 2], 1., aura)));
            }
            layers.push((0, object.animation_path(), clock, true, [0; 2], 1., None));
        }
        layers.sort_by_key(|(order, ..)| *order);
        let start = scene.document().controls.len();
        let mut primary = None;
        // 4A74AC…4A74D2 的地面遍给 51BE50 传零高度倍率。主体跃起时阵图仍贴地。
        let mut anchor = object.position();
        if ground {
            anchor[2] = 0;
        }
        let [x, y] = world.screen_position(anchor, layer);
        let [ox,oy]=object.object_draw_offset();
        let (x,y)=(x+ox,y+oy);
        // 5F92B0 的两遍虚影各以地面原点投影，使用普通 IMG 的锚点、加色与水平朝向。
        let trails=|scene:&mut Scene,assets:&mut Assets,front:bool|->Result<()> {
            use dnf_pvf::ui::parameters::{Image,SpriteRef};
            let mut count=0;
            object.visit_frame_afterimages(front,|path,clock,pos,right,tint| {
                let id=scene.add_control(Control::new(
                    format!("object-afterimage-{}-{}-{front}-{count}",character.slot,object.id),
                    world.screen_position(pos,layer),Parameters::Animation{path:path.to_owned()})?,assets)?;
                scene.sync_game_animation(id,clock,!right,object.body_scale())?;
                scene.states[id.index()].animation_dodge=Some(tint);
                count+=1;
                Ok(())
            })?;
            for (n,(image,[dx,dy])) in object.shower_images(actor.runtime.resources.now_ms,front).enumerate() {
                let [x,y,_]=object.position();
                let [x,y]=world.screen_position([x,y,0],layer);
                let sprite=SpriteRef{path:"character/mage/effect/elementalshower/dummy.img".into(),frame:image as i32};
                let id=scene.add_control(Control::new(format!("elemental-shower-{}-{}-{front}-{n}",character.slot,object.id),
                    [x+dx,y+dy],Parameters::Image(Image{sprite,effect:2}))?,assets)?;
                scene.sprite_styles.insert(id.index(),SpriteStyle{scale:[if object.motion.right{1.}else{-1.},1.],
                    effect:2,..Default::default()});
            }
            Ok(())
        };
        // 6A0680、6A03C0 按光线落点分前后两遍。549050 的横边使用当前宽屏视口。
        let beams = |scene: &mut Scene, assets: &mut Assets, front: bool| {
            object.draw_apocalypse_beams(ground, front, |n, path, clock, [dx, dy], bottom| {
                let point = [x + dx, y + dy];
                let id = scene.add_control(Control::new(
                    format!("priest-apocalypse-{}-{}-{n}", character.slot, object.id), point,
                    Parameters::Animation {path: path.to_owned()})?, assets)?;
                if let Some(edge) = bottom {
                    let view = world.screen_view();
                    scene.set_clip(id, Some([view.left-point[0], -point[1], view.width,
                        (y+edge).clamp(0, crate::town::mobile::HEIGHT)]))?;
                }
                scene.sync_game_animation(id, clock, false, 1.)?;
                Ok(())
            })
        };
        if !ground {trails(scene,assets,false)?; beams(scene, assets, false)?;}
        for (n, (order, path, clock, main, [dx, dy], scale, aura)) in layers.into_iter().enumerate() {
            // 6715DC、671620 在屏幕空间裁到目标半身高度，AD9230 的镜像参数为零。
            let g3=object.g3_layer(clock);
            if matches!(g3,Some((_,_,false))){continue;}
            let driver = object.driver_visual(path, actor.runtime.resources.now_ms);
            let dy = dy + driver.map_or(0, |(_, _, _, y)| y);
            let point=match g3 {
                Some((aim,false,_))=>world.screen_position(aim,layer),
                _=>[x+if object.motion.right{dx}else{-dx},y+dy],
            };
            let id = scene.add_control(
                Control::new(
                    if ground {
                        format!("action-test-object-{}-{}-ground-{n}", character.slot, object.id)
                    } else {
                        format!("action-test-object-{}-{}-{n}", character.slot, object.id)
                    },
                    point,
                    Parameters::Animation {
                        path: path.to_owned(),
                    },
                )?,
                assets,
            )?;
            scene.states[id.index()].weapon_attribute = aura;
            // 674024…67408B 拳伸过裂口才能显示。保留原裁剪起点，视口边缘取当前宽屏画布。
            if let Some(edge) = object.gaebolg_clip(order) {
                let view = world.screen_view();
                let right = object.motion.right;
                let origin = x + if right { dx } else { -dx };
                let cut = (origin + if right { edge } else { -edge }).clamp(view.left, view.left + view.width);
                let (left, width) = if right { (cut, view.left + view.width - cut) } else { (view.left, cut - view.left) };
                scene.set_clip(id, Some([left - origin, -y - dy, width, crate::town::mobile::HEIGHT]))?;
            }
            let beam;
            let clock = if let Some((aim, true, _)) = g3 {
                let [tx, ty] = world.screen_position(aim, layer);
                let view = world.screen_view();
                scene.set_clip(id, Some([view.left - x, -y, view.width, ty.max(0)]))?;
                let mut rotated = clock.clone();
                SetfRotateAngle(&mut rotated, dnf_game::global::math::Atan2((y - ty) as f32, (tx - x) as f32));
                beam = rotated;
                &beam
            }else{clock};
            // 67E49D、667E91 对 AD79D0 只给出 alpha 掩码，动画原色由公共绘制器保留。
            if let Some(alpha) = object.layer_alpha(main, path) {
                scene.states[id.index()].animation_alpha = Some(alpha);
            }
            if let Some(alpha) = object.ghost_alpha(clock, actor.runtime.resources.now_ms) {
                scene.states[id.index()].animation_alpha = Some(alpha);
            }
            if let Some(alpha) = object.grand_wave_alpha(actor.runtime.resources.now_ms) {
                scene.states[id.index()].animation_alpha = Some(alpha);
            }
            if let Some(alpha)=object.spin_alpha(order,actor.runtime.resources.now_ms) {
                scene.states[id.index()].animation_alpha=Some(alpha);
            }
            if let Some((_, rgb, alpha, _)) = driver {
                scene.states[id.index()].animation_rgb = rgb.map(|value| value.map(Some));
                scene.states[id.index()].animation_alpha = alpha;
            }
            scene.sync_game_animation(
                id,
                clock,
                g3.is_none() && !clock.ignore_parent_direction && !object.motion.right,
                if let Some((scale, _, _, _)) = driver {
                    scale
                } else if main {
                    object.body_scale()
                } else if ground && let Some(scale) = object.field_scale() {
                    scale
                } else {
                    scale * object.layer_scale(order)
                },
            )?;
            // 64F6D0、64F7D0 直接改主体 ANI 的透明度，定点登记的物件也能有独立消失阶段。
            if object.particle.is_some() || (main && object.motion.alpha != 1.) {
                scene.set_alpha(id, object.motion.opacity())?;
            }
            if main {
                scene.states[id.index()].animation_color = object.layer_color(true);
                scene.states[id.index()].animation_overlay = object.cloud_flash()
                    .or_else(|| object.g0_assembly_overlay(actor.runtime.resources.now_ms));
                primary = Some(id);
            } else if let Some(color)=object.layer_color(false) {
                scene.states[id.index()].animation_color = Some(color);
            }
            if let Some(overlay)=scene.contact_overlay(object.local_identity()){
                scene.states[id.index()].animation_overlay=Some(overlay);
            }
        }
        beams(scene, assets, true)?;
        if !ground {trails(scene,assets,true)?;}
        // 6BE4F0 的前景纯色重绘仍使用同一 ANI、朝向、锚点和比例，不创建第二份命中对象。
        if !ground && let Some(color) = object.native_overlay() && let Some(clock) = &object.animation {
            let id = scene.add_control(Control::new(
                format!("native-object-overlay-{}-{}",character.slot,object.id),[x,y],
                Parameters::Animation {path:object.animation_path().to_owned()},
            )?,assets)?;
            scene.sync_game_animation(id,clock,!object.motion.right,object.body_scale())?;
            scene.states[id.index()].animation_color = Some(color);
            if object.particle.is_some() { scene.set_alpha(id,object.motion.opacity())?; }
        }
        {
            let mut draw_tail=|n:usize,frame:&dnf_game::passive_object::WorldAnimation| {
                let id=scene.add_control(Control::new(
                    format!("native-tail-{}-{}-{n}",character.slot,object.id),world.screen_position(frame.position,layer),
                    Parameters::Animation{path:frame.path.to_owned()},
                )?,assets)?;
                scene.sync_game_animation(id,&frame.animation,false,frame.scale)?;
                if let Some(alpha)=frame.alpha {scene.set_alpha(id,alpha)?;}
                Ok(())
            };
            // 4A771B → 6A0B99、6A0BB9。落点与对应的 CNDrawTail 都属于地面回调。
            if ground {
                object.draw_apocalypse_tails(actor.runtime.resources.now_ms, &mut draw_tail)?;
            } else {
                object.draw_native_tail(actor.particles.quality,actor.runtime.resources.now_ms,&mut draw_tail)?;
                object.draw_g0_tail(actor.particles.quality,actor.runtime.resources.now_ms,&mut draw_tail)?;
                object.draw_piercing_trail(actor.particles.quality,actor.runtime.resources.now_ms,&mut draw_tail)?;
                object.draw_twin_footprint(actor.runtime.resources.now_ms,&mut draw_tail)?;
                object.draw_stinger_footprint(actor.particles.quality,actor.runtime.resources.now_ms,&mut draw_tail)?;
                object.draw_spiral_tail(actor.runtime.position(),actor.particles.quality,actor.runtime.resources.now_ms,draw_tail)?;
            }
        }
        // 67E940 先绘制物件，再仅为当前控制席显示准星外盖与弹药条。
        if !ground
            && IsMyControlObject(&actor.runtime)
            && let Some(hud) = object.sniping_hud()
        {
            at_spitfire_hud::draw(scene, assets, [x, y], hud)?;
        }
        let definition = &object.definition;
        if let Some(alpha) = world
            .object_scene
            .observer_alpha(definition.document.observer_alpha)
        {
            for layer in start..scene.document().controls.len() {
                scene.states[layer].animation_alpha = Some(alpha);
            }
        } else if let Some(primary) = primary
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
        Ok(())
    }

    /// 精灵消失动作属于场地。房主处于擂台替补或观察席时也要完成动画。
    pub(crate) fn draw_map_animations(
        &self, scene: &mut Scene, assets: &mut Assets, world: &MapScene, actor: &PlayerCharacter,
    ) -> Result<()> {
        for (i, (position, animation, color)) in actor.objects.map_animations.iter().enumerate() {
            let id = scene.add_control(Control::new(
                format!("object-effect-{}-{i}", self.character.slot),
                world.screen_position(*position, Layer::Normal),
                Parameters::Animation { path: animation.path.clone() },
            )?, assets)?;
            scene.sync_game_animation(id, &animation.clock, false, 1.)?;
            scene.states[id.index()].animation_color = *color;
        }
        Ok(())
    }

    /// 当前临时装备和独立动作的外观按修订号缓存，绘制与测量使用同一份主体。
    fn prepare_current_appearance(&self, assets: &mut Assets, actor: &PlayerCharacter) -> Result<()> {
        let temporary=&actor.runtime.resources.motions.temporary_equipment;
        if self.temporary_appearances.borrow().as_ref().is_none_or(|(revision,_)|*revision!=temporary.revision()) {
            let appearances=self.appearances.iter().map(|(&key,appearance)| {
                let current = if actor.runtime.resources.motions.independent_layers(key).is_some() {
                    appearance.clone()
                } else {
                    appearance.with_temporary_equipment(assets,temporary,key)?
                };
                Ok((key, current))
            }).collect::<Result<_>>()?;
            *self.temporary_appearances.borrow_mut()=Some((temporary.revision(),appearances));
        }
        Ok(())
    }

    /// 66B91D…66BA48 只取主体，排除武器和装备附层。没有图像的动作不参与选敌。
    pub(crate) fn measure_current_body(&self, assets: &mut Assets, actor: &mut PlayerCharacter) -> Result<()> {
        self.prepare_current_appearance(assets, actor)?;
        let cache = self.temporary_appearances.borrow();
        let motions = &mut actor.runtime.resources.motions;
        let mut bounds = None;
        if let Some((motion, clock)) = GetCurrentAnimation(motions)
            && let Some(i) = GetAnimationFrameIndex(clock)
            && let Some(body) = cache.as_ref().and_then(|(_, layers)| layers.get(&motion))
            && let Some(frame) = assets.animation(&body.layers[body.body_layer])?.frames.get(i)
            && frame.image.is_some()
        {
            bounds = Some(frame.bounds(assets, 1.)?);
        }
        motions.install_current_bounds(bounds);
        Ok(())
    }

    /// 地图场景按角色脚底插入主体和装备，粒子按各自的图层和位置单独排序。
    pub fn draw_in_map(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
        actor: &PlayerCharacter,
        local: bool,
    ) -> Result<()> {
        self.draw_in_map_body(scene, assets, world, actor, local, false).map(|_| ())
    }

    /// 返回实际提交的主体与穿戴层范围，酒馆用它参与公共角色拾取和描边。
    pub(crate) fn draw_in_map_body(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
        actor: &PlayerCharacter,
        local: bool,
        unsummoning: bool,
    ) -> Result<crate::town::TownBody> {
        let character = &self.character;
        self.prepare_current_appearance(assets, actor)?;
        let cache=self.temporary_appearances.borrow();
        let appearances=&cache.as_ref().context("missing temporary equipment composition")?.1;
        let screen = world.screen_position(actor.runtime.position(), Layer::Normal);
        if let Some(layer) = &actor.effects.mono_layer {
            let alpha = layer.alpha(|| world.in_view_with_margin(layer.origin,layer.margin), actor.runtime.resources.now_ms);
            if alpha != 0 {
                scene.mono_layers.push((layer.layer.draw_order(), layer.frame, alpha));
            }
        }
        for flash in actor.effects.visible_flashes(|origin| crate::global::draw::IsInScreenCollisionObject(world, origin))
            .chain(actor.objects.instances.iter().flat_map(|o|o.judgement_flashes()))
            .chain(actor.objects.instances.iter().flat_map(|o|o.apocalypse_flashes())) {
            if let Some(rgba) = flash.sample(actor.runtime.resources.now_ms)
                && rgba[3] != 0
            {
                scene.flashes.push((flash.layer.draw_order(), flash.effect, rgba));
            }
        }
        let mirrored = GetDirection(&actor.runtime.resources) == MovementDirection::Left;
        let (motion, clock) =
            GetCurrentAnimation(&actor.runtime.resources.motions).context("actor body missing")?;
        let appearance = appearances
            .get(&motion)
            .context("actor appearance missing")?;
        let luminous=actor.runtime.resources.motions.independent_layers(motion)
            .and_then(|_|actor.bellatrix_alpha());
        let combo_overlay=actor.combo_mastery_overlay();
        let bellatrix_warning=actor.bellatrix_warning();
        // 706391、7063B7 的两件附层与当前 EQU 共用排序，保留各自的暂停和淡出时钟。
        let equipment_slots = actor.equipment_animation_slots();
        let inserted = equipment_slots.clone().filter(|&i| actor.effects.animations[i].attached).collect::<Vec<_>>();
        let composed = (!inserted.is_empty()).then(|| appearance.merge_layers(inserted.iter().map(|&i| {
            let layer = &actor.effects.animations[i];
            (layer.layer, layer.path.clone(), false)
        }).collect()));
        let appearance = composed.as_ref().map_or(appearance, |(a,_)|a);
        // 880430、5BA150、5E09B0 共用 AD8BD0 的装备与主体层，幻影另按延迟帧的 Y 排在本体前后。
        let draw_trails = |scene:&mut Scene, assets:&mut Assets, back:bool| -> Result<()> {
            let boxers = actor.effects.shadow_boxers.iter().filter(|(frame,_)|
                (actor.shadow_boxer_opening() || frame.position[1] <= GetYPos(&actor.runtime)) == back
            ).map(|(frame,body)|(frame,Some(body)));
            let trails = actor.effects.afterimages.iter()
                .chain(actor.effects.frame_afterimages.iter().flat_map(|f|f.visible(&actor.runtime)))
                .filter(|_| back && actor.particles.quality >= 1).map(|frame|(frame,None));
            for (n,(trail,body)) in trails.chain(boxers).enumerate() {
                let Some(tint) = trail.color(actor.runtime.resources.now_ms) else {
                    continue;
                };
                let source = appearances.get(&trail.motion).context("afterimage appearance missing")?;
                let at = world.screen_position(trail.position, Layer::Normal);
                // 5BA313 中档只提交主体一帧，高档走 AD8BD0，按负层、主体和非负层递归。
                let mut paths = Vec::new();
                if actor.particles.quality >= 2 {
                    let mut layers = trail.layers.iter().peekable();
                    while let Some((_, path, variation)) = layers.next_if(|l| l.0 < 0) {
                        paths.push(assets.varied_animation(path, *variation, path)?);
                    }
                    paths.extend(source.layers.iter().enumerate().filter_map(|(i,path)|{
                        (!(!actor.runtime.resources.motions.isCarryWeapon() && source.weapon_layers.contains(&i))).then(||path.clone())
                    }));
                    for (_, path, variation) in layers {
                        paths.push(assets.varied_animation(path, *variation, path)?);
                    }
                } else {
                    paths.push(source.layers[source.body_layer].clone());
                }
                for (i, path) in paths.into_iter().enumerate() {
                    let id = scene.add_control(Control::new(
                        format!("actor-afterimage-{}-{back}-{n}-{i}", character.slot),
                        at,
                        Parameters::Animation { path },
                    )?, assets)?;
                    scene.sync_game_layer(id, &trail.clock, trail.mirrored, 1.)?;
                    scene.states[id.index()].animation_dodge = Some(tint);
                }
                if let Some(body)=body {
                    let id=scene.add_control(Control::new(
                        format!("actor-shadow-boxer-{}-{back}-{n}",character.slot), at,
                        Parameters::Animation { path: "character/priest/effect/animation/shadowboxer/body.ani".into() },
                    )?,assets)?;
                    scene.sync_game_animation(id,body,trail.mirrored,1.)?;
                }
            }
            Ok(())
        };
        draw_trails(scene,assets,true)?;
        // 状态的后层和前层不能插入装备与主体的连续层索引。
        let draw_status = |scene: &mut Scene, assets: &mut Assets, body: Option<usize>| -> Result<()> {
            let projection = status::Projection {
                screen,
                height: actor.runtime.height,
                z: GetZPos(&actor.runtime),
                mirrored,
                damage: GetState(&actor.runtime.action) == dnf_game::character::state::CharacterState::Damage,
                alpha: 255,
            };
            let layers = actor
                .runtime
                .resources
                .statuses
                .layers()
                .chain(actor.runtime.appendages.layers());
            for (index, layer) in layers.enumerate() {
                if layer.back != body.is_none() {
                    continue;
                }
                projection.draw(scene, assets, format!("actor-status-{}-{index}", character.slot),
                    layer, body.filter(|_| GetAnimationFrameIndex(clock).is_some()))?;
            }
            Ok(())
        };
        // +104 的负层在角色背后，同层保持原挂接顺序。
        let mut attached = actor.effects.animations.iter().enumerate()
            .filter(|(i, effect)| effect.attached && !effect.ground && !equipment_slots.contains(i)).collect::<Vec<_>>();
        attached.sort_by_key(|(_, effect)| effect.layer);
        let draw_attached = |scene: &mut Scene, assets: &mut Assets, body_start: Option<usize>| -> Result<()> {
            let back = body_start.is_none();
            // 77E039、5CA830 偏移取自投影坐标，方向反转时文字不镜像。
            for (index, effect) in actor.effects.status_layers.iter().enumerate() {
                if !effect.attached || (effect.layer < 0) != back { continue; }
                let id = scene.add_control(Control::new(
                    format!("actor-status-layer-{}-{index}", character.slot),
                    [screen[0] + effect.offset[0], screen[1] + effect.offset[1]],
                    Parameters::Animation { path: effect.path.clone() },
                )?, assets)?;
                scene.sync_game_animation(id, &effect.animation, false, effect.scale)?;
                scene.states[id.index()].animation_alpha = effect.alpha;
            }
            for &(index, effect) in &attached {
                if (effect.layer < 0) != back {
                    continue;
                }
                // 5C456B 的整套外观重绘先于对应的前景 ANI，不能覆盖原武器着色。
                if let Some(start) = body_start
                    && let Some((slot, rgba)) = actor.effects.body_pass
                    && slot == index
                {
                    scene.actor_effects.insert(scene.states.len(), BodyEffects {
                        radial_dodge: None,
                        armor: None,
                        invincible: None,
                        outline: None,
                        cancel: None,
                        redraw: Some((start, rgba)),
                        layers: appearance.layers.len(),
                        body: appearance.body_layer,
                    });
                }
                self.draw_attachment(scene, assets, actor, index, screen)?;
            }
            Ok(())
        };
        // 4A6FCA、4A72BE 在主体前后各绘制一次对应的层，保留相同的对象索引和时钟。
        let draw_stationary = |scene: &mut Scene, assets: &mut Assets, back: bool| -> Result<()> {
            // 5AE850、5BAC10 依受体和绘制趟次提交，层位置及独立时钟由游戏更新。
            for (index, (visual, flip)) in actor.runtime.common_skills.blessing_visuals(back).map(|v|(v,false))
                .chain(actor.runtime.common_skills.oriented_protection_visuals(back, mirrored))
                .chain(actor.awakening_visuals(back).map(|v|(v,false))).enumerate() {
                scene.add_oriented_common_visual(assets, world,
                    format!("blessing-{}-{back}-{index}", character.slot), actor.runtime.position(), visual, flip)?;
            }
            // 5D19D0 与 5D1B40 共用角色附加对象的两趟绘制。直接借用装备帧的 IMG，禁止更改共享 ANI。
            let mut guns = actor.desperado_guns(back).peekable();
            if guns.peek().is_some()
                && let Some(layer) = appearances.get(&BodyMotion { action: ActionMotion::Waiting, index: 0 })
                && let Some((image, attribute)) = layer.weapon_frame(assets, 12)?
            {
                for (index, position, path, clock, red) in guns {
                    let id = scene.add_control(Control::new(
                        format!("desperado-gun-{}-{index}", character.slot),
                        world.screen_position(position, Layer::Normal),
                        Parameters::Animation { path: path.into() },
                    )?, assets)?;
                    scene.sync_game_animation(id, &clock, false, 1.)?;
                    scene.players[id.index()].as_mut().context("missing gun clock")?.image_override = Some(image.clone());
                    scene.states[id.index()].weapon_attribute = attribute;
                    if red {
                        scene.states[id.index()].animation_overlay = Some((2, [255, 0, 0, 255]));
                    }
                }
            }
            for (index,(effect,alpha,scale)) in actor.effects.stationary.iter().map(|e|(e,None))
                .chain(actor.effects.attached_flying()).map(|(e,alpha)|(e,alpha,1.))
                .chain(actor.runtime.cursor_effects().map(|e|(e,None,actor.runtime.cursor_scale()))).enumerate() {
                if effect.behind_body != back { continue; }
                let at=world.screen_position(effect.position,Layer::Normal);
                let path = assets.varied_animation(&effect.path, effect.variation, &effect.path)?;
                let id = scene.add_control(Control::new(
                    format!("stationary-{}-{index}", character.slot),
                    at,
                    Parameters::Animation {path},
                )?,assets)?;
                scene.sync_game_animation(id, &effect.animation, effect.mirrored, scale)?;
                if let Some(alpha)=alpha {scene.states[id.index()].animation_alpha=Some(alpha);}
                if effect.clip_ground {
                    // 643C21..643C99 只画地面线以上的两个剑身图层。
                    let view = world.screen_view();
                    scene.set_clip(id, Some([view.left - at[0], -at[1], view.width, at[1].max(0)]))?;
                }
            }
            Ok(())
        };
        draw_stationary(scene, assets, true)?;
        draw_status(scene, assets, None)?;
        draw_attached(scene, assets, None)?;
        let prefix = format!("actor-{}", character.slot);
        self.career.draw(scene, assets, &prefix, screen, mirrored, true)?;
        let first = scene.document().controls.len();
        // 4A71FF、4A7213 只修正主体各层的提交坐标，不改变地图、碰撞或技能对象位置。
        let body = [screen[0] + actor.skill_environment.failure_motion.x, screen[1]];
        appearance.add(scene, assets, character, body, false, false)?;
        scene.shadows.register(first..scene.states.len(), appearance.body_layer, screen, actor.runtime.position());
        // 5B7F80、5B78C0 仅对当前武器附加层写入首个有效覆盖，不替换已有动作着色。
        let resources = &actor.runtime.resources;
        // 77BF70 调 AD79D0 时只写透明度，与 5B65F0 的覆盖图层分别取值。
        let weapon_alpha = resources.weapon_colors.iter().rev()
            .find_map(|e| e.alpha(resources.now_ms, actor.getWeaponSubType()));
        // 5E383B 先写武器色，5E38EA、5E3913 在闪光帧覆写主体及全部子层的同一 +12C。
        let striking_overlay = actor.runtime.common_skills.blessing_overlay();
        let weapon_color = resources
            .enchantments
            .iter()
            .find_map(|e| e.color(resources.now_ms))
            .map(|(mode,color)|(mode,color,true))
            .or_else(||striking_overlay.map(|(mode,color)|(mode,color,true)))
            .or_else(||resources.weapon_attack_color(actor.getWeaponSubType()))
            .or_else(||resources.weapon_colors.iter().find_map(|e|e.render(resources.now_ms,actor.getWeaponSubType())));
        let shadow_boxer_overlay = actor.shadow_boxer_overlay();
        let blessing_overlay = striking_overlay
            .or_else(|| actor.runtime.common_skills.protection_overlay());
        for number in 0..appearance.layers.len() {
            let id = ControlId(first + number);
            let color = actor
                .effects
                .action_color
                .and_then(|v| v.sample(actor.skill_environment.now_ms));
            if let Some((_,indices))=&composed && let Some(i)=indices.iter().position(|&n|n==number) {
                let layer = &actor.effects.animations[inserted[i]];
                scene.sync_game_animation(id,&layer.animation,mirrored,layer.scale)?;
                scene.states[id.index()].animation_alpha = layer.alpha;
            } else if number==appearance.body_layer {
                scene.sync_game_animation(id,clock,mirrored,color.map_or(1.,|v|v.1))?;
            } else {
                scene.sync_equipment_layer(id,assets,clock,mirrored,color.map_or(1.,|v|v.1))?;
            }
            if !actor.runtime.resources.motions.isCarryWeapon() && appearance.weapon_layers.contains(&number) {
                SetVisibleControl(scene, id, false)?;
            }
            // 4A4B30 → AD79D0 只修改 ARGB 的指定通道，保留贴图及原图形效果。
            scene.states[id.index()].animation_color = color
                .filter(|_|actor.effects.action_color.is_some_and(|c|c.has_color())).map(|v| v.0);
            if scene.states[id.index()].animation_color.is_none() {
                scene.states[id.index()].animation_rgb = actor.effects.motion_color
                    .filter(|[_, g, b, _]| (*g, *b) != (255, 255))
                    .map(|[_, g, b, _]| [None, Some(g), Some(b)]);
            }
            let weapon = if color.is_none() && appearance.weapon_layers.contains(&number) {
                weapon_color
            } else { None };
            // 7309F1 仅排除首帧图形效果为 2 的附层。755FDE 的到期预警只提交当前主体。
            let combo = if combo_overlay.is_some() && number != appearance.body_layer {
                let layer=assets.animation(&appearance.layers[number])?;
                combo_overlay.filter(|_| layer.frames.first().is_some_and(|frame|frame.effect!=2))
            } else { combo_overlay };
            scene.states[id.index()].animation_overlay_monochrome=weapon.is_none_or(|(_,_,monochrome)|monochrome);
            scene.states[id.index()].animation_overlay = actor.runtime.network_identity.and_then(|target|scene.contact_overlay(target))
                .or_else(||weapon.map(|(mode,color,_)|(mode,color))).or(actor.effects.body_overlay)
                .or(shadow_boxer_overlay)
                .or(blessing_overlay)
                .or(combo)
                .or_else(||(number==appearance.body_layer).then_some(bellatrix_warning).flatten())
                .or_else(||(number==appearance.body_layer).then(||actor.white_tiger_overlay()).flatten())
                .or_else(||(number==appearance.body_layer).then(||actor.fire_bomb.as_ref().and_then(|b|b.body_overlay())).flatten());
            if let Some(alpha) = weapon_alpha && appearance.weapon_layers.contains(&number) {
                scene.states[id.index()].animation_alpha = Some(alpha);
            }
            if number!=appearance.body_layer && let Some(alpha)=luminous {
                scene.states[id.index()].animation_alpha=Some(alpha);
            } else if let Some(alpha) = actor.effects.equipment_alpha {
                scene.set_alpha(id, alpha)?;
            } else if let Some(alpha) = actor.runtime.common_skills.protection_alpha() {
                // 4BE277 → 4A4B30 → AD79D0 递归覆盖主体和穿戴层，保留原颜色及图形效果。
                scene.states[id.index()].animation_alpha = Some(alpha);
            }
            if local && number == appearance.body_layer {
                scene.local_body = Some((id, actor.runtime.position()));
            }
        }
        let now = GetObjectTime(&actor.runtime);
        // 4C9FA9 在角色可见层之后绘制。最上层可能正是已卸下的武器，控件循环会跳过它。
        if let Some(mut trail) = Spectrum::battle(appearance, first, actor, &self.spectrum)
            && let Some(last) = (first..first + appearance.layers.len()).rev()
                .find(|&i| scene.states[i].visible)
        {
            trail.time = Some(now);
            scene.spectra.insert(last, trail);
        }
        self.career.draw(scene, assets, &prefix, screen, mirrored, false)?;
        draw_status(scene, assets, Some(first + appearance.body_layer))?;
        let effects = &actor.effects.body;
        let cancel = effects
            .cancel_frame(GetObjectTime(&actor.runtime))
            .filter(|c| c.alpha != 0);
        // APC 解除召唤也会关闭交互开关，此时只保留原退场渐隐。
        let invincible = if unsummoning { None } else { actor.runtime.invincible_brightness() };
        if effects.armor.is_some() || invincible.is_some() || cancel.is_some() || effects.radial_dodge.is_some() {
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
                    radial_dodge: effects.radial_dodge.map(|(d, a)| (d, a, actor.particles.quality >= 2)),
                    invincible,
                    outline: None,
                    cancel,
                    redraw: None,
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
            .filter(|effect| !effect.independent)
            .chain(actor.wave_visuals())
            .chain(actor.objects.emp_bomb_tails())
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
            world.draw_world_animation(scene,assets,effect,&format!("actor-effect-{}-{index}",character.slot))?;
        }
        self.draw_map_animations(scene, assets, world, actor)?;
        for (index, tail) in actor.effects.tails.iter().enumerate() {
            for (n, (slot, alpha, position)) in tail.samples().enumerate() {
                let at = world.screen_position(position, Layer::Normal);
                let path = actor.effects.animations[slot].path.clone();
                let id = scene.add_control(
                    Control::new(
                        format!("tail-{}-{index}-{n}", character.slot),
                        at,
                        Parameters::Animation { path },
                    )?,
                    assets,
                )?;
                scene.states[id.index()].animation_alpha = Some(alpha);
            }
        }
        draw_stationary(scene, assets, false)?;
        for (index, effect) in actor.effects.following.iter()
            .chain(actor.effects.recovery.iter().map(|v| &v.effect)).enumerate() {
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
        for (index, effect) in actor.runtime.common_skills.visuals().enumerate() {
            scene.add_common_visual(
                assets,
                world,
                format!("common-skill-{}-{index}", character.slot),
                actor.runtime.position(),
                effect,
            )?;
        }
        if let Some(bomb)=&actor.fire_bomb {
            for (index,effect) in bomb.visuals(actor.runtime.height,actor.runtime.resources.now_ms).iter().enumerate() {
                let base=actor.runtime.position();
                let position=std::array::from_fn(|i|base[i]+effect.offset[i]);
                let id=scene.add_control(Control::new(format!("fire-bomb-{}-{index}",character.slot),world.screen_position(position,Layer::Normal),Parameters::Animation{path:effect.path.into()})?,assets)?;
                scene.sync_game_animation(id,&effect.clock,false,1.)?;
                scene.states[id.index()].animation_alpha=Some(effect.alpha);
                if effect.dodge {scene.states[id.index()].animation_dodge=Some([255,255,255,effect.alpha]);}
            }
        }
        draw_attached(scene, assets, Some(first))?;
        draw_trails(scene, assets, false)?;
        // 77DF34 同一 ANI 按每个采样点各自的帧和缩放提交，镜像只影响横向坐标。
        for (n, sample) in actor.effects.repeated.iter().enumerate() {
            let fx = &actor.effects.animations[sample.slot];
            let [x,y] = sample.offset;
            let id=scene.add_control(Control::new(format!("actor-repeat-{}-{n}", character.slot),
                [screen[0]+if mirrored {-x} else {x},screen[1]+y],
                Parameters::Animation { path:fx.path.clone() })?,assets)?;
            scene.sync_game_animation(id,&fx.animation,mirrored,sample.scale)?;
            scene.seek_animation(id,sample.frame)?;
            scene.set_alpha(id,sample.alpha)?;
        }
        appearance.draw_title(
            scene,
            assets,
            &format!("actor-{}", character.slot),
            screen,
            actor.runtime.height,
            Some(now),
        )?;
        if let Some(width) = actor.runtime.casting_gauge_width() {
            Self::draw_casting_gauge(&format!("appearance-{}-{}",self.character.slot,self.character.name),scene, assets, screen, actor.runtime.height, width)?;
        }
        Ok(crate::town::TownBody {
            actor: character.slot,
            body: scene.id(first + appearance.body_layer)?,
            first,
            end: first + appearance.layers.len(),
        })
    }
}

/// 4C9B40、4C9D80 保留各残影层当前帧，图片仍归公共资源缓存。
struct WeaponFrame {
    slot: u8,
    priority: i32,
    number: usize,
    visual: Frame,
    position: [i32; 3],
    mirrored: bool,
    start: i32,
    life: i32,
    color: [u8; 4],
}
type History = std::sync::Arc<std::sync::Mutex<Vec<WeaponFrame>>>;
pub(crate) struct Spectrum {
    pub(crate) actor: Option<u16>,
    history: History,
    time: Option<i32>,
    body: usize,
    layers: Vec<crate::appearance::SpectrumLayer>,
    position: [i32; 3],
}
impl Spectrum {
    /// 4B6A4F、4C9FA9 的城镇和地下城共用同一层选择及帧去重逻辑。
    pub(crate) fn new(
        a: &AppearanceMotion,
        first: usize,
        position: [i32; 3],
        actor: Option<u16>,
    ) -> Option<Self> {
        // 4B6A7E 城镇只为剑魂额外采样转职装备 17h。
        let slots: &[u8] = if actor.is_some() && a.career == Some((0, 1)) {
            &[9, 0x17]
        } else {
            &[9]
        };
        Self::sample(a, first, position, actor, slots, None)
    }

    /// 4C9FC7 提交武器层。75A92A…75A950 在蓝拳离手时以 +2C04 提交转职装备层。
    fn battle(
        a: &AppearanceMotion,
        first: usize,
        actor: &PlayerCharacter,
        history: &History,
    ) -> Option<Self> {
        let slots: &[u8] = if actor.runtime.resources.motions.isCarryWeapon() {
            &[9]
        } else if a.career == Some((4, 2)) {
            &[0x17]
        } else {
            &[]
        };
        Self::sample(a, first, actor.runtime.position(), None, slots, Some(history))
    }

    /// 4C9FA9 先画 +218C 的旧记录。新动作没有可用层时仍让已保存的残影按原寿命消失。
    fn sample(
        a: &AppearanceMotion,
        first: usize,
        position: [i32; 3],
        actor: Option<u16>,
        slots: &[u8],
        history: Option<&History>,
    ) -> Option<Self> {
        let mut layers = a.spectra.iter().copied()
            .filter(|layer| slots.contains(&layer.slot)).collect::<Vec<_>>();
        if layers.is_empty() && history.is_none_or(|h| h.lock().expect("spectrum history").is_empty()) {
            return None;
        }
        for layer in &mut layers {
            layer.index += first;
        }
        Some(Self {
            actor,
            history: history.cloned().unwrap_or_default(),
            time: None,
            body: first + a.body_layer,
            layers,
            position,
        })
    }
    /// 地图控件重排时只继承同一城镇角色的历史，地下城由 ActorView 持有。
    pub(crate) fn inherit(&mut self, old: &Scene) {
        if self.actor.is_some()
            && let Some(prev) = old.spectra.values().find(|s| s.actor == self.actor)
        {
            self.history = prev.history.clone();
        }
    }
    /// 在最后一层之后先显示已有快照，再按实际主体帧决定是否记录。旧世界坐标使用当前相机。
    pub(crate) fn draw(
        &self,
        scene: &Scene,
        assets: &mut Assets,
        canvas: &mut Canvas,
    ) -> Result<()> {
        let now = self.time.unwrap_or(scene.elapsed_ms as i32);
        let [x, y] = scene.states[self.body].position;
        let [cx, cy, cz] = self.position;
        let mut history = self.history.lock().expect("spectrum history");
        history.retain(|s| (0..=s.life).contains(&now.wrapping_sub(s.start)));
        let number = scene.players[self.body]
            .as_ref()
            .context("missing body")?
            .state
            .frame;
        for old in history.iter() {
            // 4C9B40先画旧记录，4C9D80随后采样。同一时刻重复绘制不能提前显示本轮刚存的当前帧；
            // 同时刻的其它主体帧仍属于旧记录，保留其合法age0和原淡出公式。
            if old.start==now && old.number==number
                && self.layers.iter().any(|l|l.slot==old.slot && l.priority==old.priority) {continue;}
            let mut color = old.color;
            let elapsed = now.wrapping_sub(old.start);
            color[3] =
                (f64::from(color[3]) * f64::from(old.life - elapsed) / f64::from(old.life)) as u8;
            let [ox, oy, oz] = old.position;
            draw_silhouette(
                &old.visual,
                old.visual.image.as_ref(),
                assets,
                canvas,
                [x + ox - cx, y + oy - cy - oz + cz],
                old.mirrored,
                Silhouette::Spectrum(color),
            )?;
        }
        for &crate::appearance::SpectrumLayer {
            slot,
            priority,
            index,
            color,
            life,
        } in &self.layers
        {
            if !scene.states[index].visible {
                continue;
            }
            if history
                .iter()
                .rev()
                .find(|v| v.slot == slot && v.priority == priority)
                .is_some_and(|v| v.number == number)
            {
                continue;
            }
            let mut visual = scene.players[index]
                .as_ref()
                .context("missing spectrum layer")?
                .visual();
            let mirrored = scene.mirrored_animations.contains(&index);
            if mirrored {
                visual.rotation = -visual.rotation;
            }
            history.push(WeaponFrame {
                slot,
                priority,
                number,
                visual,
                position: self.position,
                mirrored,
                start: now,
                life,
                color,
            });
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
