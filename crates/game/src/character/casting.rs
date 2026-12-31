//! 4E8AED、4ED45F 的普通施法状态。控制端推进阶段，接收端按状态参数选择动作。
use crate::global::animation::{GetAniFrameNumber, GetCurrentAnimation};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{
    action_entry::{ActionEntryEnvironment, ActionEntryRequest, ActionMotion, CommonActionState},
    movement::MovementDirection,
    movement_control::RateSource,
    runtime::CharacterRuntime,
    state::{CastingPhase, CastingStyle, CharacterState, PauseKind},
};
use crate::{
    jobs::player::FollowingEffect, passive_object::EffectClip,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;

/// 状态十的原参数向量。切片模式需要整型常量，取值只从运行时枚举导出。
pub(crate) mod args {
    use super::{CastingPhase, CastingStyle, RateSource};

    pub(crate) const PREPARING: i32 = CastingPhase::Preparing.native_code();
    pub(crate) const CASTING: i32 = CastingPhase::Casting.native_code();
    pub(crate) const RECOVERY: i32 = CastingPhase::Recovery.native_code();
    pub(crate) const NORMAL: i32 = CastingStyle::Normal.native_code();
    pub(crate) const THROW: i32 = CastingStyle::Throw.native_code();
    pub(crate) const SET: i32 = CastingStyle::Set.native_code();
    pub(crate) const FIXED: i32 = RateSource::Fixed as i32;
    pub(crate) const ATTACK: i32 = RateSource::Attack as i32;
    pub(crate) const JUMP_ATTACK: i32 = RateSource::JumpAttack as i32;
    pub(crate) const CAST: i32 = RateSource::Cast as i32;
}
use args::{ATTACK, CAST, CASTING, FIXED, JUMP_ATTACK, NORMAL, PREPARING, RECOVERY, SET, THROW};

/// 4BAD3A 的插值上限与 4C2948 的完成阈值。
pub const GAUGE_WIDTH: i32 = 50;
pub const GAUGE_HEIGHT_OFFSET: i32 = 10;
pub(crate) const END_OF_CASTING:&str="common/etc/animation/endofcasting.ani";

/// 4C2948 → 51F090 给角色和怪物的施法完成动画设置相同的跟随偏移。
pub(crate) fn completion_offset(height: i32) -> [i32; 3] {
    [0, 1, height + GAUGE_HEIGHT_OFFSET]
}

/// 4BAD20 角色和怪物均在累计到施法时长时填满相同宽度。
pub(crate) fn gauge_width(elapsed: i32, duration: i32) -> i32 {
    GetUniformVelocity(0., GAUGE_WIDTH as f32, elapsed, duration)
}

impl CharacterRuntime {
    /// 4BACF0、7A6B10 职业状态登记或关闭施法进度。已经除过施放速度的时长原样保存。
    pub(crate) fn set_skill_gauge(&mut self, duration: Option<i32>, by_animation_rate: bool) {
        self.common_skills.gauge_ms = duration;
        self.common_skills.fixed_gauge = duration.is_some() && !by_animation_rate;
    }

    /// 4BC220、7A6B30、4BAD20。普通施法的进度和准备动作一起开始、一起暂停。
    pub fn casting_gauge_width(&self) -> Option<i32> {
        if GetState(&self.action) == CharacterState::NormalAttack
            && let Some((start, duration)) = self.skill_effects.shooting_cast
        {
            let elapsed = self.resources.now_ms.wrapping_sub(start);
            return (elapsed < duration).then(|| gauge_width(elapsed, duration));
        }
        let duration = match GetState(&self.action) {
            CharacterState::Casting => self.casting.as_ref()?.gauge_ms?,
            // 4BC249 对登记为速率换算的动作每次取当前播放倍率。
            CharacterState::Buff | CharacterState::JobSpecific(_) => {
                let ms = self.common_skills.gauge_ms?;
                if self.common_skills.fixed_gauge { ms }
                else { ms.wrapping_mul(1000).checked_div(self.movement.animation_rate)? }
            }
            _ => return None,
        };
        let elapsed = self.resources.GetStateTimer();
        Some(gauge_width(elapsed,duration))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Casting {
    pub skill: i32,
    pub(crate) target_range: Option<i32>,
    pub(crate) motion: usize,
    /// +2CF8 区分普通施法、投掷和放置，后两者的 +2CFC 是物品编号。
    pub item_style: CastingStyle,
    fixed: [i32; 2],
    pub phase: CastingPhase,
    /// 77E6F0 的职业回调可指定正常结束后的状态。中断时不执行。
    pub(crate) completion: Option<CharacterState>,
    times: [i32; 2],
    rates: [i32; 2],
    gauge_ms: Option<i32>,
}

/// 4E8EBC、4E8EC7 选择本人、当前成员和已离开的成员各有独立的交付规则。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PersonalTarget {
    SelfCast,
    Member([u16; 2]),
    Departed,
}

/// 本次状态请求的临时结果。受体身份只在提交期间有效，不写入下一个阶段。
#[derive(Clone, Copy)]
pub(crate) struct PreparedCast {
    pub cast: Casting,
    pub target: PersonalTarget,
}

impl From<Casting> for PreparedCast {
    /// 未指定受体时由技能决定是自身施法、范围效果还是普通投射。
    fn from(cast: Casting) -> Self {
        Self { cast, target: PersonalTarget::SelfCast }
    }
}

#[allow(non_snake_case)]
impl Casting {
    /// A192 7A8030 返回状态 10 保存的编号。物品投掷和放置保留物品编号。
    pub(crate) fn getThrowIndex(&self) -> i32 {
        self.skill
    }

    /// A193 7A8040 仅返回当前阶段，目标选择期间也保留原来的准备和出手时间。
    pub(crate) fn getThrowState(&self) -> CastingPhase {
        self.phase
    }

    /// 7A6B10 在职业入口中撤掉即时技能的读条，保留公共状态计时。
    pub(crate) fn hide_gauge(&mut self) {
        self.gauge_ms = None;
    }

    /// 普通施法和增益共用完成动画，增益不依赖投掷动作。
    pub(crate) fn load_gauge(archive: &Archive, r: &mut CharacterRuntime) -> Result<()> {
        if r.resources.end_of_casting.is_none() {
            r.resources.end_of_casting = Some(EffectClip::load(
                archive, END_OF_CASTING,
            )?);
        }
        Ok(())
    }
    /// 根据 CHR 的投掷动作编号装载准备和出手，两个动作各自保留装备图层。
    pub fn load(archive: &Archive, r: &mut CharacterRuntime) -> Result<()> {
        Self::load_pair(archive, r, 0)
    }

    /// 4E8AED 按状态向量第六项选用 CHR 中的一对投掷动作。
    pub(crate) fn load_pair(archive: &Archive, r: &mut CharacterRuntime, index: usize) -> Result<()> {
        ensure!(index <= 3, "invalid casting motion");
        Self::load_gauge(archive, r)?;
        for action in [ActionMotion::ThrowPrepare, ActionMotion::ThrowRelease] {
            let motion = super::motion_player::BodyMotion { action, index };
            let (tag, slot) = motion.declaration();
            r.resources.motions.load_declared(
                archive, action, index, tag, slot, r.resources.now_ms,
            )?;
        }
        Ok(())
    }
    /// 4E8B1C 起的普通施法参数，时长不在发送端提前按速度换算。
    pub fn arguments(skill: i32, prepare: i32, release: i32, motion: i32) -> [i32; 8] {
        [PREPARING, NORMAL, skill, prepare, release, motion, CAST, CAST]
    }

    /// 58B66A…58B754 玩家和 APC 共用同一份物品向量，两个倍率由各自的速度来源决定。
    pub(crate) fn item_arguments(
        style: i32, item: u32, prepare: i32, release: i32, rate: i32,
    ) -> Vec<i32> {
        vec![PREPARING, style, item as i32, prepare, release, 0, FIXED, FIXED, rate, rate]
    }
    /// 默认投掷动作使用施放速度，职业入口另行确认所属技能和 CHR 动作。
    pub fn enter(r: &mut CharacterRuntime, request: ActionEntryRequest) -> Result<Self> {
        let cast = Self::resolve(r, &request.arguments, RateSource::Cast as i32, 0, false)?;
        cast.apply(r, request)
    }

    /// 4E8AED 首段读取正常施法的编号。出手和选人沿用旧施法，绝不把物品编号当作技能。
    pub(crate) fn skill_id(r: &CharacterRuntime, args: &[i32]) -> Result<i32> {
        match args {
            [PREPARING, NORMAL, id, ..] => Ok(*id),
            [CASTING] | [CASTING, _] | [RECOVERY] if GetState(&r.action) == CharacterState::Casting => {
                Ok(r.casting
                    .filter(|c| c.item_style == CastingStyle::Normal)
                    .context("missing skill preparation")?.skill)
            }
            _ => anyhow::bail!("invalid skill casting phase"),
        }
    }

    /// 职业已经核对首段的技能、动作和速度来源。公共层核实各段的时长、旧阶段和实际动作。
    pub(crate) fn resolve_job(r: &CharacterRuntime, args: &[i32]) -> Result<Self> {
        Self::resolve_checked(r, args, false)
    }

    /// 7671CF、72582E 由职业确认是否允许物件或收枪动作控制结束，不按跨职业技能号推断。
    pub(crate) fn resolve_channel(r: &CharacterRuntime, args: &[i32]) -> Result<Self> {
        Self::resolve_checked(r, args, true)
    }

    /// 只处理职业已确认的普通施法向量，续段没有独立的速度和主体参数。
    fn resolve_checked(r: &CharacterRuntime, args: &[i32], channel: bool) -> Result<Self> {
        let (motion, rate) = match args {
            [PREPARING, NORMAL, _, _, _, index @ 0..=3, _, rate, ..] => (*index, *rate),
            [CASTING] | [CASTING, _] | [RECOVERY] => (0, RateSource::Cast as i32),
            _ => anyhow::bail!("invalid skill casting arguments"),
        };
        Self::resolve(r, args, rate, motion, channel)?.check_motion(r)
    }

    /// 4E8AED 投掷和放置先于职业施法处理。后续只有 [1] 的出手沿用首段物品标记。
    pub(crate) fn is_item_request(r: &CharacterRuntime, args: &[i32]) -> bool {
        matches!(args, [PREPARING, THROW | SET, ..])
            || args == [CASTING] && r.casting.is_some_and(|c| c.item_style != CastingStyle::Normal)
    }

    /// 58B66A 的物品准备和后续出手沿用公共解码。拒绝不完整的请求前不解除在途施法。
    pub(crate) fn resolve_item(r: &CharacterRuntime, args: &[i32]) -> Result<Self> {
        Self::resolve(r, args, RateSource::Cast as i32, 0, false)?.check_motion(r)
    }

    /// 选点保留旧动作，其他阶段必须能选中本次要安装的主体。
    pub(crate) fn check_motion(self, r: &CharacterRuntime) -> Result<Self> {
        if self.phase != CastingPhase::Recovery {
            self.body_motion(r)?;
        }
        Ok(self)
    }

    /// 4E8AED 准备和出手各查所属的 CHR 动作。预检与提交共用动作选择，缺失时不先撤销旧施法。
    fn body_motion(&self, r: &CharacterRuntime) -> Result<super::motion_player::BodyMotion> {
        let action = if self.item_style == CastingStyle::Set {
            ActionMotion::Waiting
        } else if self.phase == CastingPhase::Preparing {
            ActionMotion::ThrowPrepare
        } else {
            ActionMotion::ThrowRelease
        };
        r.resources.motions.body_motion(action, self.motion).context("throw motion missing")
    }

    /// 4E8B1C…4E8BFD 准备段记录两段计时、速度来源和可选目标范围。速度在实际入态时换算。
    pub(crate) fn preparing(
        skill: i32, motion: usize, times: [i32; 2], rates: [i32; 2],
        fixed: [i32; 2], target_range: Option<i32>,
    ) -> Self {
        Self {
            skill, motion, times, rates, fixed, target_range,
            item_style: CastingStyle::Normal,
            phase: CastingPhase::Preparing, completion: None, gauge_ms: None,
        }
    }

    /// 出手继承已确认的上一段，只有职业明确允许本段重入才能再次出手。
    pub(crate) fn release(mut self, repeat: bool) -> Result<Self> {
        ensure!(
            matches!(self.getThrowState(), CastingPhase::Preparing | CastingPhase::Recovery) || repeat,
            "duplicate cast release"
        );
        self.phase = CastingPhase::Casting;
        Ok(self)
    }

    /// 74FEFD 再次出手的固定倍率来自本段通知，不能覆盖普通施放速度。
    pub(crate) fn release_fixed(mut self, rate: i32) -> Result<Self> {
        ensure!(
            self.phase == CastingPhase::Preparing && self.rates == [RateSource::Fixed as i32; 2] && rate > 0,
            "invalid fixed casting rate"
        );
        self.fixed[1] = rate;
        self.release(false)
    }

    /// 职业确认允许的动作和速率后，只解码通用的投掷、准备、选人和出手字段。
    pub(crate) fn resolve(
        r: &CharacterRuntime, args: &[i32], release_rate: i32, motion: i32, channel: bool,
    ) -> Result<Self> {
        let cast = match args {
            // 726B56 发送显式两段速率，未开启弹药支援时没有第十一项选择范围。
            &[PREPARING, NORMAL, skill, prepare, release, index, CAST, CAST, a, b]
                if index == motion && release_rate == CAST && prepare >= 0 && release >= 0 && a > 0 && b > 0 =>
            {
                Self::preparing(skill, motion as usize, [prepare, release], [CAST; 2], [a, b], None)
            }
            // 78CE1E、790FF0 和 6EA1C1…6EA1DC 的攻速与普通施放速度共用两段计时。
            &[PREPARING, NORMAL, skill, prepare, release, index, first @ (ATTACK | JUMP_ATTACK | CAST), rate]
                if index == motion && rate == release_rate && (first == CAST || first == rate)
                    && prepare >= 0 && (release >= 0 || channel && release == -1) =>
            {
                Self::preparing(skill, motion as usize, [prepare, release], [first, rate], [1000; 2], None)
            }
            // 58B66A…58B754 的十项状态向量。4E8BA4 和 4E8BC4 读取两段各自的速度。
            &[PREPARING, style @ (THROW | SET), item, prepare, release, 0, FIXED, FIXED, a, b]
                if prepare >= 0 && release >= 0 && a > 0 && b > 0 =>
            {
                Self {
                    item_style: CastingStyle::from_native(style),
                    ..Self::preparing(item, 0, [prepare, release], [RateSource::Fixed as i32; 2], [a, b], None)
                }
            }
            // 4E8BFD 末项为目标距离，前两项速度倍率独立于两段动作。
            &[PREPARING, NORMAL, skill, prepare, release, index, first, rate, a, b, radius]
                if index == motion && rate == release_rate && prepare >= 0 && release >= 0
                    && radius >= 0 && a > 0 && b > 0 =>
            {
                Self::preparing(skill, motion as usize, [prepare, release], [first, rate], [a, b], Some(radius))
            }
            [RECOVERY] if GetState(&r.action) == CharacterState::Casting => {
                let mut cast = r.casting.context("target selection without preparation")?;
                ensure!(
                    cast.getThrowState() == CastingPhase::Preparing && cast.target_range.is_some(),
                    "invalid target selection"
                );
                cast.phase = CastingPhase::Recovery;
                cast.gauge_ms = None;
                cast
            }
            [CASTING] | [CASTING, _] if GetState(&r.action) == CharacterState::Casting => {
                let cast = r.casting.context("casting without preparation")?;
                ensure!(args.len() == 1 || cast.target_range.is_some(), "unexpected cast target");
                cast.release(false)?
            }
            _ => anyhow::bail!("unsupported casting parameters"),
        };
        Ok(cast)
    }

    /// 原 4E8AED 的写入阶段。选点只重置本段时钟，准备和出手仍按动作速率换算一次。
    pub(crate) fn apply(self, r: &mut CharacterRuntime, request: ActionEntryRequest) -> Result<Self> {
        let mut cast = self;
        if cast.phase == CastingPhase::Recovery {
            r.begin_personal_cast();
            r.resources.ResetStateTimer();
            r.casting = Some(cast);
            return Ok(cast);
        }
        let index = cast.getThrowState().native_code() as usize;
        let body = cast.body_motion(r)?;
        let res = &mut r.resources;
        r.character.begin_common_entry(GetState(&r.action), res);
        r.action.begin_common_entry(res);
        res.install_attack_info(None)?;
        res.motions.setCurrentAnimation(Some(body))?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.action.SetZAccel(
            super::state::GravityMode::WeightAdjusted,
            0,
            &mut r.physics,
            res,
        )?;
        r.movement.SetStaticSpeedInfo(
            [cast.rates[index]; 2],
            [cast.fixed[index]; 2],
            [1.; 2],
            &mut r.physics,
            res,
        )?;
        r.movement
            .set_directions([MovementDirection::Stopped; 2], false, &mut r.physics, res)?;
        if cast.times[index]>=0 {
            cast.times[index] = cast.times[index]
                .wrapping_mul(1000)
                .checked_div(r.movement.animation_rate)
                .context("zero casting rate")?;
        }
        r.action.finish_common_entry(request, res)?;
        // 4E8C7C..4E8CC9 在瞬发动作补时之前登记进度，倍率已在上面应用一次。
        cast.gauge_ms = (index == 0 && cast.rates[0] == RateSource::Cast as i32).then_some(cast.times[0]);
        if index == 0 && cast.times[0] == 0 {
            let (_, ani) = GetCurrentAnimation(&res.motions).context("empty casting motion")?;
            res.motions
                .seek_frame(GetAniFrameNumber(ani) as i32 - 1, res.now_ms)?;
            cast.times[0] = 70;
        }
        r.character
            .finish_common_entry(&mut r.action, CharacterState::Casting, res)?;
        r.casting = Some(cast);
        Ok(cast)
    }
    /// 6F65F1 在公共入口完成后再次写入速度。仅准备段同时折半已换算的准备时间和原出手时间。
    pub(crate) fn double_throw(r:&mut CharacterRuntime)->Result<()> {
        let Some(cast)=r.casting.as_mut().filter(|c|c.item_style == CastingStyle::Throw) else {return Ok(())};
        let rates=[r.movement.movement_rate.wrapping_mul(2),r.movement.animation_rate.wrapping_mul(2)];
        r.movement.SetStaticSpeedInfo([0;2],rates,[1.;2],&mut r.physics,&mut r.resources)?;
        if cast.getThrowState()==CastingPhase::Preparing {cast.times=cast.times.map(|v|v/2);}
        Ok(())
    }
    /// 74E354 在普通施法已经按施放速度换算后读取准备时长，作为额外蓄力的起点。
    pub(crate) fn getThrowChargeTime(&self)->i32 {self.times[0]}
    /// 6E32B9 取已按来源速度修正的出手时长，供动作同步的屏幕震动共用。
    pub(crate) fn getThrowShootTime(&self)->i32 {self.times[1]}
    /// 74E37C 写入 -1 关闭公共自动出手，派生蓄力仍共用同一状态时钟与读条。
    pub(crate) fn hold_preparation(&mut self) {self.times[0]=-1;}
    /// 4C2948..4C2A33。两端各自消费一次完成效果，等待对端出手通知时也不能重复创建。
    pub(crate) fn update_gauge(
        r: &mut CharacterRuntime,
        following: &mut Vec<FollowingEffect>,
    ) -> Result<()> {
        if r.casting_gauge_width() == Some(GAUGE_WIDTH) {
            let clip = r
                .resources
                .end_of_casting
                .as_ref()
                .context("missing casting effect")?;
            following.push(FollowingEffect {
                variation: [0; 2],
                path: clip.path.into(),
                animation: clip.start(r.resources.now_ms)?,
                mirrored: false,
                offset: completion_offset(r.height),
            });
            if matches!(
                GetState(&r.action),
                CharacterState::Buff | CharacterState::JobSpecific(_)
            ) {
                r.common_skills.gauge_ms = None;
            } else if let Some(cast) = &mut r.casting {
                cast.gauge_ms = None;
            }
        }
        Ok(())
    }
    /// 4EA690 只向公共状态队列请求下一段，不在输入端生成攻击对象。
    pub fn update(r: &mut CharacterRuntime) {
        let Some(cast) = r.casting else { return };
        if !IsMyControlObject(r)
            || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full
            || GetState(&r.action) != CharacterState::Casting
        {
            return;
        }
        let elapsed = r.resources.GetStateTimer();
        let phase = cast.getThrowState();
        let duration = match phase {
            CastingPhase::Preparing => cast.getThrowChargeTime(),
            CastingPhase::Casting => cast.getThrowShootTime(),
            CastingPhase::Recovery => {
                // 4ED896 选择目标超时后对自身释放。该阶段不索引两项动作时长。
                const TARGET_TIMEOUT_MS: i32 = 10_000;
                if elapsed >= TARGET_TIMEOUT_MS {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::Casting,
                        vec![CASTING],
                        0,
                        true,
                    );
                }
                return;
            }
            CastingPhase::Unrecognized(_) => return,
        };
        if duration>=0 && elapsed >= duration {
            let (state, args) = if phase == CastingPhase::Preparing {
                let users=&r.common_skills.party_targets;
                let args=if cast.target_range.is_some() && users.len()>1{vec![RECOVERY]}else{vec![CASTING]};
                (CharacterState::Casting, args)
            } else {
                (cast.completion.unwrap_or(CharacterState::Standing), vec![])
            };
            AddSetStatePacketActiveObject(&mut r.queue, state, args, 0, true);
        }
    }
}

#[cfg(test)]
#[path = "casting_owners_test.rs"]
mod owners_test;
