//! 46DEED、46E154 的召唤登记、上限、召唤阵帧与限时销毁。对象归属保持到离房。
use crate::global::animation::{CreateAnimation, GetAnimationFrameIndex, IsEnd, ProcAnimation, Rewind};
use crate::global::motion::{GetVelocity, SetZVelocityByHeight};
use crate::{
    action::{ColorEffect, JumpOut, Message, Number},
    animation::{AnimationClip, CNRDAnimation},
    character::movement::{MovementAxisParameters, MovementDirection},
    physics::{
        AxisMotionState, BASE_GRAVITY, MotionAxis, control::PhysicsControlState, round_coordinate,
    },
};
use anyhow::{Context, Result};
use dnf_pvf::{
    Archive,
    ani::Animation,
    summon::{Kind, SummonDocument},
};

mod peer;
mod skill_circle;
pub struct Summon {
    /// 交付时读取当前 L4…L20。装备和地图召唤没有职业参数。
    pub(crate) skill_parameters: Option<[i32; 17]>,
    pub(crate) skill_id: Option<i32>,
    pub circle_effect: u8,
    door: skill_circle::Door,
    /// 已登记的装备召唤在 16 之后只保留阵和数量占位。主体完全交给 Battle。
    pub(crate) equipment: bool,
    pub in_battle: bool,
    pub network: Option<[u16; 2]>,
    link: Option<peer::Link>,
    pending_commands: Vec<([u16; 2], dnf_protocol::peer::SummonCommand)>,
    pub dead: bool,
    pub id: u32,
    pub appendages: crate::action::appendage::Appendages,
    pub damage_box_enabled: bool,
    pub ai_target: Option<crate::action::Key>,
    pub team: i32,
    pub owner: [u16; 2],
    /// 地图机关召唤时 owner 仅标记单人房间的有效期，不作为角色父对象。
    pub map_source: bool,
    pub kind: Kind,
    pub index: u32,
    pub level: i32,
    pub position: [i32; 3],
    pub right: bool,
    pub document: SummonDocument,
    pub circle: Vec<(&'static str, CNRDAnimation)>,
    pub waiting: Option<CNRDAnimation>,
    pub color: Option<ColorEffect>,
    pub buffs: super::buff::EquipmentBuffs,
    pub last: i32,
    motion: Option<PhysicsControlState>,
    animation_path: Option<String>,
    next_attack: Option<(String, std::sync::Arc<AnimationClip>)>,
    clip: std::sync::Arc<AnimationClip>,
    duration: i32,
    expires: Option<i32>,
}

/// 6BD9DF 的零号效果使用三层独立动画，6BDB0B 的触发帧为九。
pub const CIRCLE: [&str; 3] = [
    "common/commoneffect/animation/summoncircleback.ani",
    "common/commoneffect/animation/summoncircle.ani",
    "common/commoneffect/animation/summoncirclefront.ani",
];

/// 6BD9DF 的三层法阵共用创建时刻，来源可以是装备或动作中的活动对象。
pub(crate) fn circle_layers(pvf: &Archive, now: i32) -> Result<Vec<(&'static str, CNRDAnimation)>> {
    CIRCLE
        .into_iter()
        .map(|path| {
            let ani = Animation::parse_for_playback(&pvf.read(path)?)?;
            Ok((
                path,
                CreateAnimation(AnimationClip::from_animation(&ani)?.into(), now)?,
            ))
        })
        .collect()
}

/// 6BE1D5 以中层到达第九帧为准，跳过该帧也须交付。
pub(crate) fn circle_ready(middle: &CNRDAnimation) -> bool {
    IsEnd(middle) || GetAnimationFrameIndex(middle).is_some_and(|f| f >= 9)
}

pub struct SummonRequest {
    pub owner: [u16; 2],
    pub target: [i32; 3],
    pub right: bool,
    pub kind: Kind,
    pub index: u32,
    pub level: i32,
    pub limit: i32,
    pub duration: i32,
}

/// 4FAB70 方式二在物件 48024 内携带的召唤参数。实际怪物尚未取号。
pub(crate) struct SkillCircle {
    pub skill: i32,
    pub effect: u8,
    pub count: i32,
    pub diameter: i32,
    pub costs: [i32; 2],
    pub request: SummonRequest,
    pub options: dnf_protocol::peer::SummonOptions,
    pub attack: [i32; 17],
}

#[derive(Default)]
pub struct Summons(pub Vec<Summon>, u32);

impl Summons {
    /// 46E015、46E275 统计同队同编号，数量上限非正时不限制。场景只登记本队的召唤。
    pub fn create(&mut self, pvf: &Archive, req: SummonRequest, now: i32) -> Result<bool> {
        let mut req = req;
        req.target[0] = req.target[0].wrapping_add(if req.right { 100 } else { -100 });
        self.create_at(pvf, req, now, 0, true)
    }
    /// AEC160 使用 ACT 提供的位置和队伍，不能重复叠加装备的前方偏移。
    pub fn create_at(
        &mut self,
        pvf: &Archive,
        req: SummonRequest,
        now: i32,
        team: i32,
        circle_effect: bool,
    ) -> Result<bool> {
        if req.limit > 0
            && self
                .0
                .iter()
                .filter(|s| s.team == team && s.kind == req.kind && s.index == req.index)
                .count()
                >= req.limit as usize
        {
            return Ok(false);
        }
        let position = req.target;
        let document = SummonDocument::load(pvf, req.kind, req.index)?;
        let load = |path: &str| -> Result<AnimationClip> {
            AnimationClip::from_animation(&Animation::parse_for_playback(&pvf.read(path)?)?)
        };
        let clip = load(&document.waiting)?.into();
        let circle = if req.kind == Kind::Monster && circle_effect {
            circle_layers(pvf, now)?
        } else {
            Vec::new()
        };
        self.1 = self.1.wrapping_add(1);
        let mut summon = Summon {
            skill_parameters: None,
            skill_id: None,
            circle_effect: 0,
            door: Default::default(),
            equipment: false,
            in_battle: false,
            id: self.1,
            network: None,
            link: None,
            pending_commands: vec![],
            dead: false,
            appendages: Default::default(),
            damage_box_enabled: true,
            ai_target: None,
            team,
            owner: req.owner,
            map_source: false,
            kind: req.kind,
            index: req.index,
            level: req.level,
            position,
            right: req.right,
            document,
            circle,
            waiting: None,
            color: None,
            buffs: Default::default(),
            last: now,
            motion: None,
            animation_path: None,
            next_attack: None,
            clip,
            duration: req.duration,
            expires: None,
        };
        summon.advance(now)?;
        self.0.push(summon);
        Ok(true)
    }

    /// 先推进独立动画，过期和所属角色离开时统一回收。
    pub fn advance(&mut self, now: i32, owners: &[[u16; 2]]) -> Result<()> {
        self.advance_on_map(now, owners, None)
    }
    /// 跳出沿用地图边界。已入战的装备召唤由战斗对象判断来源丢失和退场。
    pub fn advance_on_map(
        &mut self,
        now: i32,
        owners: &[[u16; 2]],
        map: Option<&crate::world::CNRDMap>,
    ) -> Result<()> {
        self.0.retain(|s| {
            s.in_battle || (owners.contains(&s.owner)
                && s.expires.is_none_or(|end| now.wrapping_sub(end) < 0))
        });
        for s in &mut self.0 {
            if s.in_battle {
                s.advance_circle(now)?;
                continue;
            }
            s.advance_motion(now, map)?;
            s.advance(now)?;
        }
        Ok(())
    }
}
impl Summon {
    /// MOB 使用自身宽深，APC 从职业 CHR 读取。没有声明时不虚构尺寸。
    pub fn footprint(&self) -> crate::world::CollisionFootprint {
        let [width, depth] = self.document.width.unwrap_or_default();
        crate::world::CollisionFootprint {
            position: self.position,
            width,
            depth,
            team: self.team,
            bounded_by_map: true,
        }
    }
    /// 召唤阵还未创建对象时不参加碰撞，创建后只读取当前 ANI 帧的受击框。
    pub fn damage_boxes(&self) -> &[[i32; 6]] {
        if self.dead || !self.damage_box_enabled {
            return &[];
        }
        self.waiting
            .as_ref()
            .and_then(|a| a.current_frame())
            .map_or(&[], |f| f.damage_boxes.as_slice())
    }
    /// 6BE1D5 检查中层 ANI 帧号，帧跳过阈值也只创建一次。4F8420 的 APC 直接创建。
    fn advance(&mut self, now: i32) -> Result<()> {
        self.last = now;
        self.advance_circle(now)?;
        if self.waiting.is_none() {
            if self.link.is_some_and(|l| l.remote) {
                return Ok(());
            }
            if !self.circle.is_empty() && !self.ready_to_deliver() {
                return Ok(());
            }
            self.waiting = Some(CreateAnimation(self.clip.clone(), now)?);
            self.expires = (self.duration > 0).then_some(now.wrapping_add(self.duration));
        }
        if let Some(clock) = &mut self.waiting {
            ProcAnimation(clock, now)?;
            if IsEnd(clock) && self.motion.is_none() {
                if let Some((path, clip)) = self.next_attack.take() {
                    self.play(path, clip, now)?;
                } else if self.animation_path.take().is_some() {
                    self.stand(now)?;
                }
            }
        }
        self.buffs.advance(
            now,
            if self.motion.is_some() {
                crate::character::state::CharacterState::Jump
            } else if self.animation_path.is_some() {
                crate::character::state::CharacterState::NormalAttack
            } else {
                crate::character::state::CharacterState::Standing
            },
        );
        Ok(())
    }
}

impl Summon {
    /// MOB 中同一槽位优先读 ACT，并按其自身目录取主体 ANI；空槽不压缩编号。
    fn animation(
        &self,
        pvf: &Archive,
        action: &str,
        motion: &str,
        index: usize,
    ) -> Result<Option<(String, std::sync::Arc<AnimationClip>)>> {
        use dnf_pvf::{passive_object::relative};
        let slot = |tag: &str| {
            self.document
                .fields
                .iter()
                .filter(|v| v.tag == tag)
                .flat_map(|v| &v.values)
                .nth(index)
                .filter(|s| !s.is_empty())
        };
        let path = if let Some(act) = slot(action) {
            let owner = relative(&self.document.path, act)?;
            let doc = crate::action::playback_document(&pvf.read(&owner)?)?;
            let Some(name) = doc.base_animation().filter(|s| !s.is_empty()) else {
                return Ok(None);
            };
            relative(&owner, name)?
        } else if let Some(name) = slot(motion) {
            relative(&self.document.path, name)?
        } else {
            return Ok(None);
        };
        let clip =
            AnimationClip::from_animation(&Animation::parse_for_playback(&pvf.read(&path)?)?)?;
        Ok(Some((path, clip.into())))
    }
    /// 碰撞、帧时钟与绘制共用当前路径。
    pub fn animation_path(&self) -> &str {
        self.animation_path
            .as_deref()
            .unwrap_or(&self.document.waiting)
    }
    /// 只有资源与初帧均成功后才替换旧动作。
    fn play(&mut self, path: String, clip: std::sync::Arc<AnimationClip>, now: i32) -> Result<()> {
        let mut clock = CreateAnimation(clip, now)?;
        ProcAnimation(&mut clock, now)?;
        self.animation_path = Some(path);
        self.waiting = Some(clock);
        Ok(())
    }
    /// 跳出落地、攻击结束后重装本实例的待机计时器。
    fn stand(&mut self, now: i32) -> Result<()> {
        let mut clock = CreateAnimation(self.clip.clone(), now)?;
        ProcAnimation(&mut clock, now)?;
        self.animation_path = None;
        self.waiting = Some(clock);
        Ok(())
    }
    /// AED61C 的直接攻击请求与 7AC561 的消息入口共用状态八的动作编号。
    pub fn request_attack(
        &mut self,
        pvf: &Archive,
        number: Number,
        at_end: bool,
        now: i32,
    ) -> Result<bool> {
        if self.kind != Kind::Monster || self.dead || self.waiting.is_none() {
            return Ok(false);
        }
        let Number::Fixed(n) = number else {
            return Ok(false);
        };
        let Ok(index) = usize::try_from(n) else {
            return Ok(false);
        };
        let Some((path, clip)) =
            self.animation(pvf, "[attack action]", "[attack motion]", index)?
        else {
            return Ok(false);
        };
        if at_end {
            self.next_attack = Some((path, clip));
        } else {
            self.next_attack = None;
            self.play(path, clip, now)?;
        }
        Ok(true)
    }
    /// 单机与联机共用同一套源类型检查和接收分派。
    pub fn receive_message(&mut self, pvf: &Archive, msg: Message, now: i32) -> Result<bool> {
        let Some(command) = msg.from_passive() else {
            return Ok(false);
        };
        self.apply_command(pvf, command, now)
    }
    /// 7AC784 的消息表。消息二在 7AC771 直接返回，消息四重启当前动画并解除暂停。
    pub fn apply_command(
        &mut self,
        pvf: &Archive,
        msg: dnf_protocol::peer::SummonCommand,
        now: i32,
    ) -> Result<bool> {
        use dnf_protocol::peer::SummonCommand;
        if self.dead || self.kind != Kind::Monster || self.waiting.is_none() {
            return Ok(false);
        }
        match msg {
            SummonCommand::Attack(n) if self.motion.is_none() && self.animation_path.is_none() => {
                self.request_attack(pvf, Number::Fixed(n), false, now)
            }
            SummonCommand::Rise => {
                let clock = self.waiting.as_mut().context("missing monster animation")?;
                Rewind(clock, now)?;
                ProcAnimation(clock, now)?;
                Ok(true)
            }
            SummonCommand::Die(mode) => {
                // 7AC741 的零值走 +67C 退场，非零经 +410 写零 HP 并置死亡位。
                self.dead = true;
                self.next_attack = None;
                self.motion = None;
                self.expires = Some(now);
                if mode == 0 {
                    self.waiting = None;
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
    /// 500C50 只在首次更新取走一个跳出块。4C9040 的直行、斜行速度同值。
    pub fn jump_out(&mut self, pvf: &Archive, jump: JumpOut, now: i32) -> Result<()> {
        anyhow::ensure!(
            self.kind == Kind::Monster && self.waiting.is_some(),
            "JUMP OUT requires live monster"
        );
        let mut physics = self.physics();
        let diagonal = jump
            .directions
            .iter()
            .all(|&d| d != MovementDirection::Stopped);
        for (axis, direction) in jump.directions.into_iter().enumerate() {
            let speed = i32::from(jump.values[axis]);
            let v = MovementAxisParameters {
                straight_speed: speed,
                diagonal_speed: speed,
                acceleration: 0,
            }
            .resolve(direction, diagonal, 1000);
            physics.assign_motion(axis, v.velocity, v.acceleration)?;
        }
        let gravity = if let Some(field) = self
            .document
            .fields
            .iter()
            .find(|v| v.tag == "[jump speed]")
        {
            let speed = field.integer(0)?;
            if field.values.len() > 1 && field.integer(1)? != speed {
                anyhow::bail!("unresolved MOB jump speed range");
            }
            crate::physics::GravityParameters {
                base_gravity: BASE_GRAVITY,
                actor_adjustment: 0,
                map_adjustment: None,
                jump_speed: speed,
                jump_speed_multiplier: 1.,
            }
            .acceleration(false)?
        } else {
            BASE_GRAVITY
        };
        physics.set_acceleration(2, gravity)?;
        SetZVelocityByHeight(&mut physics, i32::from(jump.values[2]))?;
        if let Some((path, clip)) = self.animation(pvf, "[jump action]", "[jump motion]", 0)? {
            self.play(path, clip, now)?;
        }
        self.motion = Some(physics);
        self.last = now;
        Ok(())
    }
    /// 召唤物的物理记录随实例建立，直接赋值与角色、独立 OBJ 共用 MotionAxis。
    fn physics(&self) -> PhysicsControlState {
        self.motion.unwrap_or_else(|| PhysicsControlState {
            axes: self.position.map(|p| MotionAxis {
                position: p as f32,
                velocity: 0.,
                acceleration: 0,
                acceleration_remaining_ms: -1,
            }),
            owner_attached: true,
            locally_controlled: true,
            synchronization_needed: 0,
        })
    }
    /// AEC79E 直接覆盖 Z 加速度，不重置既有速度和剩余时间。
    pub fn set_z_acceleration(&mut self, value: i32) {
        let mut motion = self.physics();
        motion.axes[2].acceleration = value;
        self.motion = Some(motion);
    }
    /// 暂无物理记录时不把未知速度填成零。
    pub fn velocity(&self) -> Option<[f32; 3]> {
        self.motion.map(|m| m.axes.map(|a| a.velocity))
    }
    /// 外部牵引或瞬移后按实际坐标继续积分；轴遇阻时保留已走过的有效距离。
    fn advance_motion(&mut self, now: i32, map: Option<&crate::world::CNRDMap>) -> Result<()> {
        let Some(mut motion) = self.motion.take() else {
            return Ok(());
        };
        let delta = now.wrapping_sub(self.last);
        if delta <= 0 {
            self.motion = Some(motion);
            return Ok(());
        }
        let ground = self.document.floating_height.unwrap_or_default().max(0);
        for (i, axis) in motion.axes.iter_mut().enumerate() {
            if round_coordinate(axis.position) != self.position[i] {
                axis.position = self.position[i] as f32;
            }
            let mut pass = |n| match i {
                0 => map.is_none_or(|m| m.in_virtual_movable_area(n, self.position[1])),
                1 => map.is_none_or(|m| m.in_virtual_movable_area(self.position[0], n)),
                _ => n >= ground,
            };
            let state = axis.advance(delta, Some(&mut pass))?;
            self.position[i] = round_coordinate(axis.position);
            if state == AxisMotionState::Blocked {
                axis.velocity = 0.;
                axis.acceleration = 0;
            }
        }
        if self.position[2] <= ground && GetVelocity(&motion, 2) <= 0. {
            self.position[2] = ground;
            self.stand(now)?;
        } else {
            self.motion = Some(motion);
        }
        Ok(())
    }
}
