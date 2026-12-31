//! 原上挑的攻击资料修改与帧生命周期；输入、MP、冷却和通用动画容器仍使用公共机制。
use crate::global::animation::GetCurrentFrameIndex;
use crate::global::attack::{SetCurrentAttacknBackForce, SetCurrentAttacknUpForce};
use crate::global::skill::{GetAttackBonusRate, GetLevelData, GetPower, GetSkill};
mod effects;
use crate::character::{
    StateRequestQueue, action_entry::ActionEntryEnvironment, actions::CommonActionControl,
    motion_player::AttackSelection, runtime::CharacterRuntime, skill_control::PlayerSkillInput,
    state::CharacterState, weapon::SwordmanWeapon,
};
use crate::jobs::{
    player::PlayerEffects,
    swordman::{
        CNSwordman,
        state::{SwordmanAttackState, SwordmanState},
    },
};
use crate::skill::SkillModifierChain;
pub(in crate::jobs::swordman) use effects::EffectEnvironment;

// swordmanskill.lst 的 UpperSlash 和强制上挑，及 78FF63、79D14A、7878B2 的动作参数。
pub(in crate::jobs) use crate::jobs::constants::swordman::UPPER_SLASH as SKILL;
// 78FE6E、79ADDC 在输入与 05h 重放时均按短剑精通 S2 核对派生条件。
pub(in crate::jobs::swordman) const FOLLOW_UP: &[(SwordmanWeapon, i32)] =
    &[(SwordmanWeapon::ShortSword, 2)];
pub(in crate::jobs::swordman) use crate::jobs::constants::swordman::CANCEL_UPPER_SLASH as CANCEL;
const ATTACK_INDEX: i32 = 2;
const ATTACK: AttackSelection = AttackSelection::Extra(11);
const EFFECT_FRAME: i32 = 3;
const RELEASE_FRAME: i32 = 2;
// 79D14A…79D2AE 读取等级表的攻击、浮空、击退和固伤列。7878B2 单独修正短剑附层锚点。
const ATTACK_PERCENT: i32 = 0;
const LIFT_UP: i32 = 1;
const PUSH_ASIDE: i32 = 2;
const FIXED_DAMAGE: i32 = 3;
const SHORT_SWORD_OFFSET: [i32; 2] = [5, -18];
pub(in crate::jobs::swordman) const SOUND: &str = "SM_UPPER_SLASH";
pub(in crate::jobs::swordman) const PATHS: &[&str] = &[
    "character/swordman/effect/animation/upperslash1.ani",
    "character/swordman/effect/animation/upperslash2.ani",
];

/// 使用当前鬼剑士的 CHR 额外攻击表。
pub(in crate::jobs::swordman) fn load(
    runtime: &mut CharacterRuntime,
    archive: &dnf_pvf::Archive,
) -> Result<u32> {
    runtime
        .resources
        .load_attack(archive, ATTACK)?
        .context("UpperSlash ATK missing")
}
impl CNSwordman {
    /// 原 78FF63..790063，处于上挑期间不再次查询；成功使用后才请求职业状态入口。
    #[allow(non_snake_case)]
    pub fn checkExecutableSkill_UpperSlash(
        &self,
        control: &CommonActionControl,
        attack_state: SwordmanAttackState,
        input: &mut impl PlayerSkillInput,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        if !crate::jobs::basic::ground_skill_allowed(control)
            || attack_state == SwordmanAttackState::UpperSlash
            || input.match_skill(SKILL)?.is_none()
        {
            return Ok(false);
        }
        crate::jobs::basic::request_matched_skill(
            input,
            queue,
            SKILL,
            CharacterState::for_job(SwordmanState::NormalAttackSkill),
            &SwordmanAttackState::UpperSlash.arguments(ATTACK_INDEX),
        )
    }
}
impl UpperSlashState {
    /// B130 在公共动作推进后的主体帧上驱动原上挑效果，观察席也执行。
    #[allow(non_snake_case)]
    pub(in crate::jobs::swordman) fn onProc_UpperSlash(
        &mut self,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        weapon: SwordmanWeapon,
    ) -> Result<()> {
        let frame = r
            .resources
            .motions
            .motion_snapshot()
            .map_or(-1, |m| GetCurrentFrameIndex(&m));
        self.update(
            frame,
            Some(weapon),
            &mut EffectEnvironment::new(&mut r.resources, effects, modifier),
        )
    }
    /// B122 卸下附层，保留角色缓存，使用退出时刻的实际速度和时间。
    #[allow(non_snake_case)]
    pub(in crate::jobs::swordman) fn onEndState_UpperSlash(
        &mut self,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        self.leave(&mut EffectEnvironment::new(
            &mut r.resources,
            effects,
            modifier,
        ))
    }
    /// 先安装职业 ATK，再以当前技能修正攻击实例。失败也须归还原动作持有的攻击资料。
    #[allow(non_snake_case)]
    pub(in crate::jobs::swordman) fn onSetState_UpperSlash(
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        weapon: SwordmanWeapon,
        handle: u32,
    ) -> Result<Self> {
        r.resources.install_attack_info(Some(handle))?;
        let skill = GetSkill(&r.skills, SKILL).context("UpperSlash skill missing")?;
        let mut attack = std::mem::take(&mut r.resources.motions.attack);
        let started = Self::begin(
            skill,
            &mut attack,
            Some(weapon),
            &mut EffectEnvironment::new(&mut r.resources, effects, modifier),
        );
        r.resources.motions.attack = attack;
        started
    }
}
use crate::{
    attack::AttackInfo,
    skill::{CNRDSkill, SkillValueModifier},
};
use anyhow::{Context, Result, ensure};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpperSlashEffectState {
    Pending,
    Started,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpperSlashArmorState {
    Active,
    Released,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpperSlashAnimation {
    First,
    Second,
}

pub trait UpperSlashEnvironment {
    /// 原两份缓存 ANI 分别 AD7B20(scale,scale)，不能只缩放已附加到绘制列表的一份。
    fn set_effect_scale(&mut self, animation: UpperSlashAnimation, scale: f32) -> Result<()>;
    /// 原 +2FC 的两个参数；公共对象负责关闭时恢复主体计时，职业只发出原调用。
    fn set_super_armor(&mut self, enabled: bool, parameter: bool) -> Result<()>;
    /// 原 +104(1,first,x,y,0,0,0,0,0,1)；末项一要求沿用角色动画速度。
    fn attach_first_effect(&mut self, offset: [i32; 2]) -> Result<()>;
    /// 原缓存实例非空且结束位 0x20 为真，与是否仍在绘制列表内是不同条件。
    fn first_effect_finished(&self) -> bool;
    /// 原 +108 只移除列表项，不能销毁供下次动作重用的缓存实例。
    fn remove_effect(&mut self, animation: UpperSlashAnimation) -> Result<()>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpperSlashState {
    pub effect: UpperSlashEffectState,
    pub armor: UpperSlashArmorState,
}
impl UpperSlashState {
    /// 原 79D14A..79D2AE，调用前须已安装 etc attack info 十一和准备两份缓存 ANI。
    pub fn begin(
        skill: &CNRDSkill,
        attack: &mut AttackInfo,
        weapon_kind: Option<SwordmanWeapon>,
        environment: &mut (impl UpperSlashEnvironment + SkillValueModifier),
    ) -> Result<Self> {
        ensure!(
            skill.index == SKILL,
            "UpperSlash requires its declared skill instance"
        );
        let percent = GetAttackBonusRate(skill, ATTACK_PERCENT, Some(environment));
        let fixed = GetPower(skill, FIXED_DAMAGE, Some(environment));
        crate::jobs::basic::set_skill_damage(attack, percent, fixed)
            .context("native UpperSlash damage division fault")?;
        let scale = match weapon_kind {
            Some(SwordmanWeapon::GreatSword) => 1.0_f32,
            Some(SwordmanWeapon::ShortSword) => 0.8,
            Some(SwordmanWeapon::LightSword) => 1.1,
            _ => 0.9,
        };
        for animation in [UpperSlashAnimation::First, UpperSlashAnimation::Second] {
            environment.set_effect_scale(animation, scale)?;
        }
        SetCurrentAttacknUpForce(
            attack,
            GetLevelData(skill, LIFT_UP, skill.level, Some(environment)),
        );
        SetCurrentAttacknBackForce(
            attack,
            GetLevelData(skill, PUSH_ASIDE, skill.level, Some(environment)),
        );
        environment.set_super_armor(true, true)?;
        Ok(Self {
            effect: UpperSlashEffectState::Pending,
            armor: UpperSlashArmorState::Active,
        })
    }
    /// 原 7878B2..787962；首次第三帧附加特效，第二帧关闭霸体，已结束缓存每次仍调用移除。
    pub fn update(
        &mut self,
        frame: i32,
        weapon_kind: Option<SwordmanWeapon>,
        environment: &mut impl UpperSlashEnvironment,
    ) -> Result<()> {
        if self.effect == UpperSlashEffectState::Pending && frame >= EFFECT_FRAME {
            self.effect = UpperSlashEffectState::Started;
            environment.attach_first_effect(
                if weapon_kind == Some(SwordmanWeapon::ShortSword) {
                    SHORT_SWORD_OFFSET
                } else {
                    [0, 0]
                },
            )?;
        }
        if environment.first_effect_finished() {
            environment.remove_effect(UpperSlashAnimation::First)?;
        }
        if self.armor == UpperSlashArmorState::Active && frame >= RELEASE_FRAME {
            environment.set_super_armor(false, false)?;
            self.armor = UpperSlashArmorState::Released;
        }
        Ok(())
    }
    /// 原离开状态八且职业子状态为上挑：尚未释放则关闭霸体，然后始终移除两份缓存 ANI。
    pub fn leave(&mut self, environment: &mut impl UpperSlashEnvironment) -> Result<()> {
        if self.armor == UpperSlashArmorState::Active {
            environment.set_super_armor(false, false)?;
            self.armor = UpperSlashArmorState::Released;
        }
        for animation in [UpperSlashAnimation::First, UpperSlashAnimation::Second] {
            environment.remove_effect(animation)?;
        }
        Ok(())
    }
}
