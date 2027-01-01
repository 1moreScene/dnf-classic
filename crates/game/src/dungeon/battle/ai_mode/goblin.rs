//! 849A20 的普通过渡和 B48B70 收尾。+4 的最终覆盖决定能否消费 848CF0。
use crate::global::object::IsBoss;
use super::*;

impl Monster {
    /// 7B4B20 → 8483B0。8486B0 和 848A60 等子类清掉 +3060，伊凡保留并追加通知。
    pub(in crate::dungeon::battle) fn ordinary_goblin_bomb(&self) -> bool {
        native_rtti::goblin_suicide(self.info.monster_index)
    }

    /// 849A20 在控制端的 +60C 调用。同行为的派生构造中 84AD41 和 8486CA 也清零 +3018。
    pub(in crate::dungeon::battle) fn advance_goblin_mode(
        &mut self,
        now: i32,
        mut random: impl FnMut() -> u32,
    ) -> Result<()> {
        if native_rtti::ai_mode_callback(self.info.monster_index) == 0x84C430 {
            return self.advance_kinol_mode(now, random);
        }
        if native_rtti::ai_mode_callback(self.info.monster_index) != 0x849A20
            || self.native_ai_mode.mode == 7
        {
            return Ok(());
        }
        let target = self.control.target.is_some();
        self.advance_native_ai_mode_base(target, now)?;
        match (self.native_ai_mode.mode, target) {
            (0, _) => self.initialize_native_ai_mode(now)?,
            (4 | 5, false) => self.change_native_ai_mode(13, now)?,
            (13..=15, true) => self.change_native_ai_mode(4, now)?,
            (4, true) => {
                // 84A19D…84A21E 插值 int data 0、1。当前普通模板缺项，43E66E 返回零。
                // 849A7B 仍取一次随机数，不能把下一次抽取提前。
                let _ = random();
            }
            _ => {}
        }
        if target && self.state_packet().state == 0 && self.ai_condition() == Some([0, 0]) {
            let chance = if self.ordinary_goblin_bomb() || self.ivan() {
                100
            } else {
                0
            };
            if (random() as i32 % 100) < chance && self.native_ai_mode.mode != 20 {
                if self.ivan() {
                    self.arm_ivan(500, now)?;
                } else if self.ordinary_goblin_bomb() {
                    self.arm_goblin(500, now)?;
                }
            }
        }
        Ok(())
    }

    /// 849B3E → 4C35D0 停步，延时通知 15 交给最终 +4。重复思考不能重置首次通知。
    pub(in crate::dungeon::battle) fn arm_goblin(&mut self, delay: i32, now: i32) -> Result<()> {
        self.change_native_ai_mode(20, now)?;
        self.walking_velocity = [0.; 2];
        if self.state == State::Moving {
            self.switch(State::Waiting, now)?;
        }
        self.notification_events.schedule(now, delay, 15);
        Ok(())
    }

    /// 848D1C 的六种类型直接退出父类分支。84907E 的伊凡覆盖另行处理。
    pub(in crate::dungeon::battle) fn goblin_notification(
        &mut self,
        command: i32,
        now: i32,
    ) -> Result<()> {
        if self.hp <= 0 || self.act_destroyed {
            return Ok(());
        }
        let kind = self.info.monster_type;
        match command {
            15 if !IsBoss(kind) && !crate::combat::is_champion(kind) => {
                self.change_native_ai_mode(7, now)?;
                self.ador.frenzy_since = now;
                self.native.sounds.push("GOBLIN_SUICIDAL");
                // 848DC0 在模式切换和声音之后从 2、3 中选择台词。
                let index = (self.reaction.runtime.random_value() & 1) as usize;
                self.request_speech(24, Some(index + 2), true); // 848DDD 再经 501530。
            }
            14 => self.ador.explode = true,
            _ => {}
        }
        Ok(())
    }
}
