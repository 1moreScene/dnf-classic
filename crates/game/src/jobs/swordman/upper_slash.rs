//! 原上挑的攻击资料修改与帧生命周期；输入、MP、冷却和通用动画容器仍使用公共机制。
use crate::character::weapon::SwordmanWeapon;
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
    /// 原 79D14A..79D2AE 的非 PvP 数据分支；调用前须已安装 etc attack info 十一和准备两份缓存 ANI。
    pub fn begin_pve(
        skill: &CNRDSkill,
        attack: &mut AttackInfo,
        weapon_kind: Option<SwordmanWeapon>,
        environment: &mut (impl UpperSlashEnvironment + SkillValueModifier),
    ) -> Result<Self> {
        ensure!(
            skill.index == 46,
            "UpperSlash requires its declared skill instance"
        );
        // 562760 在普通环境直接返回 562690；PvP/equalization 的额外分支不由此接口推断。
        let percent = skill.level_data(0, skill.level, Some(environment));
        let fixed = skill.level_data(3, skill.level, Some(environment));
        super::super::basic::set_skill_damage(attack, percent, fixed)
            .context("native UpperSlash damage division fault")?;
        let scale = f32::from_bits(match weapon_kind {
            Some(SwordmanWeapon::GreatSword) => 0x3f800000,
            Some(SwordmanWeapon::ShortSword) => 0x3f4ccccd,
            Some(SwordmanWeapon::LightSword) => 0x3f8ccccd,
            _ => 0x3f666666,
        });
        for animation in [UpperSlashAnimation::First, UpperSlashAnimation::Second] {
            environment.set_effect_scale(animation, scale)?;
        }
        attack.lift_up = skill.level_data(1, skill.level, Some(environment));
        attack.push_aside = skill.level_data(2, skill.level, Some(environment));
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
        if self.effect == UpperSlashEffectState::Pending && frame >= 3 {
            self.effect = UpperSlashEffectState::Started;
            environment.attach_first_effect(if weapon_kind == Some(SwordmanWeapon::ShortSword) { [5, -18] } else { [0, 0] })?;
        }
        if environment.first_effect_finished() {
            environment.remove_effect(UpperSlashAnimation::First)?;
        }
        if self.armor == UpperSlashArmorState::Active && frame > 1 {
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
