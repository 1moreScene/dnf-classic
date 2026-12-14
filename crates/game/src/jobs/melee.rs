//! 采用独立职业状态、CHR 额外动作和额外攻击资料的地面技能。
use super::{basic, fighter, player::PlayerEffects, swordman};
use crate::character::{
    action_entry::{ActionEntryRequest, CommonActionState},
    motion_player::AttackSelection,
    movement::MovementDirection,
    runtime::CharacterRuntime,
    state::{CharacterState, GravityMode},
};
use crate::skill::SkillModifierChain;
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;

pub(super) enum Melee {
    HardAttack,
    SingleKick,
}
pub(super) struct MeleeMotion {
    kind: Melee,
    motion: usize,
    attack: u32,
}
impl Melee {
    /// 794519 和 6F258D 的动作与 ATK 各自按声明索引装载。
    pub fn load(self, archive: &Archive, r: &mut CharacterRuntime) -> Result<MeleeMotion> {
        let (motion, index) = match self {
            Self::HardAttack => (1, 0),
            Self::SingleKick => (42, 12),
        };
        let res = &mut r.resources;
        res.motions.load_extra(archive, motion, res.now_ms)?;
        let attack = res
            .load_attack(archive, AttackSelection::Extra(index))?
            .context("melee attack missing")?;
        Ok(MeleeMotion {
            kind: self,
            motion,
            attack,
        })
    }
}
impl MeleeMotion {
    /// 分别按职业解释状态，避免把其他职业的同号状态当成鬼斩。
    pub fn state(&self) -> CharacterState {
        match self.kind {
            Melee::HardAttack => {
                CharacterState::for_job(swordman::state::SwordmanState::HardAttack)
            }
            Melee::SingleKick => CharacterState::for_job(fighter::FighterState::SingleKick),
        }
    }
    /// 原 +104 挂接的动画按原顺序缓存，切换时不影响其他技能。
    pub fn paths(&self) -> &'static [&'static str] {
        match self.kind {
            Melee::HardAttack => &[
                "character/swordman/effect/animation/hardattack1.ani",
                "character/swordman/effect/animation/hardattack2.ani",
            ],
            Melee::SingleKick => &["character/fighter/effect/animation/singlekick.ani"],
        }
    }
    /// 仅接收初始角色可达的无蓄力鬼斩及前踢，参数在切换主体前检查。
    pub fn enter(
        &self,
        r: &mut CharacterRuntime,
        request: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        let (id, args, damage_column) = match self.kind {
            Melee::HardAttack => (swordman::HARD_ATTACK, &[0, 0][..], 0),
            Melee::SingleKick => (fighter::SINGLE_KICK, &[][..], 2),
        };
        ensure!(
            request.arguments == args,
            "unsupported melee state arguments"
        );
        basic::begin_motion(r, self.motion, self.attack)?;
        let skill = r.skills.skills.get(&id).context("melee skill missing")?;
        let percent = skill.level_data(damage_column, skill.level, Some(modifier));
        let fixed = skill.level_data(damage_column + 1, skill.level, Some(modifier));
        let info = &mut r.resources.motions.attack;
        basic::set_skill_damage(info, percent, fixed)?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        let stopped = MovementDirection::Stopped;
        let (scale, offset) = match self.kind {
            Melee::HardAttack => {
                // 794542..79459A，水平固定倍率，主体按攻速；静态列零只缩放两层刀光。
                let scale = skill.static_data(0, Some(modifier)) as f32 * 0.01;
                r.resources.play("R_SM_GUE");
                r.resources.weapon_attack(0, 2);
                r.movement.set_rates(
                    [0, 2],
                    [1000; 2],
                    [1.; 2],
                    &mut r.physics,
                    &mut r.resources,
                )?;
                basic::directions(r, [stopped; 2])?;
                (scale, [40, 0])
            }
            Melee::SingleKick => {
                // 6F261A..6F26F4，非控制端从位置同步取得速度，不能使用本机方向键。
                info.push_aside = skill.level_data(0, skill.level, Some(modifier));
                info.lift_up = skill.level_data(1, skill.level, Some(modifier));
                let facing = r.resources.facing;
                let input = r.resources.input_directions[0];
                if r.controlling && (input == stopped || input == facing) {
                    let column = if input == stopped { 0 } else { 2 };
                    let speed = skill.static_data(column, Some(modifier));
                    let acceleration = skill.static_data(column + 1, Some(modifier));
                    basic::decelerate(r, 0, speed, acceleration)?;
                }
                r.movement.set_rates(
                    [2; 2],
                    [1000; 2],
                    [1.; 2],
                    &mut r.physics,
                    &mut r.resources,
                )?;
                basic::directions(r, [facing, stopped])?;
                r.physics.set_velocity(2, 0.)?;
                r.action.set_gravity(
                    GravityMode::WeightAdjusted,
                    0,
                    &mut r.physics,
                    &mut r.resources,
                )?;
                r.resources.play("FT_HAMMER_KICK");
                (1., [0; 2])
            }
        };
        basic::finish_motion(r, request)?;
        effects.attach_melee(r, scale, offset)
    }
}
