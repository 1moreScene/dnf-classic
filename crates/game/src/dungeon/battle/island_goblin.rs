//! 四种哥布林的远程 AI，84F890 的命令不走召唤物 ETC_COMMAND。
use super::*;

/// 四个最终 +60C 读取同一组模式。+2620 未设置时和非零列取相同概率。
pub(super) fn ranged(id: u16) -> bool {
    matches!(native_rtti::ai_mode_callback(id), 0x84B310 | 0x84FF90 | 0x84E0B0 | 0x851780)
}

impl Monster {
    /// 50B351 检查纵移方向及 +2658，越过攻击区边缘时提交原槽零，恢复模式一。
    pub(super) fn alignment_attack(&mut self, target: bool, now: i32) -> Result<bool> {
        if self.native_ai_mode.mode == 2
            && target
            && let Some((goal, dir)) = self.native_ai_mode.alignment
            && self.walking_velocity[1].signum() == dir as f32
            && self.walking_velocity[1] != 0.
            && (self.position()[1] - goal) * dir >= 0
        {
            self.change_native_ai_mode(1, now)?;
            if let Some(slot) = self.data.attack_slot(0) {
                self.switch(State::Attack(slot), now)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 508D93 以当前横坐标为起点，+265C 在两端各保留 40。相同时向左退。
    pub(super) fn ranged_retreat(&mut self, target_x: i32, width: i32) -> [i32; 2] {
        let x = self.position()[0];
        if x <= target_x {
            self.native_ai_mode.crossing_x = (x - 70).max(40);
            [-1, 0]
        } else {
            self.native_ai_mode.crossing_x = (x + 70).min(width - 40);
            [1, 0]
        }
    }

    /// 四个 +60C 都先执行 50B180。84FFF7 持有目标后先抽命令，再依序抽对齐和近距退避。
    pub(super) fn island_mode(
        &mut self,
        target: Option<[i32; 3]>,
        width: i32,
        now: i32,
        mut roll: impl FnMut() -> u32,
    ) -> Result<bool> {
        self.advance_native_ai_mode_base(target.is_some(), now)?;
        let attacked = self.alignment_attack(target.is_some(), now)?;
        let x = self.position()[0];
        let goal = self.native_ai_mode.crossing_x;
        let vx = self.walking_velocity[0];
        if self.native_ai_mode.mode == 3 && ((vx < 0. && x <= goal) || (vx > 0. && x >= goal)) {
            self.change_native_ai_mode(1, now)?;
        }
        let sharedo = native_rtti::sharedo(self.info.monster_index);
        match (self.native_ai_mode.mode, target) {
            (0, _) | (1, None) => self.change_native_ai_mode(15, now)?,
            (13, _) | (15, Some(_)) => self.change_native_ai_mode(1, now)?,
            (1, Some([tx, _, _])) => {
                if sharedo && roll() % 100 < 3 {
                    self.native_ai_mode.island_command = Some(tx);
                } else {
                    // 8517F4、84E124 各自取对齐和退避门限，退避不乘条件系数。
                    let (chance, retreat) = match native_rtti::ai_mode_callback(self.info.monster_index) {
                        0x851780 => (5, 15),
                        0x84FF90 => (5, 10),
                        _ => (3, 10),
                    };
                    let factor = if self.condition.is_some_and(|c| c[1] == 0) {
                        2
                    } else {
                        1
                    };
                    if roll() % 100 < chance * factor {
                        self.change_native_ai_mode(2, now)?;
                    } else if roll() % 100 < retreat && x.abs_diff(tx) <= 60 && x > 40 && x < width - 40
                    {
                        self.change_native_ai_mode(3, now)?;
                    }
                }
            }
            _ => (),
        }
        Ok(attacked)
    }

    /// 4C3370 和 4C35D0 的偏移实参均为零。跟随绘制和移除交给原命令动画。
    pub(super) fn island_feedback(
        &mut self,
        feedback: &crate::object_feedback::CommandFeedback,
        received: bool,
        now: i32,
    ) -> Result<()> {
        let (owner, pos, height) = (self.identity(), self.position(), self.hit_height());
        feedback.play(
            received,
            &mut self.objects,
            owner,
            pos,
            height,
            self.data.floating_height,
            [0; 2],
            now,
        )
    }
}
impl Battle {
    /// 84F890 按对象登记顺序对同队 IslandGab 调 B48BA0(7, X, 0)。
    /// 84B720 仅在状态零显示接收图形。4FC5C4 在 +2A0 处检查受令者控制权，其他席等 05。
    pub(super) fn island_command(&mut self, source: usize, x: i32, now: i32) -> Result<()> {
        let leader = &self.monsters[source];
        if leader.master() != Some(self.roster.local)
            || !native_rtti::sharedo(leader.info.monster_index)
        {
            return Ok(());
        }
        let pos = leader.position();
        let team = leader.team();
        let feedback = &self.monster_resources.feedback;
        for i in 0..self.monsters.len() {
            let m = &mut self.monsters[i];
            if !native_rtti::island_gab(m.info.monster_index)
                || m.acknowledged
                || m.team() != team
                || crate::global::motion::GetDistanceObject(pos, m.position(), false) > 300
            {
                continue;
            }
            if matches!(m.state, State::Waiting | State::Moving) {
                m.island_feedback(feedback, true, now)?;
                m.right = (m.position()[0] as u32) < x as u32;
                if m.master() == Some(self.roster.local)
                    && let Some(slot) = m.data.attack_slot(0)
                {
                    m.switch(State::Attack(slot), now)?;
                }
            }
            let leader = &mut self.monsters[source];
            leader.island_feedback(feedback, false, now)?;
            leader.native.sounds.push("GOBLIN_COMMAND");
        }
        Ok(())
    }
}
