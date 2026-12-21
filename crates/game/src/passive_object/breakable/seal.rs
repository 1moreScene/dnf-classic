//! CNSealedGateOfHellDungeon 的阶段与附层。守护者按 16h 同步，派对成员按通知 29 预留。
use super::*;

impl PassiveObject {
    /// 最后一波离开等待表后仍需推进开门动作，其他机关无需遍历守护者。
    pub(crate) fn is_bound_seal(&self) -> bool {
        self.stage.mechanism.seal_hp.is_some() && !self.dead
    }

    /// 6C36F0 取基准等级能力表的 HP 并乘以槽 11 的百分比。
    pub fn bind_seal(&mut self, reference: i32) -> Result<()> {
        if self.kind() != Some(Breakable::SealedGateOfHellDungeon) {
            return Ok(());
        }
        let d = &self.definition.document.int_data;
        ensure!(
            d.len() >= 16 && d[14] == 4 && reference > 0,
            "invalid seal parameters"
        );
        let hp = crate::numeric::truncate_i32(f64::from(reference) * f64::from(d[11]) * 0.01);
        ensure!(hp > 0, "invalid seal durability");
        self.hp = Some(hp);
        self.stage.mechanism.seal_hp = Some(hp);
        Ok(())
    }

    /// 6C24A0 同一击可跨越多个阈值，最后一个阈值决定显示的两层动画。
    pub(super) fn hit_seal(&mut self, hp: i32, max: i32, now: i32) -> Result<()> {
        let s = &mut self.stage.mechanism;
        if s.cycle == 0 {
            let before = s.wave;
            for (i, &threshold) in self.definition.document.int_data[7..11]
                .iter()
                .enumerate()
                .skip(before)
            {
                if i64::from(hp) * 100 > i64::from(max) * i64::from(threshold) {
                    break;
                }
                s.pending += 1;
                s.wave = i + 1;
            }
            let count = s.wave;
            if count != before {
                self.attached.clear();
                self.attach_slots(now, &[(count + 1, 100), (count + 5, 200)])?;
            }
        } else if s.cycle == 1 {
            s.cycle = 2;
            s.pending = self.definition.document.int_data[14] as usize;
            self.damage_box_enabled = false;
            self.switch_map_motion(Some(10), now)?;
            self.attach_slots(now, &[(11, 100)])?;
        }
        Ok(())
    }

    /// 6C38D0、6C4FA0 等待本门的守护者退出和第一阶段耐久耗尽。
    pub(crate) fn seal_update(&mut self, active: usize, now: i32) -> Result<bool> {
        if self.kind() != Some(Breakable::SealedGateOfHellDungeon) || self.dead {
            return Ok(false);
        }
        let s = &mut self.stage.mechanism;
        if s.cycle == 0
            && self.hp.is_some_and(|hp| hp <= 0)
            && s.pending == 0
            && active == 0
            && self.stage.summons.issued >= self.definition.document.int_data[14] as usize
        {
            s.cycle = 1;
        }
        if s.cycle == 2 && self.animation.as_ref().is_some_and(|a| a.finished) {
            s.cycle = 3;
            self.switch_map_motion(Some(12), now)?;
            self.attach_slots(now, &[(13, 100)])?;
        }
        Ok(self.stage.mechanism.cycle >= 2)
    }
}
