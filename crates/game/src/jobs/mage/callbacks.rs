//! 魔法师读条和出手共用同一 Caster，药剂在普通法术分派之前接收。
use crate::jobs::constants::mage as skill_id;
use super::native::Mage;
use crate::{
    character::{
        StateRequest,
        action_entry::ActionEntryRequest,
        actions::CommonCommandMatches,
        casting::Casting,
        charge::SkillHold,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_use::{SkillShortcut, SkillUseOptions},
        weapon::WeaponSubType,
    },
    global::object::{GetState, IsMyControlObject},
    jobs::player::PlayerEffects,
    passive_object::ObjectWorld,
    skill::{CNRDSkill, SkillModifierChain},
    world::{CNRDMap, PassiveObjectCollision},
};
use anyhow::Result;
#[allow(non_snake_case)]
impl Mage {
    /// 本帧动作推进后及远端换段前，均在当前地形上复核战斗法师的退出位置。
    pub(in crate::jobs) fn prepare_movement(&mut self, r: &CharacterRuntime, map: &CNRDMap) {
        self.battle.check_exit(r, map);
    }

    /// 普通施法更新之后、公共限时效果更新之前推进法师技能。
    pub(in crate::jobs) fn advance_actions(
        &mut self, r: &mut CharacterRuntime, weapon: WeaponSubType, fx: &mut PlayerEffects,
        world: &mut ObjectWorld, modifier: &mut SkillModifierChain, quality: usize, map: Option<&CNRDMap>,
    ) -> Result<()> {
        self.awakening.quality = quality;
        self.advance(r, weapon, fx, world, modifier)?;
        if let Some(map) = map {
            self.prepare_movement(r, map);
        }
        Ok(())
    }

    /// 角色粒子阶段按增益、变身、扫把的原顺序提交发射请求。
    pub(in crate::jobs) fn emit_particles(
        &mut self, r: &CharacterRuntime, particles: &mut crate::particle_scene::ParticleScene,
    ) -> Result<()> {
        self.buffs.emit(r, particles)?;
        self.teana.emit(r, particles)?;
        self.broom.emit(r, particles)
    }

    /// 本帧物件已经推进。先更新装置图形，再为控制席尚未初始化的星弹取得目标。
    pub(in crate::jobs) fn after_objects(
        &self, r: &CharacterRuntime, world: &mut ObjectWorld,
        particles: &mut crate::particle_scene::ParticleScene, now: i32,
    ) -> Result<()> {
        self.devices.advance_graphics(world, particles, now)?;
        self.missile.initialize_aim(r, world, now)
    }

    /// 职业施法先校验连续阶段和技能身份，物品投掷的首段及出手留给公共分派。
    pub(in crate::jobs) fn resolve_cast(
        &self, r: &CharacterRuntime, args: &[i32], modifier: &SkillModifierChain,
    ) -> Result<Casting> {
        super::caster::Caster::validate_cast(r, args, modifier)
    }

    /// 先读取受击替身资格，再让扫把在公共按键匹配前检查飞行、空中连击与掉头。
    pub(in crate::jobs) fn prepare_input(
        &mut self,
        r: &mut CharacterRuntime,
        weapon: WeaponSubType,
        modifier: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        map: Option<&CNRDMap>,
        objects: &[PassiveObjectCollision],
        held: &std::collections::BTreeSet<i32>,
        commands: CommonCommandMatches,
    ) -> Result<()> {
        self.warp.prepare_input(r, map, objects, modifier)?;
        self.broom
            .flight_input(r, weapon, modifier, fx, world, held, commands)
    }

    /// 公共撤销之前读取旧动作，先解除扫把状态，再用当前粒子设置准备变身或返身。
    pub(in crate::jobs) fn before_entry(
        &mut self,
        r: &mut CharacterRuntime,
        request: &StateRequest,
        modifier: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        quality: usize,
    ) -> Result<()> {
        self.broom.before_entry(r, request, modifier, fx, world)?;
        self.teana.quality = quality;
        self.teana
            .before_entry(request.state, r, fx, &mut self.chaser);
        Ok(())
    }

    /// 显示和输入共用当前的设备连按、炫纹数量、变身条件及召唤生命检查。
    pub(in crate::jobs) fn shortcut(
        &self,
        r: &CharacterRuntime,
        skill: &CNRDSkill,
        env: &mut PlayerSkillEnvironment,
    ) -> SkillShortcut {
        use super::{battle_mage::teana, summoner};
        let id = skill.index;
        if self.devices.accepts(id)
            || self.broom.accepts_press(id)
            || id == skill_id::RANDOM_PIERCE_STRIKE && self.pierce.accepting_presses()
        {
            return SkillShortcut::InputOnly;
        }
        if id == skill_id::SHIELD && r.common_skills.active(id) {
            return SkillShortcut::Use(SkillUseOptions::NO_COST);
        }
        if id == skill_id::CHASERS_EXPLOSION_SKILL && !self.chaser.can_press()
            || id == teana::TEANA
                && !matches!(
                    teana::missing_chasers(skill, &mut env.modifier, &self.chaser),
                    Ok(0)
                )
        {
            return SkillShortcut::Disabled;
        }
        summoner::shortcut(skill, r, env).unwrap_or(SkillShortcut::Use(SkillUseOptions::STANDARD))
    }

    /// 落花掌、强袭流星打各读本动作的蓄力，其余读正在使用的施法实例。
    pub(in crate::jobs) fn skill_hold(
        &self,
        r: &CharacterRuntime,
        id: i32,
        modifier: &mut SkillModifierChain,
    ) -> Option<SkillHold> {
        match id {
            skill_id::HAND_STRIKE => self.melee.skill_hold(r),
            skill_id::STRENGTH_HAND_STRIKE => self.battle.skill_hold(r),
            _ => self.caster.skill_hold(r, id, modifier),
        }
    }

    /// B134 先由施法实例解析准备与释放，再将本段参数及蓄力比例交给实际法术。
    pub(in crate::jobs) fn onSetState_Casting(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        resolved: Casting,
        arguments: &[i32],
        modifier: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let (cast, fraction) = self.caster.enter(r, entry, resolved, modifier, fx)?;
        if matches!(cast.skill, skill_id::PROVOCATION_DOLL | skill_id::ACID_CLOUD_SKILL | skill_id::LAVA_POTION) {
            self.spells.potions.enter(r, cast, arguments, fx)?;
        }
        if matches!(cast.skill, skill_id::SACRIFICE_SPIRIT | skill_id::TARGET_IT | skill_id::SUMMON_MONSTER_RECKLESS) {
            self.support.cast(r, cast, modifier, fx, world)?;
        } else if matches!(cast.skill, skill_id::VOID_SKILL | skill_id::SUN_BURST | skill_id::BLACK_HOLE) {
            self.dark
                .cast(r, cast, fraction, arguments, modifier, fx, world)?;
        } else if matches!(cast.skill, skill_id::THUNDER_STRIKE | skill_id::WALL_OF_ICE | skill_id::ICE_FIELD) {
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
        } else if cast.skill == skill_id::ELEMENTAL_SHOWER {
            self.awakening
                .cast(r, cast, fraction, arguments, modifier, fx, world)?;
        } else if cast.skill == skill_id::MEGA_DRILL {
            self.devices
                .drill_cast(r, cast, arguments, modifier, world)?;
        } else if matches!(cast.skill, skill_id::DISPEL | skill_id::MP_REGEN_RATE_UP | skill_id::CANDY_SKILL) {
            self.buffs.cast(r, modifier, cast, arguments, fx, world)?;
        } else if cast.skill == super::MAGIC_MISSILE {
            self.missile.entered(r, cast, modifier, fx, world, fraction)?;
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
impl Mage {
    /// B48、B110。按一字节载荷选斗神意志、扫把或糖果。原接收入口继续检查控制席和技能阶段。
    pub(in crate::jobs) fn onChangeSkillEffect_Mage(
        &mut self,
        r: &mut CharacterRuntime,
        weapon: WeaponSubType,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        p: dnf_protocol::peer::SkillEffectPacket<1>,
    ) -> Result<bool> {
        match i32::from(p.skill) {
            super::battle_mage::teana::GROOVE => self.teana.receive_combo_mastery(r, m, p),
            super::witch::broom::BROOM_SKILL => self.broom.receive(r, weapon, m, fx, world, p),
            super::witch::CANDY_SKILL => Ok(super::witch::receive_candy(r, p)),
            _ => Ok(false),
        }
    }

    /// 945D8B 的两字节通知。扫把飞行、旋转扫把与连刺速度各走原接收器。
    pub(in crate::jobs) fn receive_word_skill_effect(
        &mut self,
        r: &mut CharacterRuntime,
        weapon: WeaponSubType,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        p: dnf_protocol::peer::SkillEffectPacket<2>,
    ) -> Result<bool> {
        if matches!(i32::from(p.skill), super::witch::broom::BROOM_SKILL | skill_id::BROOM_SPIN) {
            return self.broom.receive(r, weapon, m, fx, world, p);
        }
        self.pierce.receive(r, p, m)
    }
}

impl Mage {
    /// 48F8FF 按原优先级取持续施法、陨星幻灭和卡西利亚斯追击的镜头。最后一种保留施放者高度。
    pub(in crate::jobs) fn camera_position(
        &self,
        r: &CharacterRuntime,
        env: &PlayerSkillEnvironment,
        z: i32,
    ) -> Option<[i32; 3]> {
        if let Some(point) = self.storm.camera(r) {
            return Some(point);
        }
        if let Some(point) = self.awakening.camera_position(r) {
            return Some(point);
        }
        if GetState(&r.action).job::<super::MageState>() == Some(super::MageState::CasillasSword)
            && let Some([x, y, _]) = env.summoner.camera
        {
            return Some([x, y, z]);
        }
        None
    }

    /// 整个副本结束时先解除变身，再清空炫纹。普通过门沿用 onEndMap_Mage。
    pub(in crate::jobs) fn clear_transformation(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        self.teana.clear(r, fx, &mut self.chaser)?;
        self.chaser.clear(r, fx);
        Ok(())
    }
}
