//! 天击。起手采样纵向，首次达到第 1 帧时只处理本次动作。
use crate::jobs::constants::mage as skill_id;
use super::{MAGIC_MISSILE, MageState};
use crate::{
    character::{
        StateRequestQueue,
        action_entry::ActionEntryRequest,
        actions::CommonActionControl,
        casting::Casting,
        movement::MovementDirection,
        movement_control::RateSource,
        runtime::CharacterRuntime,
        skill_control::{CastingSkillValues, PlayerSkillInput},
        skill_use::SkillUseOptions,
        state::{CharacterState, PauseKind},
    },
    global::{
        attack::SetCurrentAttacknBackForce,
        motion::GetOppositeDirection,
        object::{GetDirection, IsMyControlObject},
        state::AddSetStatePacketActiveObject,
    },
    jobs::{
        basic::{self, Launch, LaunchPhase},
        player::PlayerEffects,
    },
    skill::SkillModifierChain,
};
use anyhow::Result;

pub(in crate::jobs) struct UpperSwing {
    vertical: MovementDirection,
}

/// 原职业入口的技能下标、参数与 CHR 资源索引。
pub(in crate::jobs) fn launch() -> Launch {
    Launch {
        preload: 0..1,
        state: CharacterState::for_job(MageState::UpperSwing),
        skill: skill_id::UPPER_SWING,
        passive: skill_id::CANCEL_UPPER_SWING,
        arguments: &[skill_id::UPPER_SWING],
        motion: 2,
        attack: 1,
        effects: &["character/mage/effect/animation/upperswing.ani"],
    }
}

/// 736DB8 龙牙命中另开天击，保留 56B360 的允许位判定和后续魔法星弹匹配顺序。
pub(in crate::jobs) fn process_ground(
    control: &CommonActionControl,
    input: &mut (impl PlayerSkillInput + CastingSkillValues),
    queue: &mut StateRequestQueue,
) -> Result<bool> {
    let thrust = control.controlling
        && control.pause_kind != PauseKind::Full
        && control.state.job::<MageState>() == Some(MageState::Thrust);
    if !basic::ground_skill_allowed(control) && !thrust {
        return Ok(false);
    }
    let z = launch();
    if basic::request_skill(input, queue, z.skill, z.state, z.arguments)? {
        return Ok(true);
    }
    if input.match_skill(MAGIC_MISSILE)?.is_none()
        || !input.use_skill(MAGIC_MISSILE, SkillUseOptions::STANDARD)?
    {
        return Ok(false);
    }
    let args = Casting::arguments(
        MAGIC_MISSILE,
        input.casting_time(MAGIC_MISSILE)?,
        input.static_skill_data(MAGIC_MISSILE, 0)?,
        0,
    );
    Ok(AddSetStatePacketActiveObject(
        queue,
        CharacterState::Casting,
        args.to_vec(),
        1,
        true,
    ))
}

/// B134 74740C..7475D1。技能列的读取顺序、武器命中声和角色入态后挂层时点独立于移动控制权。
#[allow(non_snake_case)]
pub(in crate::jobs) fn onSetState_UpperSwing(
    r: &mut CharacterRuntime,
    request: ActionEntryRequest,
    attack: u32,
    modifier: &mut SkillModifierChain,
    effects: &mut PlayerEffects,
) -> Result<LaunchPhase> {
    launch().begin(
        r,
        &request,
        attack,
        modifier,
        RateSource::Attack,
        |v, info| {
            let percent = v.percent(0);
            let fixed = v.damage(4);
            let lift = v.level(2);
            SetCurrentAttacknBackForce(info, v.level(3));
            (percent, fixed, lift, 1. + v.level(1) as f32 * 0.001)
        },
    )?;
    r.resources.play("WZ_PRE_HEAVENHIT");
    r.resources.play("HEAVEN_HIT_MOVE");
    r.resources.motions.attack.hit_wav = r.resources.weapon_sound(1);
    let pending = if IsMyControlObject(r) {
        let vertical = r.resources.input_directions[1];
        basic::decelerate(r, 0, 360, -1800)?;
        basic::decelerate(r, 1, 300, -1500)?;
        basic::directions(r, [GetDirection(&r.resources), vertical])?;
        LaunchPhase::Mage(UpperSwing { vertical })
    } else {
        LaunchPhase::Complete
    };
    basic::finish_motion(r, request)?;
    effects.attach(r, 1., 0)?;
    Ok(pending)
}

impl UpperSwing {
    /// B130 73C534..73C5F1。跨过第 1 帧时按当下控制权设置横向速度，纵向反转起手输入。
    #[allow(non_snake_case)]
    pub(in crate::jobs) fn onProc_UpperSwing(
        &mut self,
        r: &mut CharacterRuntime,
        frame: i32,
    ) -> Result<bool> {
        if frame < 1 {
            return Ok(false);
        }
        if IsMyControlObject(r) {
            basic::decelerate(r, 0, 500, -1500)?;
            basic::directions(
                r,
                [
                    GetDirection(&r.resources),
                    GetOppositeDirection(self.vertical),
                ],
            )?;
        }
        r.resources.play("HEAVEN_HIT");
        r.resources.play("WZ_HEAVEN_HIT");
        Ok(true)
    }
}
