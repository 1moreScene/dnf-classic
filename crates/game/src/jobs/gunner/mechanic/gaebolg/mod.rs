//! CNGunner 723E70、6FDC40。出拳动作只控制开关，实际攻击由独立对象执行。
use crate::global::animation::GetCurrentFrameIndex;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::GetSkillLevel;
use crate::global::state::AddSetStatePacketActiveObject;
use crate::{
    character::{
        StateRequestQueue,
        action_entry::ActionEntryRequest,
        actions::CommonActionControl,
        movement::MovementDirection as Direction,
        movement_control::RateSource,
        runtime::CharacterRuntime,
        skill_control::PlayerSkillInput,
        state::{CharacterState, PauseKind},
    },
    jobs::{basic, gunner::GunnerState, player::PlayerEffects},
    passive_object::{EffectClip, ObjectDefinition, ObjectWorld},
    skill::SkillModifierChain,
};
use anyhow::Result;
use dnf_protocol::peer::StationaryObjectPacket;
use dnf_pvf::Archive;
use std::sync::Arc;

pub(crate) use crate::jobs::constants::gunner::GAEBOLG_PUNCH as PUNCH;
use dnf_protocol::peer::GAEBOLG_DATA_SIZE;
pub(super) use dnf_protocol::peer::GAEBOLG_PUNCH as OBJECT;
const MOTION: usize = 59;
const SWITCH: &str = "character/gunner/effect/animation/gaebolgpunch.ani";
const CLICK: &str = "character/gunner/effect/animation/gaebolgpunchclick.ani";

mod object;
/// 71EDBA 只要求跨过第 4 帧，跳帧也要触发一次。
const PRESS_FRAME: i32 = 4;
const SWITCH_LAYER: i32 = 0x867;

/// 第四帧与 15h 可能先后到达。提前收到时仍要播放一次点击，不能再创建实例。
enum Switch {
    Ready,
    ReceivedEarly,
    Waiting(StationaryObjectPacket<GAEBOLG_DATA_SIZE>),
    Pressed,
}

pub(in crate::jobs::gunner) struct Punch {
    definition: Arc<ObjectDefinition>,
    switch: EffectClip,
    click: EffectClip,
    gate_x: i32,
    phase: Switch,
}

impl Punch {
    /// 用职业枚举解码。未识别的状态继续交由原来的职业入口处理。
    pub(in crate::jobs::gunner) fn handles(state: CharacterState) -> bool {
        state.job::<GunnerState>() == Some(GunnerState::GaebolgPunch)
    }

    /// 723E56 和 7112B5 在任何退出清理之前拒绝无效请求。
    pub(in crate::jobs::gunner) fn accepts(
        r: &CharacterRuntime,
        request: &crate::character::StateRequest,
    ) -> bool {
        request.arguments.is_empty()
            && GetSkillLevel(&r.skills, PUNCH) > 0
            && GetState(&r.action) != request.state
    }
    /// 7112B5 从 CHR 额外槽 59 取本体，71EE5F 的有符号偏移来自 Gunner.sd。
    pub(super) fn load(a: &Archive, r: &mut CharacterRuntime) -> Result<Self> {
        r.resources
            .motions
            .load_extra(a, MOTION, r.resources.now_ms)?;
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?;
        Ok(Self {
            definition: Arc::new(ObjectDefinition::load(a, OBJECT.into())?),
            switch: EffectClip::load(a, SWITCH)?,
            click: EffectClip::load(a, CLICK)?,
            gate_x: sd.int("gp gate x offset")?,
            phase: Switch::Ready,
        })
    }

    /// 723E56…723EB0 仅站立和跑步查询技能。状态 34 不带参数。
    #[allow(non_snake_case)]
    pub(in crate::jobs::gunner) fn checkExecutableSkill_GaebolgPunch(
        c: &CommonActionControl,
        input: &mut impl PlayerSkillInput,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        if !c.controlling
            || c.pause_kind == PauseKind::Full
            || !matches!(c.state, CharacterState::Standing | CharacterState::Running)
            || input.match_skill(PUNCH)?.is_none()
        {
            return Ok(false);
        }
        basic::request_matched_skill(
            input,
            queue,
            PUNCH,
            CharacterState::for_job(GunnerState::GaebolgPunch),
            &[],
        )
    }

    /// 7112B5…7113AD 两轴停下，角色额外动作与层 867h 同步重新开始。
    #[allow(non_snake_case)]
    pub(in crate::jobs::gunner) fn onSetState_GaebolgPunch(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        // 已在职业预检中核对技能、参数与重入。退出旧状态后不再做第二次判断。
        basic::stationary_extra(r, entry, MOTION, None, RateSource::Cast)?;
        r.resources.play("GN_GPUNCH_01");
        self.phase = Switch::Ready;
        fx.AddStateLayerAnimation(r, SWITCH_LAYER, &self.switch, [0; 2])
    }

    /// 70C6CB 退出本体时只卸开关，已经离手的拳和按键火花不再依赖施放者动作。
    #[allow(non_snake_case)]
    pub(super) fn onEndState_GaebolgPunch(&mut self, fx: &mut PlayerEffects) {
        fx.remove_state_layers(CharacterState::for_job(GunnerState::GaebolgPunch));
        self.phase = Switch::Ready;
    }

    /// 71EDBA、723EB0 分别检查首次到达第 4 帧及动作结束；分离按键时的场景特效。
    #[allow(non_snake_case)]
    pub(in crate::jobs::gunner) fn onProc_GaebolgPunch(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if !Self::handles(GetState(&r.action))
            || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full
        {
            return Ok(());
        }
        let Some(s) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        if matches!(self.phase, Switch::Ready | Switch::ReceivedEarly)
            && GetCurrentFrameIndex(&s) >= PRESS_FRAME
        {
            if matches!(self.phase, Switch::Ready) {
                let packet = self.packet(r, m)?;
                if IsMyControlObject(r) {
                    self.create(w, packet, now, true)?;
                    self.phase = Switch::Pressed;
                } else {
                    self.phase = Switch::Waiting(packet);
                }
            } else {
                self.phase = Switch::Pressed;
            }
            w.effects.push(self.click.CreateDrawOnlyObject(
                now,
                r.position(),
                GetDirection(&r.resources) == Direction::Right,
            )?);
            r.resources.play("GN_GPUNCH_02");
            r.resources.play("SG_KNOCK");
        }
        if IsMyControlObject(r) {
            Self::onProcCon_GaebolgPunch(&mut r.queue, s.finished);
        }
        Ok(())
    }

    /// 723EB0 出手、音效与开关更新之后，只有控制席在动作结束时提交站立请求。
    #[allow(non_snake_case)]
    fn onProcCon_GaebolgPunch(queue: &mut StateRequestQueue, finished: bool) {
        if finished {
            AddSetStatePacketActiveObject(queue, CharacterState::Standing, vec![], 0, true);
        }
    }
}

impl PlayerEffects {
    /// 67343F…6734C9 施放者直接推镜，观察席只在拳端投影仍在屏幕内时接受。离屏的请求同样消耗一次。
    pub fn receive_gaebolg_zoom(
        &mut self,
        world: &mut ObjectWorld,
        now: i32,
        visible: impl Fn([i32; 3]) -> bool,
    ) {
        for point in world
            .instances
            .iter_mut()
            .filter_map(|o| o.take_gaebolg_zoom())
        {
            if visible(point) {
                self.zoom(now, 1.2, 200, 400, point, [true; 3]);
            }
        }
    }
}
