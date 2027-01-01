//! 活动角色的取消残影、霸体与无敌绘制。时间取所属对象，绘制参数不回写主体 ANI。
use crate::global::animation::{
    CreateAnimation, GetAnimationFrameIndex, GetCurrentAnimation, IsEnd, ProcAnimation,
};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetObjectTime, GetState};
use super::{
    action_entry::ActionMotion, motion_player::BodyMotion, runtime::CharacterRuntime,
    state::CharacterState,
};
use crate::{
    animation::{AnimationClip, CNRDAnimation},
    numeric::truncate_i32,
    particle_scene::{GraphicSource, ParticleScene},
    random::interpolate_range,
    skill::SkillType,
};
use anyhow::Result;
use dnf_pvf::Archive;
use std::sync::Arc;
mod map_layer;
mod frame_afterimages;
pub use map_layer::{MapLayerFade, MonoLayer, ScreenPlacement};
pub use frame_afterimages::{FrameAfterimages, FrameAfterimageParameters};

/// 655190 以固定屏幕锚点绘制 ANI，首次提交时按命中点判断是否可见，后续随时钟自然结束。
pub struct ScreenAnimation {
    pub path: &'static str,
    pub layer: dnf_pvf::town::Layer,
    pub clock: CNRDAnimation,
    pub anchor: [i32; 2],
    pub inherit_zoom: bool,
    pub origin: [i32; 3],
    pub visible: std::cell::OnceCell<bool>,
}

/// 601090 只改实例的前三个 DELAY 和中间两帧透明度。屏幕层不跟随镜头平移。
#[derive(Clone, Copy)]
pub struct FlashScreen {
    pub origin: [i32; 3],
    pub start: i32,
    pub spans: [i32; 3],
    pub rgba: [u8; 4],
    pub effect: i16,
    pub layer: dnf_pvf::town::Layer,
}
impl FlashScreen {
    /// A372 652870 直接进入最后一段。已在消退中的实例保留原终点，重复通知不延寿。
    #[allow(non_snake_case)]
    pub(crate) fn fadeOut(&mut self, now: i32) {
        let [rise, hold, fall] = self.spans;
        if now.wrapping_sub(self.start) < rise + hold {
            self.start = now;
            self.spans = [0, 0, fall];
        }
    }

    /// AF0EDF 固定传层号 2，6011CA 写入 +C4。底层在普通层的角色、怪物和冰柱之前绘制。
    pub(crate) fn from_act(origin: [i32; 3], start: i32, [rise, hold, fall, alpha, r, g, b]: [i32; 7]) -> Self {
        Self { origin, start, spans: [rise, hold, fall], rgba: [r as u8, g as u8, b as u8, alpha as u8],
            effect: 0, layer: dnf_pvf::town::Layer::Bottom }
    }
    /// 6011F0 在 ANI 结束时删除实例。中段允许零延迟，按两侧的插值帧过渡。
    pub fn sample(&self, now: i32) -> Option<[u8; 4]> {
        let [rise, hold, fall] = self.spans;
        let age = now.wrapping_sub(self.start);
        if age < 0 || age >= rise + hold + fall {
            return None;
        }
        let mut color = self.rgba;
        let alpha = i32::from(color[3]);
        if age < rise {
            color[3] = (alpha * age / rise) as u8;
        } else if age >= rise + hold {
            color[3] = (alpha * (rise + hold + fall - age) / fall) as u8;
        }
        Some(color)
    }
}

/// 880430 的定帧残影独立持有坐标、朝向、图层和起止颜色。没有碰撞身份。
pub struct Afterimage {
    pub motion:BodyMotion,
    pub clock:CNRDAnimation,
    pub position:[i32;3],
    pub mirrored:bool,
    pub layers:Vec<(i32,String,[u32;2])>,
    pub start:i32,
    pub duration:i32,
    pub rgb_ms:i32,
    pub colors:[[u8;4];2],
}
impl Afterimage {
    /// 5BA1D3 以 +8 插值 RGB，5BA286 对高字节单独使用 +0 的寿命，880545 到期销毁。
    pub fn color(&self, now: i32) -> Option<[u8; 4]> {
        FrameAfterimageParameters {
            interval: 0, duration: self.duration, rgb_ms: self.rgb_ms, colors: self.colors,
        }.color(now.wrapping_sub(self.start))
    }
}

impl FrameAfterimageParameters {
    /// 5BA150 的主体与被动对象快照共用同一组 RGB、透明度插值。
    pub(crate) fn color(&self, age:i32) -> Option<[u8; 4]> {
        if age >= self.duration {
            return None;
        }
        let color: [u8; 4] = std::array::from_fn(|i| {
            let span = if i == 3 { self.duration } else { self.rgb_ms };
            GetUniformVelocity(
                self.colors[0][i].into(),
                self.colors[1][i].into(),
                age,
                span,
            ) as u8
        });
        (color[3] != 0).then_some(color)
    }
}
pub const ARMOR_DAMAGE: &str = "common/commoneffect/animation/superarmordamage.ani";
const ARMOR_PARTICLE: &str = "common/commoneffect/particle/superarmor_damage_particle.ptl";
const CANCEL_MS: i32 = 600;
const ARMOR_DAMAGE_MS: i32 = 600;
const ARMOR_ENTRY_MS: i32 = 200;

/// 同一 PVF 的受击资源只解析一次，实例各自持有播放时钟。
pub struct ArmorResources {
    light: Arc<AnimationClip>,
    particle: Arc<GraphicSource>,
}
impl ArmorResources {
    /// 4C23DC、4C243D 分别给出闪光和粒子声明。
    pub fn load(archive: &Archive, light: Arc<AnimationClip>) -> Result<Self> {
        Ok(Self {
            light,
            particle: crate::global::particle::CreateParticleCreater(archive, ARMOR_PARTICLE)?,
        })
    }
}

#[derive(Clone, Copy)]
struct CancelEffect {
    started: i32,
    frame: Option<(BodyMotion, usize)>,
}

#[derive(Clone, Copy, Debug)]
pub struct CancelFrame {
    pub motion: BodyMotion,
    pub frame: usize,
    pub scale: f32,
    pub brightness: u8,
    pub alpha: u8,
}
#[derive(Clone, Copy, Debug)]
pub struct ArmorFrame {
    pub scale_delta: f32,
    pub color: [u8; 3],
    /// 命中期间改用一个偏移，其他时间画中心以外八个位置。
    pub hit_offset: Option<[i32; 2]>,
}

#[derive(Default)]
pub struct ActionEffects {
    /// 6D9C3D 的八方向加法绘制共用当前外观，参数为屏幕距离和透明度。
    pub radial_dodge: Option<(i32, u8)>,
    cancel: Option<CancelEffect>,
    cancel_draw_started: Option<i32>,
    outline: ArmorOutline,
    damage_started: Option<i32>,
    pending_damage: Option<(i32, [i32; 3])>,
    resources: Option<Arc<ArmorResources>>,
    height: i32,
    pub light: Option<CNRDAnimation>,
    pub armor: Option<ArmorFrame>,
}

impl CharacterRuntime {
    /// ARA 的无敌显示需要当前主体帧。装备、精灵的 +211C 独立生效，鬼影步自身已有整身重绘。
    pub fn invincible_brightness(&self) -> Option<u8> {
        if self.hp.dead || self.resources.motions.current_frame().is_none() {
            return None;
        }
        (self.defense.protected || !self.has_damage_box())
            .then(|| invincible_brightness(GetObjectTime(self)))
    }

    /// 4BAF30 的普通主体门。防御查询返回一并不触发描边，受击、倒地及翻身动画也不画持续描边。
    pub fn shows_super_armor(&self) -> bool {
        let motions = &self.resources.motions;
        !self.hp.dead
            && (motions.frame_damage_type() == 1 || motions.damage_type() == 1)
            && GetCurrentAnimation(motions).is_some_and(|(motion, _)| {
                !matches!(
                    motion.action,
                    ActionMotion::Damage1
                        | ActionMotion::Damage2
                        | ActionMotion::DamageDown
                        | ActionMotion::Overturn
                )
            })
    }
}

impl ActionEffects {
    /// 5BBA50 调用 +158(0,0,1,2) 清受击描边，已创建的独立闪光和粒子继续运行。
    pub(crate) fn clear_armor_hit(&mut self) {
        self.damage_started = None;
    }
    /// 4CBE14..4CBE42 用 Waiting 主体首帧上沿作高度，粒子不依赖装备外框。
    pub fn prepare(&mut self, resources: Arc<ArmorResources>, height: i32) {
        self.resources = Some(resources);
        self.height = height;
    }

    /// 4E9E79 → 4DD2F0。仅接收成功的主动技能，状态切换之前保存原主体帧号。
    pub fn receive_skill(&mut self, actor: &CharacterRuntime, kind: SkillType) {
        if GetState(&actor.action) == CharacterState::NormalAttack {
            self.begin_cancel(actor, kind);
        }
    }

    /// 清除 +2F9C 的取消残影标志，保留 4DCF60 单独维护的首次绘制时间 +2F90。
    pub(crate) fn clear_cancel(&mut self) {
        self.cancel = None;
    }

    /// 4DD2F0 的重入保护和主体快照也用于 6DC31A 在职业状态中触发的取消。
    pub(crate) fn begin_cancel(&mut self, actor: &CharacterRuntime, kind: SkillType) -> bool {
        if kind != SkillType::Active { return false; }
        let now = GetObjectTime(actor);
        if self
            .cancel
            .is_some_and(|e| now.wrapping_sub(e.started) < CANCEL_MS)
        {
            return false;
        }
        self.cancel = Some(CancelEffect {
            started: now,
            frame: GetCurrentAnimation(&actor.resources.motions)
                .and_then(|(key, clock)| Some((key, GetAnimationFrameIndex(clock)?))),
        });
        true
    }

    /// 4DCF60 模式一。原帧缩放被临时替换，透明度比重入门更早归零。
    pub fn cancel_frame(&self, now: i32) -> Option<CancelFrame> {
        let effect = self.cancel?;
        let (motion, frame) = effect.frame?;
        let elapsed = now.wrapping_sub(self.cancel_draw_started?);
        if now.wrapping_sub(effect.started) >= CANCEL_MS || elapsed as u32 > CANCEL_MS as u32 {
            return None;
        }
        Some(CancelFrame {
            motion,
            frame,
            scale: interpolate_range(1.2, 1., elapsed, CANCEL_MS) as f32,
            brightness: GetUniformVelocity(255., 128., elapsed, CANCEL_MS) as u8,
            alpha: GetUniformVelocity(255., 0., elapsed, CANCEL_MS * 3 / 4) as u8,
        })
    }

    /// 4C238D 位于 STUCK 和普通结算汇合之后。计时期间不重启、不重复生成。
    pub fn receive_hit(&mut self, actor: &CharacterRuntime) {
        let now = GetObjectTime(actor);
        if self
            .damage_started
            .is_some_and(|t| now.wrapping_sub(t) < ARMOR_DAMAGE_MS)
            || !actor.shows_super_armor()
        {
            return;
        }
        self.damage_started = Some(now);
        let mut position = actor.position();
        position[2] = position[2].wrapping_add(self.height / 2);
        self.pending_damage = Some((actor.resources.now_ms, position));
    }

    /// 按场景帧推进，而非在每次重绘或采样时重复耗用时钟、随机数和发射请求。
    pub fn advance(
        &mut self,
        actor: &mut CharacterRuntime,
        particles: &mut ParticleScene,
    ) -> Result<()> {
        let now = GetObjectTime(actor);
        let time = actor.resources.now_ms;
        if let Some(effect) = self.cancel {
            if now.wrapping_sub(effect.started) >= CANCEL_MS {
                self.clear_cancel();
            } else if effect.frame.is_some() {
                // 4E6B88 只清除重入标记。下一次 4DCF60 才检查旧的 +2F90，超时先归零。
                if let Some(start) = self.cancel_draw_started {
                    if now.wrapping_sub(start) as u32 > CANCEL_MS as u32 {
                        self.cancel_draw_started = None;
                    }
                } else if now != 0 {
                    self.cancel_draw_started = Some(now);
                }
            }
        }
        // 延迟一帧消费时仍以实际命中时刻为原点，避免长帧后重播已经消失的闪光。
        if let Some((at, position)) = self.pending_damage.take()
            && let Some(resources) = &self.resources
        {
            self.light = Some(CreateAnimation(resources.light.clone(), at)?);
            particles.emit_burst(&resources.particle, position, at)?;
        }
        if let Some(light) = &mut self.light {
            ProcAnimation(light, time)?;
            if IsEnd(light) {
                self.light = None;
            }
        }
        if self
            .damage_started
            .is_some_and(|start| now.wrapping_sub(start) >= ARMOR_DAMAGE_MS)
        {
            self.damage_started = None;
            self.light = None;
        }
        self.armor = self.armor_frame(actor, now);
        Ok(())
    }

    /// 4BC3A0 使用当前描边倍率，主体帧与 CNSuperArmor 分别维护起始时刻。
    fn armor_frame(&mut self, actor: &mut CharacterRuntime, now: i32) -> Option<ArmorFrame> {
        let declared = actor.resources.motions.frame_damage_type() == 1;
        // 5BB804..5BB84D 写 +21D4，4BC546 使用大于一的部分。主体帧有自己的覆盖。
        let scale_delta = actor.resources.motions.appendage_armor_scale();
        let mut frame = self.outline.sample(declared, actor.shows_super_armor(), now, scale_delta)?;
        if self.damage_started.is_some() {
            // 4BC66B 两次取样，水平居中时竖直方向只能取两端。
            let x = (actor.damage.random_value() % 3) as i32 - 1;
            let next = actor.damage.random_value();
            let y = if x == 0 {
                (next % 2 * 2) as i32
            } else {
                (next % 3) as i32
            } - 1;
            let color = if (actor.damage.clock)() & 1 == 0 {
                [255; 3]
            } else {
                [255, 0, 0]
            };
            frame.color = color;
            frame.hit_offset = Some([5 * x, 5 * y]);
        }
        Some(frame)
    }
}

/// 角色和怪物共用主体帧的霸体进入时间，装备倍率与受击偏移由调用者提供。
#[derive(Default)]
pub(crate) struct ArmorOutline {
    previous_armor: bool,
    armor_entry: Option<i32>,
}

impl ArmorOutline {
    /// 4BC3A0 的入场缩放和常驻描边使用对象时钟，绘制次数不改变相位。
    pub(crate) fn sample(
        &mut self,
        declared: bool,
        visible: bool,
        now: i32,
        mut scale_delta: f32,
    ) -> Option<ArmorFrame> {
        if declared && !self.previous_armor && self.armor_entry.is_none() && now != 0 {
            self.armor_entry = Some(now);
        }
        self.previous_armor = declared;
        if self.armor_entry.is_none() && !visible {
            return None;
        }
        if let Some(start) = self.armor_entry {
            let age = now.wrapping_sub(start);
            scale_delta = interpolate_range(1.5, 1., age, ARMOR_ENTRY_MS) as f32 - 1.;
            if age > ARMOR_ENTRY_MS {
                self.armor_entry = None;
            }
        }
        let color = [255, protection_wave(now), 0];
        Some(ArmorFrame {
            scale_delta,
            color,
            hit_offset: None,
        })
    }
}

/// 4A2510 在两个半周期上分别插值，4BC78C 将负绿色分量钳至零。
fn protection_wave(now: i32) -> u8 {
    let phase = now % 500;
    let value = if phase < 250 {
        interpolate_range(-100., 200., phase, 250)
    } else {
        interpolate_range(200., -100., phase - 250, 250)
    };
    truncate_i32(value).max(0) as u8
}

/// ARA 的 90CN 0246ED59..0246ED6C 将灰度下限设为 50，持续无敌在波谷仍有轮廓。
pub(crate) fn invincible_brightness(now: i32) -> u8 {
    protection_wave(now).max(50)
}

/// 63C860、87E660、87EDC0 的 CNDrawTail 距离模式。保存世界坐标，绘制时才投影。
pub struct CNDrawTail {
    path: std::collections::VecDeque<[i32; 3]>,
    layers: Vec<(usize, u8)>,
    step: i32,
    forward: bool,
    layer_spacing:Option<Vec<i32>>,
    record_spacing:i32,
}

impl CNDrawTail {
    /// 63C930 每个样本绑定一个动画槽和透明度。
    pub fn new(layers: Vec<(usize, u8)>, step: i32, forward: bool) -> Self {
        Self { path: Default::default(), layers, step, forward,layer_spacing:None,record_spacing:step }
    }

    /// 63C930的动画记录另存逐层间距；87E660每10像素记轨迹，87E210的零顺序字节倒序绘制。
    pub fn distance_records(records:Vec<(usize,i32)>,forward:bool)->Self {
        let (layers,spacing):(Vec<_>,Vec<_>)=records.into_iter().map(|(slot,gap)|((slot,255),gap)).unzip();
        Self {path:Default::default(),layers,step:0,forward,layer_spacing:Some(spacing),record_spacing:10}
    }

    /// 87E160 先将 Z 从 Y 减去，按投影后两点的距离取样。
    pub(crate) fn distance(a: [i32; 3], b: [i32; 3]) -> i32 {
        let dx = f64::from(a[0] - b[0]);
        let dy = f64::from((a[1] - a[2]) - (b[1] - b[2]));
        truncate_i32(dx.hypot(dy))
    }

    /// 87E660 不将同一位置的多次绘制计入轨迹。
    pub fn advance(&mut self, point: [i32; 3]) {
        if self.path.front().is_none_or(|&p| Self::distance(p, point) >= self.record_spacing) {
            self.path.push_front(point);
            if self.layer_spacing.is_some() {
                let (points,used)=self.sample_points();
                if points.len()>=self.layers.len() {self.path.truncate((used+2).max(2));}
            }else {self.path.truncate(self.layers.len()+1);}
        }
    }

    /// 87E7C0 以投影距离选取旧点，Z 单独截断，再用 449F70 舍入屏幕方向的偏移。
    fn sample_points(&self) -> (Vec<[i32; 3]>,usize) {
        use crate::physics::round_coordinate;
        let mut points = Vec::with_capacity(self.layers.len() + 1);
        let Some(mut head) = self.path.front().copied() else { return (points,0) };
        let mut next = 1;
        points.push(head);
        for (i,_) in self.layers.iter().enumerate() {
            let step=self.layer_spacing.as_ref().map_or(self.step,|v|v[i]);
            while next < self.path.len() && Self::distance(head, self.path[next]) < step {
                next += 1;
            }
            let Some(&end) = self.path.get(next) else { break };
            let distance = Self::distance(head, end);
            let z = GetUniformVelocity(head[2] as f32, end[2] as f32, step, distance);
            let dy = end[1] - end[2] - head[1] + head[2];
            let theta = crate::global::math::Atan2(f64::from(dy), f64::from(end[0] - head[0])) as f32;
            let (sin, cos) = theta.sin_cos();
            head = [
                head[0] + round_coordinate(cos * step as f32),
                head[1] + round_coordinate(sin * step as f32) + z - head[2],
                z,
            ];
            points.push(head);
        }
        (points,next)
    }

    /// 同一份原取样结果供有旋转和无旋转消费者读取，不再次记录轨迹。
    fn points(&self)->Vec<[i32;3]> {self.sample_points().0}

    /// 87E210 按构造时指定的正反次序绘制无旋转的层。
    pub fn samples(&self) -> impl Iterator<Item = (usize, u8, [i32; 3])> {
        let mut values: Vec<_> = self.layers.iter().zip(self.points())
            .map(|(&(slot, alpha), point)| (slot, alpha, point)).collect();
        if !self.forward {
            values.reverse();
        }
        values.into_iter()
    }

    /// 87F0A6..87F43A 朝向取相邻样本之间的投影方向，尾端无法继续取样时沿用前段角度。
    pub fn rotated_samples(&self) -> impl Iterator<Item = (usize, u8, [i32; 3], f32)> {
        let points = self.points();
        let mut angle = None;
        let mut values = Vec::with_capacity(self.layers.len());
        for (i, (&(slot, alpha), &point)) in self.layers.iter().zip(&points).enumerate() {
            if let Some(next) = points.get(i + 1) {
                let dy = point[1] - point[2] - next[1] + next[2];
                // D48D70 的单精度常量，保留原近似值。
                let offset = f32::from_bits(0x4048_f5c3);
                angle = Some((crate::global::math::Atan2(f64::from(dy), f64::from(next[0] - point[0])) + f64::from(offset)) as f32);
            }
            if let Some(rotation) = angle {
                values.push((slot, alpha, point, rotation));
            }
        }
        if !self.forward {
            values.reverse();
        }
        values.into_iter()
    }
}

#[cfg(test)]
#[path="action_effects/tail_test.rs"]
mod tail_tests;
