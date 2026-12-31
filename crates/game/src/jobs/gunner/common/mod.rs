//! 男女枪手共用的地面输入、回旋踢与后续动作。各自使用当前职业的 CHR 和技能表。
use crate::jobs::constants::gunner as skill_id;
use super::{Gunner, GunnerState, LIFT_SHOT, at_ranger_sonic, ranger, windmill::Windmill};
use crate::{
    attack::AttackInfo,
    character::{
        StateRequest, StateRequestQueue,
        action_entry::ActionEntryRequest,
        actions::CommonActionControl,
        runtime::CharacterRuntime,
        skill_control::PlayerSkillInput,
        state::{CharacterState, PauseKind},
    },
    global::{
        object::GetState,
        skill::{GetLevelData, GetSkill},
    },
    jobs::{
        BasicJob,
        basic::{ground_skill_allowed, multiply_skill_damage, request_skill},
        melee::MeleeEnd,
        player::PlayerEffects,
    },
    passive_object::ObjectWorld,
    skill::{SkillCollection, SkillModifierChain},
    world::{CNRDMap, PassiveObjectCollision},
};
use anyhow::{Result, ensure};
use dnf_pvf::Archive;
use fast_knee::{FastKnee, checkExecutableSkill_FastKnee};

pub(super) mod fast_knee;


/// 70E911、677890 分别在瞬踢和浮空弹的伤害换算后追加列 0、1，不重算已安装的固伤。
pub(super) fn apply_triple_clutch(
    skills: &SkillCollection,
    modifier: &mut SkillModifierChain,
    attack: &mut AttackInfo,
    column: i32,
) {
    if let Some(triple) = GetSkill(skills, skill_id::TRIPLE_CLUTCH).filter(|s| s.level > 0) {
        multiply_skill_damage(
            attack,
            GetLevelData(triple, column, triple.level, Some(modifier)),
        );
    }
}

/// 7218DF、724EE9 按当前状态短路查询，技能匹配可能改变指令优惠标记。
pub(in crate::jobs) fn process_ground(
    job: BasicJob,
    control: &CommonActionControl,
    input: &mut impl PlayerSkillInput,
    queue: &mut StateRequestQueue,
    basic_attack: bool,
) -> Result<bool> {
    // 7215CA 先查滑铲与倒地恢复窗口，只有这两个窗口额外接受普攻键。
    if Windmill::process_window(control, input, queue, basic_attack)? {
        return Ok(true);
    }
    if !control.controlling || control.pause_kind == PauseKind::Full {
        return Ok(false);
    }
    match control.state.job::<GunnerState>() {
        Some(GunnerState::Windmill) => {
            // 回旋中先查询三重控制，未成功才查询浮空劫击或音速劫击。
            return Ok(checkExecutableSkill_FastKnee(input, queue)?
                || request_skill(
                    input,
                    queue,
                    at_ranger_sonic::ID,
                    CharacterState::for_job(GunnerState::AirRaid),
                    &[],
                )?);
        }
        Some(GunnerState::FastKnee) => {
            return request_skill(
                input,
                queue,
                LIFT_SHOT,
                CharacterState::for_job(GunnerState::NormalAttackSkill),
                &[super::shooting::FINAL_SHOT, LIFT_SHOT],
            );
        }
        _ => {}
    }
    if !ground_skill_allowed(control) {
        return Ok(false);
    }
    if request_skill(
        input,
        queue,
        skill_id::WINDMILL,
        CharacterState::for_job(GunnerState::Windmill),
        &[skill_id::WINDMILL],
    )? {
        return Ok(true);
    }
    let launch = job.launch();
    // 721739 的 BBQ 也使用膝撞状态。72193F、721A1B 按顺序查询瞬踢和未携带目标的踏射。
    if request_skill(input, queue, launch.skill, launch.state, launch.arguments)?
        || request_skill(
            input,
            queue,
            super::heavy::BBQ,
            launch.state,
            &[super::heavy::BBQ],
        )?
        || checkExecutableSkill_FastKnee(input, queue)?
        || request_skill(
            input,
            queue,
            skill_id::PUNISHER,
            CharacterState::for_job(GunnerState::TryTread),
            &[],
        )?
    {
        return Ok(true);
    }
    ranger::request(input, queue)
}

pub(in crate::jobs) struct Melee {
    fast_knee: FastKnee,
    windmill: Windmill,
    air_raid: at_ranger_sonic::AirRaid,
}

impl Melee {
    /// 保持三组 CHR 缓存按原顺序装入，避免改变后续动作持有的攻击索引。
    pub(in crate::jobs) fn load(
        archive: &Archive,
        r: &mut CharacterRuntime,
        female: bool,
    ) -> Result<Self> {
        Ok(Self {
            fast_knee: FastKnee::load(archive, r)?,
            windmill: Windmill::load(archive, r, female)?,
            air_raid: at_ranger_sonic::AirRaid::load(archive, r, female)?,
        })
    }

    /// +104 的五个附层按原下标挂接，男女角色各选本职业资源。
    pub(in crate::jobs) fn paths(female: bool) -> &'static [&'static str] {
        if female {
            &[
                fast_knee::AT_EFFECT,
                "character/gunner/effect/animation/windmilldust1.ani",
                "character/gunner/effect/animation/windmilldust2.ani",
                "character/gunner/effect/animation/windmilldodgeat.ani",
                "character/gunner/effect/animation/atairraid.ani",
            ]
        } else {
            &[
                fast_knee::EFFECT,
                "character/gunner/effect/animation/windmilldust1.ani",
                "character/gunner/effect/animation/windmilldust2.ani",
                "character/gunner/effect/animation/windmilldodge.ani",
                "character/gunner/effect/animation/airraid.ani",
            ]
        }
    }

    /// 70D2B3 两层灰尘位于主体之前，回旋闪光位于第二前景层。
    pub(in crate::jobs) fn layer(&self, index: usize) -> i32 {
        match index {
            1 => -1,
            2 => -2,
            3 => 2,
            _ => 1,
        }
    }

    /// 70A7C5 以有效命中开启劫击，70A43D 的滑铲回旋窗口在 STUCK 分支之外。
    pub(in crate::jobs) fn hit(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        stuck: bool,
    ) -> Result<()> {
        at_ranger_sonic::AirRaid::contact(r, stuck)?;
        self.windmill.hit_window(r, modifier)
    }

    /// 旧动作退出、新状态成功接收后才登记起身窗口。
    pub(in crate::jobs) fn state_entered(
        &mut self,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
    ) {
        self.windmill.enter_window(r, modifier);
    }

    /// 在公共检查器采样本帧按键前更新允许位。
    pub(in crate::jobs) fn frame_commands(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        self.windmill.update_windows(r)?;
        self.fast_knee.frame_commands(r)
    }

    /// 瞬踢随主体结束回站立，回旋的收尾和劫击的跳跃仍由各自动作推进。
    pub(in crate::jobs) fn melee_end(&self, state: CharacterState) -> Option<MeleeEnd> {
        match state.job::<GunnerState>()? {
            GunnerState::FastKnee => Some(MeleeEnd::Standing),
            GunnerState::Windmill | GunnerState::AirRaid => Some(MeleeEnd::Job),
            _ => None,
        }
    }

    /// 7081EB 本体击倒时使用劫击自己的命中次数和技能列，未进入时不改写普通反应。
    pub(in crate::jobs) fn fall_arguments(
        &self,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        direction: crate::character::movement::MovementDirection,
        previous: Option<crate::character::state::DamagePhase>,
    ) -> Option<Vec<i32>> {
        self.air_raid
            .fall_arguments(r, modifier, direction, previous)
    }

    /// 按当前动作撤销房间内的移动目标，返回是否需要由公共角色切回站立。
    pub(in crate::jobs) fn leave_room(&mut self, r: &mut CharacterRuntime) -> bool {
        self.air_raid.leave_room(r)
    }

    /// 712C63…712CAD 收到合法劫击请求时，按本席地图和现存碰撞物预先求出落点。
    pub(in crate::jobs) fn prepare(
        &mut self,
        r: &CharacterRuntime,
        request: &StateRequest,
        modifier: &mut SkillModifierChain,
        map: &CNRDMap,
        objects: &ObjectWorld,
    ) {
        if request.state.job::<GunnerState>() == Some(GunnerState::AirRaid)
            && at_ranger_sonic::AirRaid::accepts(r, request)
        {
            let active = objects
                .instances
                .iter()
                .filter_map(PassiveObjectCollision::from_instance)
                .collect::<Vec<_>>();
            self.air_raid.prepare(r, modifier, Some(map), &active);
        }
    }

    /// 先核对回旋转入劫击的条件，失败时不退出当前动作，也不重开命中窗口。
    pub(in crate::jobs) fn validate(
        &self,
        r: &CharacterRuntime,
        request: &StateRequest,
    ) -> Result<()> {
        if request.state.job::<GunnerState>() == Some(GunnerState::AirRaid) {
            ensure!(
                at_ranger_sonic::AirRaid::accepts(r, request),
                "invalid AirRaid transition"
            );
        }
        Ok(())
    }

    /// 712CDA…712D85 从劫击直接进入空中段，跳过起跳准备仍须恢复普通跳跃参数。
    pub(in crate::jobs) fn prepare_jump(
        &self,
        r: &mut CharacterRuntime,
        previous_state: CharacterState,
        state: CharacterState,
    ) {
        if state == CharacterState::Jump
            && previous_state.job::<GunnerState>() == Some(GunnerState::AirRaid)
        {
            r.action.prepare_normal_jump();
            r.action.jump_attack_count = 0;
            r.action.jump_attack_limit = 1;
        }
    }

    /// 当前状态调用唯一动作入口，已识别的请求即使被拒绝也不可继续分派。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        request: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        quality: usize,
        objects: &mut ObjectWorld,
    ) -> Result<()> {
        match request.state.job::<GunnerState>() {
            Some(GunnerState::FastKnee) => self
                .fast_knee
                .onSetState_FastKnee(r, request, modifier, effects, quality),
            Some(GunnerState::Windmill) => self.windmill.enter(r, request, modifier, effects),
            Some(GunnerState::AirRaid) => {
                self.air_raid.enter(r, request, modifier, effects, objects)
            }
            _ => anyhow::bail!("unsupported gunner melee state"),
        }
    }

    /// 先执行回旋的帧事件，再为待提交或进行中的劫击处理落点和命中历史。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        map: Option<&CNRDMap>,
        objects: &[PassiveObjectCollision],
    ) -> Result<()> {
        self.windmill.advance(r, effects)?;
        self.air_raid.advance(r, modifier, map, objects)
    }
}

impl Gunner {
    /// 70BE00、70BAE9 在入口前判断原始请求号。成功退出才停发，先前样本继续淡出。
    pub(in crate::jobs) fn stop_frame_afterimages(
        &self,
        r: &CharacterRuntime,
        request: &StateRequest,
    ) -> bool {
        let previous = GetState(&r.action);
        (previous.job::<GunnerState>() == Some(GunnerState::FastKnee)
            && request.state.job::<GunnerState>() != Some(GunnerState::NormalAttackSkill))
            || (previous == CharacterState::NormalAttack && self.shooting_skill())
    }
}
