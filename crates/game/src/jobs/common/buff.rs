//! 4E7290 共通技能的读条完成效果。未确认和中断不写入附加对象。
use dnf_pvf::equipment::change_status as stat;
use super::*;
use crate::{character::runtime_resources::CharacterResources, skill::CNRDSkill};

impl TimedEffect {
    /// 跃翔、远古记忆和不屈意志使用本次技能修正。图标入列及完成音仍由统一出口处理。
    pub(super) fn finish_common(
        &mut self,
        s: &CNRDSkill,
        env: &mut PlayerSkillEnvironment,
        res: &mut CharacterResources,
    ) -> Result<()> {
        let id = s.index;
        match id {
            skill_id::JUMP_POWER_UP | skill_id::MAGICAL_ATTACK_UP => {
                self.duration = GetLevelData(s, 0, s.level, Some(env));
                let (kind, value, frame, sound) = if id == skill_id::JUMP_POWER_UP {
                    (stat::JUMP_POWER, GetIntData(s, 0, Some(env)), 4, "BUFF_LEAP")
                } else {
                    (stat::INTELLIGENCE, GetLevelData(s, 1, s.level, Some(env)), 5, "BUFF_INTUP")
                };
                self.changes.push(crate::global::status::CreateChangeStatus(
                    kind,
                    false,
                    value as f32,
                ));
                self.icon = frame;
                self.register_skill(0);
                res.play(sound);
            }
            skill_id::SUPER_ARMOR_ON_CAST => {
                self.duration = GetLevelData(s, 1, s.level, Some(env));
                self.armor_percent = GetLevelData(s, 0, s.level, Some(env)) as f32 * 0.1;
                self.icon = 0x15;
            }
            _ => anyhow::bail!("unknown buff skill"),
        }
        Ok(())
    }
}
