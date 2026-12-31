//! 圣职者在公共攻击安装前选择本体，安装后按驱魔震慑、离手或当前武器提交相应反馈。
use super::{Actions, TABLE, exorcist_mastery, monk};
use crate::{
    character::{
        action_entry::ActionEntryRequest, runtime::CharacterRuntime, state::CharacterState,
    },
    global::object::GetState,
    jobs::{basic::ActionTable, player::PlayerEffects},
    skill::SkillModifierChain,
};
use anyhow::Result;

/// 7579A0、7579E0。普通攻击和连段窗口必须使用同一张动作表，离手优先于驱魔震慑。
pub(in crate::jobs) fn normal_attack(
    r: &CharacterRuntime,
    index: i32,
    modifier: &SkillModifierChain,
) -> ActionTable {
    if !r.resources.motions.isCarryWeapon() {
        monk::basic_attack::table(r, modifier, index)
    } else if exorcist_mastery::force_active(r) {
        exorcist_mastery::force_table()
    } else {
        TABLE
    }
}

impl Actions {
    /// 76C708、76C74C 在公共动作安装前选主体和 ATK，不提前消耗普通攻击音。
    pub(in crate::jobs) fn select_attack(
        &mut self,
        r: &mut CharacterRuntime,
        entry: &ActionEntryRequest,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        self.exorcist_mastery.select(r, entry)?;
        if let Some(driver) = &mut self.will_driver {
            driver.attacks.select(r, entry, modifier)?;
        }
        Ok(())
    }

    /// 公共安装完成后先检查拳气，离手攻击或驱魔震慑已设置语音时不重复播放。
    pub(in crate::jobs) fn after_attack(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        if GetState(&r.action) == CharacterState::DashAttack
            && let Some(physical) = &mut self.physical
        {
            physical.dash(r)?;
        }
        if let Some(driver) = &mut self.will_driver
            && driver.attacks.after_entry(r, modifier, effects)?
        {
            return Ok(());
        }
        if !self.exorcist_mastery.after_entry(r, modifier)? {
            attack_sounds(r);
        }
        Ok(())
    }
}
/// 774D48..774EED 的初始 +3350=0 分支。末击首帧的 PR_4ATK0 由主体 ANI 提交。
fn attack_sounds(r: &mut CharacterRuntime) {
    let res = &mut r.resources;
    match GetState(&r.action) {
        CharacterState::NormalAttack => match r.action.getAttackIndex() {
            0 => {
                res.play("R_PR_ATK_01");
                res.play("R_PUNCH12");
            }
            1 => {
                res.play("R_PR_ATK_02");
                res.play("PUNCH3");
            }
            2 => {
                res.play("PR_3ATK");
                res.play("DUPPER");
            }
            3 => {
                res.motions.attack.hit_wav = res.weapon_sound(1);
                res.sound_at_frame(3, res.weapon_sound(0));
                res.sound_at_frame(4, "AUPPER_CRASH");
            }
            _ => {}
        },
        CharacterState::JumpAttack => {
            res.play("PR_JATK_01");
            res.motions.attack.hit_wav = res.weapon_sound(1);
            res.sound_at_frame(3, res.weapon_sound(0));
        }
        CharacterState::DashAttack => res.sound_at_frame(5, "SUPPER_01"),
        _ => {}
    }
}
