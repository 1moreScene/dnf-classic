//! 712DF9、725192、708BBB。C4 首次装配、再次投掷、长按引爆和 1A 投掷通知。
use super::*;
use crate::global::animation::{GetCurrentAnimation, IsEnd};
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::{
    character::{
        charge::{ChargeInput, ChargeTime, SkillHold},
        motion_player::AttackSelection,
        movement_control::RateSource,
        skill_use::SkillUseOptions,
    },
    jobs::gunner::GunnerState,
    passive_object::{EffectClip, GraphicObject, GraphicReference},
    skill::CoolTimeRequest,
};
use dnf_protocol::peer::SkillEffectPacket;
use std::collections::BTreeSet;

mod contact;
mod inventory;
use crate::character::state::CastingStyle;
use crate::global::network::SendChangeSkillEffectPacket;
use inventory::Inventory;

pub(in crate::jobs) const C4: i32 = 77;
const OBJECT: u16 = SpitfireObject::C4Remote as u16;
const READY_MOTION: usize = 47;
const THROW_MOTION: usize = 48;
const ATTACK: AttackSelection = AttackSelection::Extra(6);
// 725202 的两段均用速度类别三。原 CHR 投掷动作索引一。
const CAST_RATE: i32 = RateSource::JumpAttack as i32;
const THROW_LAYER: i32 = 1;
const CAST_MOTION: i32 = 1;

/// 按职业选取投掷附层偏移和引爆语音。两职业仍从各自的 CHR 与 SKL 装载。
pub(in crate::jobs) struct Presentation {
    pub(in crate::jobs) offset: [i32; 2],
    pub(in crate::jobs) sound: &'static str,
}
pub(super) const MALE: Presentation = Presentation {
    offset: [0, 0],
    sound: "GN_C4_FIRE",
};

/// 712E20、725202、70A807 按两职业各自的 SKL 静态表取值，S4 起由受体类型选列。
#[repr(i32)]
enum StaticColumn {
    ReleaseMs = 0,
    DurationMs = 1,
    Stock = 2,
    LimitPerTarget = 3,
    FirstSlowRate = 4,
    PrepareMs = 7,
}

/// 70A93D…70AAC4 的 15h 参数和附加区按等级表原列号读取。
#[repr(i32)]
enum LevelColumn {
    FixedDamage = 0,
    BlastPercent = 1,
    MoveSlow = 2,
    AttackSlow = 3,
}

/// 712E20 只接受与角色装备状态精确匹配的原参数。
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
enum Activation {
    Continue = 0,
    Equip = 1,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Throw {
    Idle,
    Ready,
    InFlight,
    Attached,
}

pub(super) struct Remote {
    definition: Arc<ObjectDefinition>,
    atk: u32,
    motion: EffectClip,
    hit: EffectClip,
    delay: i32,
    threshold: i32,
    presentation: Presentation,
    inventory: Option<Inventory>,
    keys: ChargeInput,
    phase: Throw,
    notification: Option<SkillEffectPacket<0>>,
}

impl Remote {
    /// 判定投掷动作，未知职业状态不在此处消费。
    pub(super) fn handles(state: CharacterState) -> bool {
        state.job::<GunnerState>() == Some(GunnerState::C4Remote)
    }
    /// 同一装配状态同时决定快捷栏、消耗和动作请求参数。
    fn activation(&self) -> Activation {
        if self.inventory.is_some() {
            Activation::Continue
        } else {
            Activation::Equip
        }
    }
    /// 7251B0 只有续投或空仓引爆覆盖公共消耗选项，快捷栏与执行共用。
    pub(super) fn cost_override(&self) -> Option<SkillUseOptions> {
        self.inventory.as_ref().map(|_| SkillUseOptions::NO_COST)
    }
    /// 库存结束后视为零，末枚飞行中仍允许附着。
    fn stock(&self) -> i32 {
        self.inventory
            .as_ref()
            .map_or(0, |s| s.load.getRemainLoadNumber())
    }
    /// 712F32、712F47 准备与投掷使用同一份 ETC ATK 6。
    pub(super) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        sd: &dnf_pvf::sd::Document,
        presentation: Presentation,
    ) -> Result<Self> {
        for i in [READY_MOTION, THROW_MOTION] {
            r.resources.motions.load_extra(a, i, r.resources.now_ms)?;
        }
        Casting::load_pair(a, r, CAST_MOTION as usize)?;
        Ok(Self {
            definition: Arc::new(ObjectDefinition::load(a, OBJECT.into())?),
            atk: r
                .resources
                .load_attack(a, ATTACK)?
                .context("missing C4Remote ATK")?,
            motion: EffectClip::load(a, "character/gunner/effect/animation/c4remote/throw.ani")?,
            hit: EffectClip::load(a, "character/gunner/effect/animation/c4remote/hit.ani")?,
            delay: sd.int("c4 explosion delay")?,
            threshold: sd.int("c4 explosion input time")?,
            presentation,
            inventory: None,
            phase: Throw::Idle,
            keys: Default::default(),
            notification: None,
        })
    }

    /// 7251B0 两个消耗开关取同一状态，只有首次启动扣除 MP 和材料。
    #[allow(non_snake_case)]
    pub(super) fn checkExecutableSkill_C4Remote(
        &mut self,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        if GetSkillLevel(input.skills, C4) <= 0 || !self.keys.matched(input, C4)? {
            return Ok(false);
        }
        let activation = self.activation();
        if !input.use_skill(
            C4,
            self.cost_override().unwrap_or(SkillUseOptions::STANDARD),
        )? {
            return Ok(false);
        }
        if self.stock() <= 0 && activation == Activation::Continue {
            Self::trigger(
                GetSkill(input.skills, C4).context("missing C4 skill")?,
                &mut input.environment.modifier,
                queue,
            );
        } else {
            AddSetStatePacketActiveObject(
                queue,
                CharacterState::for_job(GunnerState::C4Remote),
                vec![activation as i32],
                0,
                true,
            );
        }
        Ok(true)
    }

    /// 725202 与 725451 的请求与接收共用同一参数向量，读取顺序保留 S7、S0。
    fn trigger_arguments(s: &CNRDSkill, m: &mut SkillModifierChain) -> [i32; 8] {
        [
            CastingPhase::Preparing.native_code(),
            CastingStyle::Normal.native_code(),
            C4,
            GetIntData(s, StaticColumn::PrepareMs as i32, Some(m)),
            GetIntData(s, StaticColumn::ReleaseMs as i32, Some(m)),
            CAST_MOTION,
            CAST_RATE,
            CAST_RATE,
        ]
    }
    /// 长按和空仓都交给公共施法仲裁。
    fn trigger(s: &CNRDSkill, m: &mut SkillModifierChain, queue: &mut StateRequestQueue) {
        AddSetStatePacketActiveObject(
            queue,
            CharacterState::Casting,
            Self::trigger_arguments(s, m).to_vec(),
            0,
            true,
        );
    }

    /// 712E20 第一次创建持续附加，后续准备不会刷新持续时间或装填量。
    #[allow(non_snake_case)]
    pub(super) fn onSetState_C4Remote(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        let s = GetSkill(&r.skills, C4)
            .filter(|s| s.level > 0)
            .context("unlearned C4")?;
        ensure!(
            entry.arguments == [self.activation() as i32]
                && (self.inventory.is_none() || self.stock() > 0),
            "invalid C4 activation"
        );
        if self.inventory.is_none() {
            self.inventory = Some(Inventory::equip(s, m, r.resources.now_ms));
        }
        basic::stationary_extra(
            r,
            entry,
            READY_MOTION,
            Some(self.atk),
            RateSource::JumpAttack,
        )?;
        self.phase = Throw::Ready;
        Ok(())
    }

    /// 708BC0…708C19 只在收到 1A 时切换 48 并扣一个库存。
    fn throw(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) -> Result<()> {
        let inventory = self.inventory.as_mut().context("C4 throw without stock")?;
        ensure!(
            self.phase == Throw::Ready && inventory.load.getRemainLoadNumber() > 0,
            "C4 throw without ready animation"
        );
        self.phase = Throw::InFlight;
        // 末枚仍可附着。空仓冷却要等动作离开且没有受体或本次装配失效。
        inventory.load.decreaseLoadCount();
        basic::select_extra_motion(r, THROW_MOTION)?;
        fx.AddStateLayerAnimation(r, THROW_LAYER, &self.motion, self.presentation.offset)
    }

    /// 7184A5…71855D 在出手时按当前存活列表顺序写入每枚延迟。
    pub(super) fn cast(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let s = GetSkill(&r.skills, C4)
            .filter(|s| s.level > 0)
            .context("unlearned C4")?;
        ensure!(self.inventory.is_some(), "C4 no longer active");
        if entry.arguments.first() == Some(&CastingPhase::Preparing.native_code()) {
            ensure!(
                entry.arguments == Self::trigger_arguments(s, m),
                "invalid C4 trigger"
            );
        }
        let c = Casting::enter_with_rate(r, entry, CAST_RATE, CAST_MOTION)?;
        if c.phase == CastingPhase::Preparing {
            r.resources.play(self.presentation.sound);
        } else if IsMyControlObject(r) {
            for (i, o) in w
                .instances
                .iter_mut()
                .filter(|o| o.c4_target().is_some())
                .enumerate()
            {
                o.detonate_c4(i as i32 * self.delay, r.resources.now_ms)?;
            }
        }
        Ok(())
    }

    /// 7253DA 保留首次匹配的按键组。第一枚尚无对象可引爆，按住也按原动画结束时投掷。
    #[allow(non_snake_case)]
    pub(super) fn onProc_C4Remote(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        held: &BTreeSet<i32>,
    ) -> Result<()> {
        let Some(inventory) = &self.inventory else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        let installed = w.has_attached_slow();
        let casting = r
            .casting
            .is_some_and(|c| c.item_style == CastingStyle::Normal.native_code() && c.skill == C4);
        if r.hp.dead
            || !casting
                && (inventory.expired(now)
                    || matches!(self.phase, Throw::Idle | Throw::Ready)
                        && inventory.load.getRemainLoadNumber() <= 0
                        && !installed)
        {
            self.end(r, env, w)?;
            if IsMyControlObject(r) && !r.hp.dead && Self::handles(GetState(&r.action)) {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            }
            return Ok(());
        }
        if !IsMyControlObject(r) || !Self::handles(GetState(&r.action)) {
            return Ok(());
        }
        self.onProcCon_C4Remote(r, env, fx, held, installed)
    }

    /// 7253DA 只有控制席读取本次发动键组并产生一次投掷通知。观察席等待 1Ah。
    #[allow(non_snake_case)]
    fn onProcCon_C4Remote(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        held: &BTreeSet<i32>,
        installed: bool,
    ) -> Result<()> {
        let finished = GetCurrentAnimation(&r.resources.motions).is_some_and(|(_, a)| IsEnd(a));
        if self.phase == Throw::Ready {
            if installed
                && self
                    .keys
                    .isDownSkillLastKey(&env.bindings, held, &r.resources)
            {
                if ChargeTime::elapsed(&r.resources) >= self.threshold {
                    Self::trigger(
                        GetSkill(&r.skills, C4).context("missing C4 skill")?,
                        &mut env.modifier,
                        &mut r.queue,
                    );
                }
            } else if finished {
                self.throw(r, fx)?;
                SendChangeSkillEffectPacket(r.network_identity, C4 as u8, &mut self.notification);
            }
        } else if matches!(self.phase, Throw::InFlight | Throw::Attached) && finished {
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
        }
        Ok(())
    }

    /// 71AB01 保证失效后只开始一次技能冷却。已转为状态三的炸弹继续播放。
    fn end(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if self.inventory.take().is_none() {
            return Ok(());
        }
        for o in &mut w.instances {
            o.discard_c4()?;
        }
        r.skills.start_cool_time(
            C4,
            CoolTimeRequest {
                level: -1,
                multiplier: 1.,
                duration_override_ms: None,
                now_ms: r.resources.now_ms,
            },
            Some(&mut env.owner()),
        )?;
        Ok(())
    }

    /// 70C842 清理投掷附层，准备段被打断不扣未交付的余量。
    #[allow(non_snake_case)]
    pub(super) fn onEndState_C4Remote(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        next: CharacterState,
    ) -> Result<()> {
        if Self::handles(GetState(&r.action)) {
            self.phase = Throw::Idle;
            fx.animations.retain(|e| e.path != self.motion.path);
            if self.stock() <= 0 && !w.has_attached_slow() {
                self.end(r, env, w)?;
            }
        }
        if next != CharacterState::Casting
            && r.casting.is_some_and(|c| {
                c.item_style == CastingStyle::Normal.native_code()
                    && c.skill == C4
                    && c.phase == CastingPhase::Casting
            })
        {
            self.end(r, env, w)?;
        }
        Ok(())
    }

    /// 70B65B 旧房的附着目标被移除。还有库存时不因物件列表清空而提前撤销角色附加。
    #[allow(non_snake_case)]
    pub(super) fn onEndMap_C4Remote(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        self.notification = None;
        if let Some(inventory) = &mut self.inventory {
            inventory.expected = None;
        }
        if self.stock() <= 0 {
            self.end(r, env, w)?;
        }
        Ok(())
    }

    /// 725416 键组进度沿用公共状态计时，触控不自行合成长按。
    pub(super) fn hold(&self, r: &CharacterRuntime, w: &ObjectWorld) -> SkillHold {
        if self.phase == Throw::Ready && w.has_attached_slow() {
            SkillHold::active(ChargeTime::elapsed(&r.resources), self.threshold)
        } else {
            SkillHold::default()
        }
    }

    /// 4F8E50 在原通知提交时点消费一次，保持与同帧 05h 的先后关系。
    pub(super) fn take_notification(&mut self) -> Option<SkillEffectPacket<0>> {
        self.notification.take()
    }

    /// 945CFC…708BBB 只消费本角色且处于准备段的一次空载荷 1Ah。
    #[allow(non_snake_case)]
    pub(super) fn onChangeSkillEffect_C4Remote(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        p: SkillEffectPacket<0>,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || r.network_identity != Some(p.identity)
            || p.skill != C4 as u8
            || self.phase != Throw::Ready
            || self.inventory.is_none()
        {
            return Ok(false);
        }
        self.throw(r, fx)?;
        Ok(true)
    }
}
