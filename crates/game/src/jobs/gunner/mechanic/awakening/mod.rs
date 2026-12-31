//! 机械战神的动作、对象通知和常驻能力在职业入口汇合。公共循环仍决定各入口的调用时机。
pub(crate) use super::fighting_spirit::{FightingSpirit, ROBOT, SPIRIT};
pub(crate) use super::gaebolg::PUNCH;
use super::{
    fighting_spirit::Song,
    gaebolg::{OBJECT, Punch},
};
use crate::global::skill::GetSkillLevel;
use crate::{
    character::{runtime::CharacterRuntime, state::CharacterState},
    jobs::{
        gunner::Actions,
        player::{PlayerCharacter, PlayerEffects, Profession},
    },
    passive_object::ObjectWorld,
    skill::SkillModifierChain,
};
use anyhow::Result;
use dnf_pvf::Archive;

pub(in crate::jobs) struct Awakening {
    pub(in crate::jobs::gunner) punch: Punch,
    song: Song,
}
impl Actions {
    /// 只为学会觉醒技能的男枪手装入资源。技能列表刷新时保留当前动作和计时器。
    pub(in crate::jobs) fn load_awakening(
        &mut self,
        archive: &Archive,
        r: &mut CharacterRuntime,
    ) -> Result<()> {
        if self.awakening.is_none()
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
        self.gunner_actions.awakening.is_some()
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
        self.gunner_actions.awakening.as_ref().map(|a| &a.song)
    }
    /// 观察席从施法者对象取可见的推镜请求，沿用原男枪手职业限制。
    pub fn observe_object_zoom(
        &mut self,
        fx: &mut PlayerEffects,
        now: i32,
        visible: impl Fn([i32; 3]) -> bool,
    ) {
        if matches!(self.profession, Profession::Gunner(_)) {
            fx.receive_gaebolg_zoom(&mut self.objects, now, visible);
        }
    }
}
