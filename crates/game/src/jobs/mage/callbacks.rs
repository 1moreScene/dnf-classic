//! 魔法师读条和出手共用同一 Caster，药剂在普通法术分派之前接收。
use super::{missile::MagicMissile, native::Mage};
use crate::{
    character::{
        action_entry::ActionEntryRequest, player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
    },
    global::object::{GetState, IsMyControlObject},
    jobs::player::PlayerEffects,
    passive_object::ObjectWorld,
    skill::SkillModifierChain,
};
use anyhow::{Context, Result};
#[allow(non_snake_case)]
impl Mage {
    /// B134 先由施法实例解析准备与释放，再将本段参数及蓄力比例交给实际法术。
    pub(in crate::jobs) fn onSetState_Casting(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        arguments: &[i32],
        missile: Option<&MagicMissile>,
        modifier: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let (cast, fraction) = self.caster.enter(r, entry, modifier, fx)?;
        if matches!(cast.skill, 43 | 99 | 101) {
            self.spells.potions.enter(r, cast, arguments, fx)?;
        }
        if matches!(cast.skill, 49 | 50 | 81) {
            self.support.cast(r, cast, modifier, fx, world)?;
        } else if matches!(cast.skill, 26 | 31 | 58) {
            self.dark
                .cast(r, cast, fraction, arguments, modifier, fx, world)?;
        } else if matches!(cast.skill, 55 | 56 | 59) {
            self.storm.cast(
                r,
                cast,
                fraction,
                arguments,
                modifier,
                fx,
                world,
                &self.spells,
            )?;
        } else if cast.skill == 74 {
            self.awakening
                .cast(r, cast, fraction, arguments, modifier, fx, world)?;
        } else if cast.skill == 104 {
            self.devices
                .drill_cast(r, cast, arguments, modifier, world)?;
        } else if matches!(cast.skill, 28 | 41 | 97) {
            self.buffs.cast(r, modifier, cast, arguments, fx, world)?;
        } else if cast.skill == super::MAGIC_MISSILE {
            missile
                .context("missing magic missile")?
                .entered(r, cast, modifier, fx, world, false, fraction)?;
        } else {
            self.spells
                .entered(r, cast, fraction, self.caster.air, modifier, world)?;
        }

        Ok(())
    }
    /// B130、B132 先推进已提交的连刺和召唤，只有控制席可准备新的魔道请求。
    pub(in crate::jobs) fn onProc_Mage(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
    ) -> Result<()> {
        self.pierce.flush(r)?;
        super::summoner::advance(r, &mut env.summoner)?;
        if IsMyControlObject(r) && r.queue.unsent().is_some() {
            super::witch::prepare(r, &mut env.modifier)?;
        }
        Ok(())
    }
    /// B51 保持变身与炫纹清理顺序。返回是否还需进入公共站立处理。
    pub(in crate::jobs) fn onEndMap_Mage(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<bool> {
        self.buffs.leave_room();
        self.spells.potions.reset();
        env.summoner = Default::default();
        world.casillas_command = None;
        world.skill_circle = None;
        self.summoning.reset();
        self.support.leave_room();
        self.melee.leave_room();
        self.battle.leave_room(r, fx)?;
        self.broom.leave_room(r, fx)?;
        self.teana.leave_room(r, fx, &mut self.chaser)?;
        self.chaser.leave_room(r, fx);
        self.warp.leave_room();
        self.devices.leave_room(r, fx)?;
        r.drop_target_cursor();
        // 旧房间的攻击或蓄力不能继续命中新场景的目标。走正常离开入口卸掉附层与受击覆盖。
        if r.casting.is_some() || GetState(&r.action).job::<super::MageState>().is_some() {
            self.caster.clear(r, fx);

            return Ok(true);
        }
        Ok(false)
    }
}

#[allow(non_snake_case)]
impl crate::jobs::player::PlayerCharacter {
    /// B48、B110 单字节通知只进入本职业的当前技能。由原接收方法判定控制席和可接受的参数。
    pub(in crate::jobs) fn onChangeSkillEffect_Mage(
        &mut self,
        p: dnf_protocol::peer::SkillEffectPacket<1>,
    ) -> Result<bool> {
        if self.mage.is_some() && i32::from(p.skill) == super::battle_mage::teana::GROOVE {
            return self.receive_combo_mastery(p);
        }
        let weapon = self.weapon();
        if let Some(mage) = &mut self.mage
            && i32::from(p.skill) == super::witch::broom::BROOM_SKILL
        {
            return mage.broom.receive(
                &mut self.runtime,
                weapon,
                &mut self.skill_environment.modifier,
                &mut self.effects,
                &mut self.objects,
                p,
            );
        }
        if self.mage.is_some() && i32::from(p.skill) == super::witch::CANDY_SKILL {
            return Ok(super::witch::receive_candy(&mut self.runtime, p));
        }
        Ok(false)
    }
}
