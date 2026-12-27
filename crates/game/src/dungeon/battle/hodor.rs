//! 7B4DDD 的 DFDC64 虚表。技能参数由法阵给出，投射物使用公共怪物投掷与接收路径。
use super::*;
use dnf_pvf::equipment::ChangeStatus;

impl Template {
    /// 848EC0、849380 和 849CD7。原召唤参数 +2 是技能等级，不能用实际怪物等级判断新动作。
    pub(super) fn install_hodor_skill(
        &mut self,
        mob: &Doc,
        level: u8,
        parameters: [i32; 17],
    ) -> Result<()> {
        let ints = mob.field("[int data]")?;
        self.hodor_boost = Some([ints.integer(0)?, ints.integer(1)?, ints.integer(2)?]);
        for skill in &mut self.skills {
            let slot = skill.index;
            ensure!(slot < 7, "invalid Hodor attack slot");
            skill.cooltime = parameters[slot];
            skill.enabled &= i32::from(level) >= ints.integer(5 + slot)?;
            if slot == 2 {
                let stun = &mut skill
                    .attack
                    .as_mut()
                    .context("missing Hodor charged attack")?
                    .active_status[0];
                stun.probability = parameters[7] as f32 * 0.1;
                stun.level = parameters[8];
            }
        }
        Ok(())
    }
}

impl Monster {
    /// 84A3FC、84A4D0。第 2 帧只追加一次移速、攻速，原两个附加分别使用 90、91。
    pub(super) fn hodor_boost(&mut self, now: i32) {
        let Some([movement, attack, duration]) = self.data.hodor_boost else {
            return;
        };
        for (kind, value, category) in [(11, movement, 90), (10, attack, 91)] {
            self.attach_stat_group(
                vec![ChangeStatus {
                    kind,
                    percent: false,
                    value: value as f32,
                }],
                duration,
                now,
                true,
                Some((category, 1)),
            );
        }
    }
}
