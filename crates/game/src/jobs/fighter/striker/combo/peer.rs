//! 6E23B1 读取连打参数。6F21F5 发起本体直击，接收者只消费已有的 05 与 13。
use crate::global::input::IsEnterCommand;
use crate::global::object::{GetObjectTime, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetSkill};
use super::*;
use crate::{
    character::player_skill_environment::PlayerSkillEnvironment, collision::CollisionBox,
    world::CNRDMap,
};
use dnf_protocol::peer::SkillEffectPacket;

impl StrikerCombo {
    /// 6E23B1…6E241C 依次读取两个 WORD，校验 05 所处阶段后同时修改主体与缓存速度。
    #[allow(non_snake_case)]
    fn onChangeSkillEffect_RandomKick(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        packet: SkillEffectPacket<4>,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || packet.skill != BEAT as u8
            || r.network_identity != Some(packet.identity)
            || GetState(&r.action).job::<State>() != Some(State::RandomKick)
            || self.beat.phase != beat::KickPhase::Kick
        {
            return Ok(false);
        }
        let [a, b, c, d] = packet.data;
        let speed = i32::from(u16::from_le_bytes([a, b]));
        let limit = i32::from(u16::from_le_bytes([c, d]));
        let Some(s) = GetSkill(&r.skills, BEAT) else {
            return Ok(false);
        };
        if !(100..=GetIntData(s, 1, Some(m))).contains(&speed)
            || !(GetIntData(s, 2, Some(m))..=GetIntData(s, 3, Some(m))).contains(&limit)
        {
            return Ok(false);
        }
        self.beat
            .update_rate(r, effects, speed, limit)?;
        Ok(true)
    }
    /// 6E413D 在连打期间读取原快捷键或攻击键，不再请求 4EB390 扣除消耗。
    pub(in crate::jobs) fn prepare(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        world: &ObjectWorld,
        map: Option<&CNRDMap>,
    ) -> Result<()> {
        match GetState(&r.action).job::<State>() {
            Some(State::RandomKick)
                if IsMyControlObject(r) && crate::global::state::GetPauseType(&r.movement) != PauseKind::Full =>
            {
                if IsEnterCommand(&r.checker.commands[r.bindings.attack])
                    || r.skill_input
                        .match_skill(BEAT, &mut r.skills, &r.checker, None, env)?
                        .is_some()
                {
                    self.beat.press(GetObjectTime(r));
                }
            }
            Some(State::LightningDance) => self.dance.advance(r, world, map),
            _ => {}
        }
        Ok(())
    }

    /// 6F20C8 在换动作当帧从双标识查询位置，复制端与控制端使用相同查询。
    pub(in crate::jobs) fn bind_target(&mut self, entry: &ActionEntryRequest, world: &ObjectWorld) {
        if entry.state.job::<State>() == Some(State::LightningDance) {
            self.dance.bind(&entry.arguments, world);
        }
    }

    /// 角色之间的直击同样要由攻击者确认当前 05 的目标。
    pub(in crate::jobs) fn receive_direct(&mut self, r: &CharacterRuntime, id: [u16; 2]) -> bool {
        self.dance.receive(r, id)
    }
}

impl PlayerCharacter {
    /// 6E41AE 仅控制端产生四字节数据，纳入现有可靠队列。
    pub(crate) fn take_random_kick(&mut self) -> Option<SkillEffectPacket<4>> {
        self.profession.fighter_mut()?.combo.beat.packet.take()
    }

    /// 6E23B1..6E241C 同时改变主体与缓存动画，不重新选 ATK 或重新启动时钟。
    pub fn receive_random_kick(&mut self, packet: SkillEffectPacket<4>) -> Result<bool> {
        let Some(f) = self.profession.fighter_mut() else {
            return Ok(false);
        };
        f.combo.onChangeSkillEffect_RandomKick(
            &mut self.runtime, &mut self.skill_environment.modifier, &mut self.effects, packet,
        )
    }

    /// 6E0D7D 的反馈由本体命中回调唯一触发，无独立攻击对象。
    pub(crate) fn dance_contact(&mut self, id: [u16; 2], pos: [i32; 3]) -> Result<()> {
        if let Some(f) = self.profession.fighter_mut() {
            f.combo
                .dance
                .contact(&mut self.runtime, &mut self.objects, id, pos)?;
        }
        Ok(())
    }

    /// 6F21F5 以目标身份消费一次指定接触，怪物与角色走同一方法。
    pub(crate) fn dance_direct(&mut self, id: [u16; 2]) -> Option<CollisionBox> {
        self.profession.fighter_mut()?.combo.dance.direct(&self.runtime, id)
    }

    /// 6F21E8..6F21EB 两个检查开关均为真。空跳也关闭普通碰撞，接收端必须拒绝无目标直击。
    pub fn dance_striking(&self) -> bool {
        GetState(&self.runtime.action).job::<State>() == Some(State::LightningDance)
            && self.profession.fighter().is_some()
            && !self.runtime.attack_enabled
    }
}
