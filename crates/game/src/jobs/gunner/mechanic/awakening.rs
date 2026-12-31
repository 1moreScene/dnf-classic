//! 机械战神的动作、对象通知和常驻能力在职业入口汇合。公共循环仍决定各入口的调用时机。
use crate::global::skill::GetSkillLevel;
pub(crate) use super::fighting_spirit::{FightingSpirit, ROBOT, SPIRIT};
pub(crate) use super::gaebolg::PUNCH;
use super::{
    fighting_spirit::Song,
    gaebolg::{OBJECT, Punch},
};
use crate::{
    character::{
        StateRequest, StateRequestQueue, action_entry::ActionEntryRequest,
        actions::CommonActionControl, runtime::CharacterRuntime, skill_control::PlayerSkillInput,
        state::CharacterState,
    },
    jobs::{
        gunner::Gunner,
        player::{PlayerCharacter, PlayerEffects},
    },
    passive_object::ObjectWorld,
    skill::SkillModifierChain,
};
use anyhow::{Result, ensure};
use dnf_protocol::peer::StationaryObjectPacket;
use dnf_pvf::Archive;

pub(in crate::jobs) struct Awakening {
    punch: Punch,
    song: Song,
}
impl Gunner {
    /// 各更新阶段只借用已装载的职业能力。
    pub(in crate::jobs) fn awakening_mut(&mut self) -> Option<&mut Awakening> {
        self.awakening.as_deref_mut()
    }

    /// 只为学会觉醒技能的男枪手装入资源。技能列表刷新时保留当前动作和计时器。
    pub(in crate::jobs) fn load_awakening(
        &mut self,
        archive: &Archive,
        r: &mut CharacterRuntime,
    ) -> Result<()> {
        if !self.female
            && self.awakening.is_none()
            && [PUNCH, SPIRIT]
                .iter()
                .any(|id| GetSkillLevel(&r.skills, *id) > 0)
        {
            self.awakening = Some(Box::new(Awakening {
                punch: Punch::load(archive, r)?,
                song: Song::new(),
            }));
        }
        Ok(())
    }
    /// 保持原来的短路顺序，不在未装入技能时消耗输入。
    pub(in crate::jobs) fn process_awakening(
        &self,
        c: &CommonActionControl,
        input: &mut impl PlayerSkillInput,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        Ok(self.awakening.is_some() && Punch::checkExecutableSkill_GaebolgPunch(c, input, queue)?)
    }
    /// 女枪手或未学习时，同号非法请求也必须在原动作退出前拒绝。
    pub(in crate::jobs) fn validate_awakening(
        &self,
        r: &CharacterRuntime,
        request: &StateRequest,
    ) -> Result<()> {
        if Punch::handles(request.state) {
            ensure!(
                self.awakening.is_some() && Punch::accepts(r, request),
                "invalid GaebolgPunch transition"
            );
        }
        Ok(())
    }
    /// 外部调用只区分已接管与继续分派。已识别的动作失败由原错误路径返回。
    pub(in crate::jobs) fn enter_awakening(
        &mut self,
        r: &mut CharacterRuntime,
        entry: &ActionEntryRequest,
        fx: &mut PlayerEffects,
    ) -> Result<bool> {
        if let Some(a) = &mut self.awakening
            && Punch::handles(entry.state)
        {
            a.punch.onSetState_GaebolgPunch(r, entry.clone(), fx)?;
            return Ok(true);
        }
        Ok(false)
    }
    /// 未安装的工厂继续查找；已识别的 15h 即便被拒绝也不再尝试其他工厂。
    pub(in crate::jobs) fn receive_awakening<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: &StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<Option<bool>> {
        if p.index == OBJECT
            && let Some(a) = &mut self.awakening
        {
            return a.punch.receive(r, m, w, p, now).map(Some);
        }
        Ok(None)
    }
    /// 仅在同队机械改良需要作用于存活拳对象时参与扫描。
    pub(in crate::jobs) fn needs_robotics(&self, world: &ObjectWorld) -> bool {
        self.awakening.is_some()
            && world
                .instances
                .iter()
                .any(|o| !o.dead && o.definition.index == u32::from(OBJECT))
    }
}
impl Awakening {
    /// 公共循环只调度职业的常驻检查，不读召唤状态。
    pub(in crate::jobs) fn check_passive(
        &mut self,
        r: &mut CharacterRuntime,
        usage: &mut crate::character::skill_use::SkillUseState,
        env: &mut crate::character::player_skill_environment::PlayerSkillEnvironment,
    ) -> Result<()> {
        self.song
            .ProcPassiveSkill_FightingSpirit(r, usage, env)
            .map(|_| ())
    }
    /// 在通用技能通知通过后登记职业效果，保留原先的调用顺序。
    pub(in crate::jobs) fn observe_skill(
        &self,
        id: i32,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        self.song.observe(id, r, m)
    }

    /// 主体暂停检查由动作处理，独立对象仍由对象世界更新。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        self.punch.onProc_GaebolgPunch(r, m, w)
    }
    /// 控制席直接推镜，电脑控制的角色按观察席可见性处理。
    pub(in crate::jobs) fn feedback(
        &self,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        now: i32,
        local: bool,
    ) {
        if local {
            fx.receive_gaebolg_zoom(w, now, |_| true);
        }
    }
    /// 普通打断只撤下本体开关，死亡同时取消尚未发送的召唤。
    pub(in crate::jobs) fn transition(
        &mut self,
        current: CharacterState,
        next: CharacterState,
        fx: &mut PlayerEffects,
    ) {
        if next == CharacterState::Dead {
            self.reset(fx)
        } else if Punch::handles(current) {
            self.punch.onEndState_GaebolgPunch(fx);
        }
    }
    /// 换房与死亡复用清理，既有冷却仍由角色管理。
    pub(in crate::jobs) fn reset(&mut self, fx: &mut PlayerEffects) {
        self.punch.onEndState_GaebolgPunch(fx);
        self.song.take();
    }
}
impl PlayerCharacter {
    /// 机械改良作用于拳对象，不以斗志之歌的召唤资格作为条件。
    pub(crate) fn has_mechanic_awakening(&self) -> bool {
        self.gunner.as_ref().is_some_and(|g| g.awakening.is_some())
    }

    /// 6736E0 只比较同队机械改良的力量，智力随同一来源。对象自己判断是否已锁定攻击。
    pub(crate) fn apply_object_robotics(
        &mut self,
        team: u16,
        candidates: impl Iterator<Item = (u16, [i32; 4])>,
    ) {
        if !self.has_mechanic_awakening() {
            return;
        }
        let bonus = candidates
            .filter(|(source, _)| *source == team)
            .map(|(_, [_, strength, intelligence, _])| [strength, intelligence])
            .max_by_key(|[strength, _]| *strength);
        for object in &mut self.objects.instances {
            object.gaebolg_robotics(bonus, self.objects.owner_attack);
        }
    }

    /// 房间只借用斗志之歌的待交付资格。
    pub(crate) fn fighting_spirit(&self) -> Option<&Song> {
        self.gunner.as_ref()?.awakening.as_ref().map(|a| &a.song)
    }
    /// 观察席从施法者对象取可见的推镜请求，沿用原男枪手职业限制。
    pub fn observe_object_zoom(
        &mut self,
        fx: &mut PlayerEffects,
        now: i32,
        visible: impl Fn([i32; 3]) -> bool,
    ) {
        if self.gunner.as_ref().is_some_and(|g| !g.female) {
            fx.receive_gaebolg_zoom(&mut self.objects, now, visible);
        }
    }
}
