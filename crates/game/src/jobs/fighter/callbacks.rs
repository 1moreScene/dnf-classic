//! 格斗家的动作分派。组合动作可以在进入前拒绝，普通动作返回公共入口。
use super::{Fighter, FighterState};
use crate::{
    character::action_entry::ActionEntryRequest,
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

    /// B134 先认领施法与雷龙，再按已装载的动作表进入。未认领时保留原请求。
    pub(in crate::jobs) fn onSetState_Fighter(
        &mut self,
        r: &mut CharacterRuntime,
        request: &ActionEntryRequest,
        illusions: &mut super::illusion::Pending,
        modifier: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        quality: usize,
    ) -> Result<bool> {
        if request.state == CharacterState::Casting
            || request.state.job::<FighterState>() == Some(FighterState::LightningDragon)
        {
            let entry = request.clone();
            if self.suplex.holds.cannon_cast(r, &entry) {
                self.suplex.holds.enter_cannon(r, entry, modifier, world)?;
            } else if super::illusion::handles(r, &entry) {
                illusions.enter(r, entry, modifier)?;
            } else if super::nen_buff::handles(r, &entry) {
                super::nen_buff::enter(r, entry, modifier)?;
            } else if self.aura.handles(r, &entry) {
                self.aura.enter(r, entry, modifier, world, quality)?;
            } else {
                self.projectiles
                    .enter(r, entry, fx, modifier, world, quality)?;
            }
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
        self.suplex
            .holds
            .throw_cooldown(r, env, CharacterState::Standing)?;
        self.suplex.reset(r, fx)?;
        self.grappler.locks.clear();
        self.aura.reset();

        Ok(GetState(&r.action).job::<FighterState>().is_some()
            || r.casting.is_some_and(|c| {
                c.item_style == 0
                    && matches!(
                        c.skill,
                        8 | 12 | 13 | 15 | 16 | 30 | 31 | 36 | 40 | 42 | 55 | 69
                    )
            }))
    }
}
