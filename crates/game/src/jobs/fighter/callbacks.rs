//! 格斗家的动作分派。组合动作可以在进入前拒绝，普通动作返回公共入口。
use crate::character::casting::args as cast_arg;
use crate::character::state::CastingStyle;
use crate::jobs::constants::fighter as skill_id;
use super::{Fighter, FighterState, GRAB_CANNON};
use crate::{
    character::{action_entry::ActionEntryRequest, casting::{Casting, PreparedCast}},
    combat::mp::MpState,
    passive_object::ObjectWorld,
    skill::SkillModifierChain,
    world::{CNRDMap, PassiveObjectCollision},
};
use crate::{
    character::{
        StateRequest, player_skill_environment::PlayerSkillEnvironment, runtime::CharacterRuntime,
        state::CharacterState,
    },
    global::object::GetState,
    jobs::player::PlayerEffects,
};
use anyhow::{Result, ensure};

#[allow(non_snake_case)]
impl Fighter {
    /// 4E8AED 公共投掷已建立后，双重投掷只改变本次投掷次数。
    pub(in crate::jobs) fn onSetState_Throw(&self, r: &mut CharacterRuntime) -> Result<()> {
        if r.common_skills.active(super::DOUBLE_THROW) {
            crate::character::casting::Casting::double_throw(r)?;
        }
        Ok(())
    }

    /// 6DA180、6DA220 在公共入口前选择龙虎啸动作。6F5E3D、6F640D 在入口后追加普攻与跳攻声。
    pub(in crate::jobs) fn onSetState_BasicAttack(
        &self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
    ) -> Result<()> {
        self.aura.select(r, &entry);
        r.enter_common_action(entry)?;
        let res = &mut r.resources;
        match GetState(&r.action) {
            CharacterState::NormalAttack => match r.action.getAttackIndex() {
                index @ 0..=2 => {
                    res.play("R_FT_ATK");
                    let slot = usize::from(index != 0);
                    res.weapon_attack(slot, slot + 2);
                }
                3 => {
                    res.play("R_FT_KICK_AX");
                    res.play("KICK_AX");
                }
                _ => {}
            },
            CharacterState::JumpAttack => {
                res.play("JUMP_KICK");
                res.play("R_FT_KICK_JUMP");
            }
            _ => {}
        }
        Ok(())
    }

    /// 6E4165、6E38F6、6EC554、6E983F 已经处在追加阶段时仅匹配按键，不再请求消耗。
    pub(in crate::jobs) fn repeating(&self, r: &CharacterRuntime, world: &ObjectWorld, id: i32) -> bool {
        match id {
            super::striker_combo::BEAT => GetState(&r.action).job::<FighterState>() == Some(FighterState::RandomKick),
            super::strongest::SKILL => self.strongest.charging(r),
            super::nen_flower::SKILL => {
                matches!(GetState(&r.action), CharacterState::Standing | CharacterState::Running)
                    && self.flower.planted()
            }
            _ => self.venom.repeating(r, world, id),
        }
    }

    /// 长按只查询本职业已登记的出手和准备阶段，其余技能交还公共入口。
    pub(in crate::jobs) fn skill_hold(
        &self,
        r: &CharacterRuntime,
        id: i32,
    ) -> Option<crate::character::charge::SkillHold> {
        match id {
            super::throw::holds::SPIRE => Some(self.suplex.holds.spire_hold(r)),
            super::grappler::strikes::TACKLE => Some(self.grappler.hold(r)),
            super::projectiles::ENERGY_BALL_SKILL => self.projectiles.skill_hold(r),
            _ => None,
        }
    }

    /// 组合动作在指令检查后、普通动作提交前更新。闪电之舞先更新目标，再推进周期反馈。
    pub(in crate::jobs) fn prepare_attacks(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
        map: Option<&CNRDMap>,
        objects: &[PassiveObjectCollision],
        commands: crate::character::actions::CommonCommandMatches,
    ) -> Result<()> {
        self.combo.prepare(r, env, world, map)?;
        self.advance_periodic(r, effects, commands, &mut env.modifier)?;
        self.striker.advance(r, world, map, objects)
    }

    /// 输入动作的预备步骤不能与指令判定后的周期反馈合并，柔化必须在毒雾和投掷之前设置允许位。
    pub(in crate::jobs) fn prepare_actions(
        &mut self, r: &mut CharacterRuntime, world: &ObjectWorld,
    ) -> Result<()> {
        self.strikes.prepare(r)?;
        self.strongest.prepare(r)?;
        self.prepare_shift(r)?;
        self.venom.prepare(r, world)
    }

    /// 6E0323 按原顺序交付本次接触位置，STUCK 也必须保留接触信息，不能并入首次命中通知。
    pub(in crate::jobs) fn attack_contact_point(
        &mut self,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
        bounds: crate::collision::CollisionBox,
        y: i32,
        player: bool,
    ) -> Result<()> {
        self.grappler.contact(r, world, bounds, y)?;
        self.strikes.contact(r, world, bounds, y)?;
        self.strongest.contact(r, effects, world, bounds, player)
    }

    /// 先查末日风暴，再查折颈，最后查群体抓取。折颈已登记时，即使暂不跟随也不能切换来源。
    pub(in crate::jobs) fn body_hold(
        &self,
        r: &CharacterRuntime,
        world: &ObjectWorld,
        id: [u16; 2],
    ) -> Option<Option<crate::character::grab::Suspension>> {
        if r.hp.dead {
            return None;
        }
        if let Some(hold) = self.suplex.holds.storm_hold(world, id) {
            return Some(Some(hold));
        }
        if let Some(lock) = self.grappler.locks.get(&id) {
            return lock.hold().map(Some);
        }
        self.suplex.holds.suspension(r, world, id).map(Some)
    }

    /// 6D9E98、6D9F02 在边界限制前按职业动作选择镜头和回归时长。
    pub(in crate::jobs) fn camera(&self, r: &CharacterRuntime, world: &ObjectWorld) -> Option<([i32; 3], i32)> {
        match GetState(&r.action).job::<FighterState>()? {
            FighterState::VenomMine => Some((self.venom.mine_camera(r), 300)),
            FighterState::LightningDragon => Some((self.lightning_dragon_position(world)?, 500)),
            _ => None,
        }
    }

    /// 骑乘的远端退态会早于本机动作终点，只有原状态属于骑乘才重查可退出位置。
    pub(in crate::jobs) fn prepare_movement(
        &mut self, r: &CharacterRuntime, map: &CNRDMap, world: &ObjectWorld,
    ) {
        if GetState(&r.action).job::<FighterState>() == Some(FighterState::Mount) {
            let active = world.instances.iter()
                .filter_map(PassiveObjectCollision::from_instance)
                .collect::<Vec<_>>();
            self.suplex.brawler.check_exit(r, map, &active);
        }
    }

    /// 650CD7 在销毁龙头前保存最后位置。由格斗家实例直接退出，确保雷龙始终交还原所有者。
    pub(in crate::jobs) fn onEndState_Fighter(
        &mut self,
        r: &mut CharacterRuntime,
        next: CharacterState,
        env: &mut PlayerSkillEnvironment,
        effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
        camera: &mut Option<crate::jobs::camera::Return>,
    ) -> Result<()> {
        let current = GetState(&r.action);
        let leave_dragon = current != next && current.job::<FighterState>() == Some(FighterState::LightningDragon);
        if current != next && crate::global::object::IsMyControlObject(r)
            && let Some((origin, duration)) = self.camera(r, world)
        {
            *camera = Some(crate::jobs::camera::Return::new(origin, r.resources.now_ms, duration));
        }
        if leave_dragon {
            self.projectiles.leave_dragon(world)?;
            r.resources.outputs.push(crate::character::runtime_resources::ActionOutput::StopSoundGroup(25));
            effects.clear_phase();
        }
        self.leave(r, effects, next, env)
    }

    /// 完整离场同时解除抓取、投种、分身、蓄念与毒雾。换房不得在这里提前消耗投掷冷却。
    pub(in crate::jobs) fn clear_object_effects(
        &mut self, r: &mut CharacterRuntime, effects: &mut PlayerEffects,
    ) -> Result<()> {
        self.strongest.reset(r, effects)?;
        self.suplex.reset(r, effects)?;
        self.grappler.locks.clear();
        self.aura.reset();
        self.projectiles.nen.reset_room();
        self.status.reset(effects);
        self.illusions.clear();
        self.flower.reset(effects, r.resources.now_ms);
        self.venom.reset(r);
        Ok(())
    }

    /// 5A6410、5A6510 和 5A6630 的格斗家动作只查询本体当前状态。
    pub(in crate::jobs) fn equipment_combo(
        r: &CharacterRuntime,
    ) -> Option<crate::character::equipment_effects::attack::Combo> {
        matches!(
            GetState(&r.action).job::<FighterState>(),
            Some(FighterState::Suplex | FighterState::JumpSuplex | FighterState::Mount)
        ).then_some(crate::character::equipment_effects::attack::Combo::EarthQuake)
    }

    /// B107 对照 DF2044 的 +264。先修改当前攻击资料，未进入 +268 的命中反馈。
    pub(in crate::jobs) fn onBeforeAttack_Fighter(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        target: [u16; 2],
    ) {
        self.striker.before(r);
        self.suplex.holds.spike_contact_damage(r, m, target);
    }

    /// B105 对照 +268。闪电之舞已按原位置更新目标。STUCK 保留距离调整，跳过后续接触伤害。
    pub(in crate::jobs) fn onAttack_Fighter(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        objects: &mut ObjectWorld,
        target: [u16; 2],
        position: [i32; 3],
        bounds: crate::collision::CollisionBox,
        stuck: bool,
        controller: Option<u16>,
        target_controls: bool,
    ) -> Result<()> {
        self.striker.adjust_distance(r, position);
        if !stuck {
            self.strikes
                .crash_contact(r, objects, bounds, position[1])?;
            self.striker.contact(
                r,
                objects,
                m,
                target,
                position[1],
                bounds,
                controller,
                target_controls,
            )?;
        }
        Ok(())
    }

    /// B79 只有对应动作拥有接受条件，拒绝时不得继续寻找另一处理器。
    pub(in crate::jobs) fn validate_state(
        &self,
        r: &CharacterRuntime,
        request: &StateRequest,
    ) -> Result<()> {
        if super::throw::Suplex::handles(request.state) {
            ensure!(
                self.suplex.accepts(r, request),
                "invalid suplex transition {:?} -> {:?} {:?}",
                GetState(&r.action),
                request.state,
                request.arguments
            );
        }
        if super::grappler::strikes::Strikes::handles(request.state) {
            ensure!(
                self.grappler.accepts(r, request.state, &request.arguments),
                "invalid grappler strike"
            );
        }
        Ok(())
    }

    /// 格斗家状态十按技能检查参数，抓轰炮和蓄念炮只把公共部分交给投掷状态。
    pub(in crate::jobs) fn resolve_cast(
        &self, r: &CharacterRuntime, args: &[i32], m: &mut SkillModifierChain,
    ) -> Result<PreparedCast> {
        use super::{illusion, nen_aura};
        let id = Casting::skill_id(r, args)?;
        if id == GRAB_CANNON {
            return Ok(self.suplex.holds.resolve_cannon(r, args, m)?.into());
        }
        ensure!(crate::global::skill::GetSkillLevel(&r.skills, id) > 0, "unlearned Fighter cast");
        match id {
            skill_id::LIGHT_ENCHANT_WEAPON | skill_id::ATTACK_SPEED_UP | skill_id::LIGHT_TOLERANCE_UP => super::nen_buff::resolve_cast(r,
            args,
            id,
            m),
            illusion::SKILL | illusion::EXPLOSION | nen_aura::SPIRAL | nen_aura::GUARD => {
                if id == illusion::EXPLOSION {
                    ensure!(crate::global::skill::GetSkillLevel(&r.skills, illusion::SKILL) > 0, "unlearned Kensin");
                }
                ensure!(matches!(args, [cast_arg::PREPARING, cast_arg::NORMAL, _, _, _, 2, cast_arg::CAST, cast_arg::CAST] | [cast_arg::CASTING]), "invalid Nen cast");
                Ok(Casting::resolve_job(r, args)?.into())
            }
            _ => Ok(self.projectiles.resolve_cast(r, args, id)?.into()),
        }
    }

    /// 只有实际离开施法状态才清除念气波的待发记录。
    pub(in crate::jobs) fn leave_cast(&mut self, world: &mut ObjectWorld) -> Result<()> {
        self.projectiles.nen.leave_cast(world)
    }

    /// B134 先认领施法与雷龙，再按已装载的动作表进入。未认领时保留原请求。
    pub(in crate::jobs) fn onSetState_Fighter(
        &mut self,
        r: &mut CharacterRuntime,
        request: &ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        quality: usize,
        prepared: Option<PreparedCast>,
    ) -> Result<bool> {
        use super::{illusion, nen_aura};
        if let Some(PreparedCast { cast, target }) = prepared {
            let entry = request.clone();
            match cast.skill {
                GRAB_CANNON => self.suplex.holds.enter_cannon(r, entry, cast, modifier, world)?,
                illusion::SKILL | illusion::EXPLOSION => {
                    let cast = cast.apply(r, entry)?;
                    self.illusions.enter(r, cast, modifier)?;
                }
                skill_id::LIGHT_ENCHANT_WEAPON | skill_id::ATTACK_SPEED_UP | skill_id::LIGHT_TOLERANCE_UP => {
                    let cast = cast.apply(r, entry)?;
                    super::nen_buff::enter(r, cast, target, modifier)?;
                }
                nen_aura::SPIRAL | nen_aura::GUARD => {
                    let cast = cast.apply(r, entry)?;
                    self.aura.enter(r, cast, modifier, world, quality)?;
                }
                _ => self.projectiles.enter(r, entry, Some(cast), fx, modifier, world, quality)?,
            }
        } else if request.state.job::<FighterState>() == Some(FighterState::LightningDragon) {
            self.projectiles.enter(r, request.clone(), None, fx, modifier, world, quality)?;
        } else if self.handles(request.state) {
            self.combo.bind_target(request, world);
            self.enter(r, request.clone(), modifier, fx, world, quality)?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// B97 清除连击目标在准备柔化之后，盾与被动刷新在原请求确认之前。
    pub(in crate::jobs) fn onAfterSetState_Fighter(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        self.aura.after_entry(r, modifier, fx)?;
        self.strikes.after_entry(r, modifier)?;
        self.strongest.prepare(r)?;
        self.status.after_entry(r, fx)?;
        self.prepare_shift(r)?;
        self.combo.drain(world);
        self.flower.shield.after_entry(r, modifier);
        super::buff::refresh_passive(r, modifier);

        Ok(())
    }

    /// B130 输入和附层推进之后处理位移，继续使用本帧积分时取出的物件碰撞资料。
    pub(in crate::jobs) fn onProc_Fighter(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        mp: &mut MpState,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        map: Option<&CNRDMap>,
        objects: &[PassiveObjectCollision],
    ) -> Result<()> {
        let modifier = &mut env.modifier;
        self.projectiles.advance(r, world, fx, modifier)?;
        self.venom.advance(r, world, fx, modifier)?;
        self.strongest.advance(r, fx, world, modifier)?;
        self.advance(r, modifier)?;
        self.grappler.update_effects(r, world, fx)?;
        self.suplex.holds.lift(r, world, map);
        self.suplex.advance(r, env, mp, world, fx)?;
        if let Some(map) = map {
            self.suplex.brawler.check_exit(r, map, objects);
        }
        self.strikes
            .advance(r, &mut env.modifier, fx, world, map, objects)?;

        Ok(())
    }

    /// B51 重置抓取并返回旧动作是否必须切回站立。毒雾在切换后再复位。
    pub(in crate::jobs) fn onEndMap_Fighter(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
    ) -> Result<bool> {
        self.illusions.clear();
        self.flower.reset(fx, r.resources.now_ms);
        self.suplex
            .holds
            .throw_cooldown(r, env, CharacterState::Standing)?;
        self.suplex.reset(r, fx)?;
        self.grappler.locks.clear();
        self.aura.reset();

        Ok(GetState(&r.action).job::<FighterState>().is_some()
            || r.casting.is_some_and(|c| {
                c.item_style == CastingStyle::Normal
                    && matches!(
                        c.skill,
                        skill_id::KENSIN
                            | skill_id::ENERGY_BALL_SKILL
                            | skill_id::THROW_SAND_SKILL
                            | skill_id::SAJAHU
                            | skill_id::KIKOUKEN
                            | skill_id::LIGHT_ENCHANT_WEAPON
                            | skill_id::ATTACK_SPEED_UP
                            | skill_id::LIGHT_TOLERANCE_UP
                            | skill_id::SPIRAL
                            | skill_id::GUARD | GRAB_CANNON
                            | skill_id::EXPLOSION
                    )
            }))
    }
}

impl Fighter {
    /// 同一帧先清多目标抓取和折颈，再解除已经失去受体的抛投物件。未知血量仍按存活处理。
    pub(in crate::jobs) fn retain_targets(
        &mut self,
        scene: &[crate::action::Candidate],
        objects: &mut [crate::passive_object::PassiveObject],
    ) {
        use crate::global::network::GetObjectId;

        self.suplex.holds.prune(scene);
        self.grappler.locks.retain(|id, _| {
            scene.iter().any(|c| c.network == Some(*id) && c.alive && c.hp != Some(0))
        });
        for object in objects {
            if object.thrown_by_skill()
                && !object.dead
                && !scene.iter().any(|c| {
                    c.alive && c.hp != Some(0)
                        && c.network.is_some_and(|id| object.body_target == Some(GetObjectId(id)))
                })
            {
                object.body_target = None;
            }
        }
    }
}

impl Fighter {
    /// 对手引用先失效，随后才允许清理相机和本职业的附加状态。
    pub(in crate::jobs) fn leave_room_targets(&mut self) {
        self.brawler_strikes.lose_targets();
    }

    /// 武神强踢和状态技能在公共施法与复投清理前退出。
    pub(in crate::jobs) fn leave_room_effects(
        &mut self, r: &mut CharacterRuntime, env: &mut PlayerSkillEnvironment, fx: &mut PlayerEffects,
    ) -> Result<()> {
        self.strongest.reset(r, fx)?;
        self.status.leave_room(r, fx, env)
    }

    /// 站立切换后再清毒雾动作，保留此前退出回调对原阶段的访问。
    pub(in crate::jobs) fn finish_room_exit(&mut self, r: &mut CharacterRuntime) {
        self.venom.reset(r);
    }

    /// 待剑士与镜头退出后再移除念气对象的房内登记。
    pub(in crate::jobs) fn clear_room_projectiles(&mut self) {
        self.projectiles.nen.reset_room();
    }
}
