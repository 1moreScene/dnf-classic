//! 4E8AED、4ED45F 的普通施法状态。控制端推进阶段，接收端按状态参数选择动作。
use crate::global::animation::{GetAniFrameNumber, GetCurrentAnimation};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{
    action_entry::{ActionEntryEnvironment, ActionEntryRequest, ActionMotion, CommonActionState},
    movement::MovementDirection,
    runtime::CharacterRuntime,
    state::{CastingPhase, CharacterState, PauseKind},
};
use crate::{
    jobs::player::FollowingEffect, passive_object::EffectClip,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;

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
    pub item_style: i32,
    fixed: [i32; 2],
    pub phase: CastingPhase,
    /// 77E6F0 的职业回调可指定正常结束后的状态。中断时不执行。
    pub(crate) completion: Option<CharacterState>,
    times: [i32; 2],
    rates: [i32; 2],
    gauge_ms: Option<i32>,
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
        [0, 0, skill, prepare, release, motion, 4, 4]
    }
    /// 完整的首段参数跨阶段保存，后续状态通知只需阶段编号。
    pub fn enter(r: &mut CharacterRuntime, request: ActionEntryRequest) -> Result<Self> {
        Self::enter_with_rate(r,request,4,0)
    }
    /// 4E8BC4 各职业允许的出手速度类型由调用方指定，不能让其他职业借用卡赞的参数。
    pub(crate) fn enter_with_rate(r:&mut CharacterRuntime,request:ActionEntryRequest,release_rate:i32, motion:i32)->Result<Self>{
        Self::resolve(r, &request.arguments, release_rate, motion, false)?.apply(r, request)
    }

    /// 4E8AED 投掷和放置先于职业施法处理。后续只有 [1] 的出手沿用首段物品标记。
    pub(crate) fn is_item_request(r: &CharacterRuntime, args: &[i32]) -> bool {
        matches!(args, [0, 1 | 2, ..])
            || args == [1] && r.casting.is_some_and(|c| c.item_style != 0)
    }

    /// 7407DD 保留法师扩展的蓄力、目标和空中参数。退出旧动作前先核实两段动作组。
    pub(crate) fn resolve_mage(r: &CharacterRuntime, args: &[i32]) -> Result<Self> {
        let motion = if args.first() == Some(&0) {
            *args.get(5).context("missing mage casting motion")?
        } else {
            r.casting.context("mage cast without preparation")?.motion as i32
        };
        ensure!((0..=3).contains(&motion), "invalid mage casting motion");
        Self::resolve(r, args, 4, motion, true)?.check_motion(r)
    }

    /// 58B66A 的物品准备和后续出手沿用公共解码。拒绝不完整的请求前不解除在途施法。
    pub(crate) fn resolve_item(r: &CharacterRuntime, args: &[i32]) -> Result<Self> {
        Self::resolve(r, args, 4, 0, false)?.check_motion(r)
    }

    /// 选点保留旧动作，其他阶段必须能选中本次要安装的主体。
    fn check_motion(self, r: &CharacterRuntime) -> Result<Self> {
        if self.phase != CastingPhase::Recovery {
            self.body_motion(r)?;
        }
        Ok(self)
    }

    /// 4E8AED 准备和出手各查所属的 CHR 动作。预检与提交共用动作选择，缺失时不先撤销旧施法。
    fn body_motion(&self, r: &CharacterRuntime) -> Result<super::motion_player::BodyMotion> {
        let action = if self.item_style == 2 {
            ActionMotion::Waiting
        } else if self.phase == CastingPhase::Preparing {
            ActionMotion::ThrowPrepare
        } else {
            ActionMotion::ThrowRelease
        };
        r.resources.motions.body_motion(action, self.motion).context("throw motion missing")
    }

    /// 各职业只解析一次参数，准备、移动施法、选点和出手均读取进入前的原状态。
    fn resolve(
        r: &CharacterRuntime,
        args: &[i32],
        release_rate: i32,
        motion: i32,
        native_mage: bool,
    ) -> Result<Self> {
        let cast = match args {
            // 73539B、735529 连续施法阶段。准备项 -1 由输入或超时触发，不再重复计算施放速度。
            &[0,0,55,-1,release,3,0,4] if native_mage && release>=0
                && r.casting.is_some_and(|v|v.skill==55 && v.phase==CastingPhase::Casting) =>
                Self{skill:55,motion:3,item_style:0,phase:CastingPhase::Preparing,completion:None,
                    times:[-1,release],rates:[0,4],fixed:[1000;2],target_range:None,gauge_ms:None},
            &[0,0,59,prepare,release,1,0,0,1000,1000,-1,0,0,speed] if native_mage && prepare>=0 && release>=0
                && (1..=i32::MAX/10).contains(&speed)
                && r.casting.is_some_and(|v|v.skill==59 && v.phase==CastingPhase::Casting) =>
                Self{skill:59,motion:1,item_style:0,phase:CastingPhase::Preparing,completion:None,
                    times:[prepare,release],rates:[0;2],fixed:[speed*10,1000],target_range:None,gauge_ms:None},
            // 74FEFD 出手端的速度来自本次请求第三项，两端应用相同的百分比。
            &[1, 0, speed]
                if native_mage
                    && GetState(&r.action) == CharacterState::Casting
                    && (1..=i32::MAX / 10).contains(&speed) =>
            {
                let mut cast = r.casting.context("casting without preparation")?;
                ensure!(
                    cast.getThrowIndex() == 59
                        && cast.getThrowState() == CastingPhase::Preparing
                        && cast.rates == [0; 2],
                    "invalid ice field release"
                );
                cast.phase = CastingPhase::Casting;
                cast.fixed[1] = speed * 10;
                cast
            }
            // 740F21..740F47 等待钻孔车落地，最后一项是控制席已抽取的实验档位。
            &[0,0,104,prepare,-1,1,4,0,1000,1000,-1,0,0,0..=2] if native_mage && prepare>=0 =>
                Self{skill:104,motion:1,item_style:0,phase:CastingPhase::Preparing,completion:None,
                    times:[prepare,-1],rates:[4,0],fixed:[1000;2],target_range:None,gauge_ms:None},
            // 74 的出手时间由落点队列决定，公共时钟保留 -1 哨兵。
            &[0,0,74,prepare,-1,2,4,0] if native_mage && prepare>=0 =>
                Self{skill:74,motion:2,item_style:0,phase:CastingPhase::Preparing,completion:None,
                    times:[prepare,-1],rates:[4,0],fixed:[1000;2],target_range:None,gauge_ms:None},
            // 726B56 发送显式两段速率，未开启弹药支援时没有第十一项选择范围。
            &[0,0,skill,prepare,release,index,4,4,a,b]
                if index==motion && release_rate==4 && prepare>=0 && release>=0 && a>0 && b>0 =>
                Self{skill,motion:motion as usize,item_style:0,phase:CastingPhase::Preparing,completion:None,
                    times:[prepare,release],rates:[4,4],fixed:[a,b],target_range:None,gauge_ms:None},
            // 78CE1E 和 790FF0 两阶段都用攻速，其他入口沿用施放速度。
            // 6EA1C1..6EA1DC 的抛沙两段均取来源二，调用者也必须明确选择二。
            &[0, 0, skill, prepare, release, index, first @ (2 | 3 | 4), rate]
                if index == motion && rate == release_rate && (first == 4 || first == rate)
                    && prepare >= 0 && (release >= 0 ||
                        // 7671CF、76726D 由角色或其物件决定结束，公共时钟不抢先退出。
                        !native_mage && skill==101 && release==-1 && index==2 && first==4 && rate==4 ||
                        // 7671CF 由正义审判物件进入状态 4 或 5 结束引导。
                        !native_mage && skill==81 && release==-1 && index==2 && first==4 && rate==4 ||
                        // 72582E 指定 -1，狙击结束转为由收枪动画计时。
                        !native_mage && skill==78 && release==-1 && index==3 && first==3 && rate==3) => Self {
                skill,
                target_range: None,
                item_style: 0,
                motion: motion as usize,
                fixed: [1000; 2],
                phase: CastingPhase::Preparing,
                completion: None,
                times: [prepare, release],
                rates: [first, rate],
                gauge_ms: None,
            },
            // 58B66A…58B754 的十项状态向量。4E8BA4 和 4E8BC4 读取两段各自的速度。
            &[0, style @ (1 | 2), item, prepare, release, 0, 0, 0, a, b]
                if prepare >= 0 && release >= 0 && a > 0 && b > 0 =>
            {
                Self {
                    skill: item,
                    target_range: None,
                    motion: 0,
                    item_style: style,
                    phase: CastingPhase::Preparing,
                    completion: None,
                    times: [prepare, release],
                    rates: [0; 2],
                    fixed: [a, b],
                    gauge_ms: None,
                }
            }
            // 4E8BFD 末项为目标距离，前两项速度倍率独立于两段动作。
            &[0,0,skill,prepare,release,index,first,rate,a,b,radius]
                if index==motion && rate==release_rate && prepare>=0 && release>=0 && radius>=0 && a>0 && b>0 =>
                Self{skill,motion:motion as usize,item_style:0,phase:CastingPhase::Preparing,completion:None,
                    times:[prepare,release],rates:[first,rate],fixed:[a,b],target_range:Some(radius),gauge_ms:None},
            [0,0,skill,prepare,release,index,4,rate,a,b,radius,charge,extra @ ..]
                if native_mage && extra.len()<=2 && *index==motion && *prepare>=0 && *release>=0
                    && *rate==if matches!(*skill,58|59) {0}else{4}
                    && *a>0 && *b>0 && *radius>=-1 && *charge>=0
                    && extra.first().is_none_or(|v|matches!(v,0|1)) =>
                Self{skill:*skill,motion:motion as usize,item_style:0,phase:CastingPhase::Preparing,completion:None,
                    times:[*prepare,*release],rates:[4,*rate],fixed:[*a,*b],target_range:(*radius>=0).then_some(*radius),gauge_ms:None},
            [2] if GetState(&r.action)==CharacterState::Casting => {
                let mut cast=r.casting.context("target selection without preparation")?;
                ensure!(cast.getThrowState()==CastingPhase::Preparing && cast.target_range.is_some(),"invalid target selection");
                cast.phase=CastingPhase::Recovery;
                cast.gauge_ms=None;
                cast
            }
            [1] | [1, _]
                if GetState(&r.action) == CharacterState::Casting
                    || native_mage
                        && args.len() == 2
                        && matches!(
                            GetState(&r.action),
                            CharacterState::Standing | CharacterState::Running
                        )
                        && r.casting.is_some() =>
            {
                let mut cast = r.casting.context("casting without preparation")?;
                ensure!(
                    (cast.getThrowState() == CastingPhase::Preparing || cast.getThrowState()==CastingPhase::Recovery
                        // 740D27 只查雷击间隔。首次准星出现后的出手动作尚未播完时也允许首次落雷。
                        || native_mage && cast.getThrowIndex()==55 && args==[1])
                    && (args.len()==1 || cast.target_range.is_some() || native_mage),
                    "duplicate cast release"
                );
                cast.phase = CastingPhase::Casting;
                cast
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
        cast.gauge_ms = (index == 0 && cast.rates[0] == 4).then_some(cast.times[0]);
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
        let Some(cast)=r.casting.as_mut().filter(|c|c.item_style==1) else {return Ok(())};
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
                        vec![1],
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
                let args=if cast.target_range.is_some() && users.len()>1{vec![2]}else{vec![1]};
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
