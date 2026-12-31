//! CNThiefFemale 和 CNThiefGhostRunner 共用的 +6C8、+678 及原槽 4。
use super::*;

/// 7BFF8B、7C0179 的构造都进入 87AFF0。+3008 与 +3010 分别为首次无色标志和后退时钟。
pub(super) struct Instance {
    counter: bool,
    started: i32,
}

impl Instance {
    /// +60C 分别为 87A0D0、87A370，两个虚表的 +6C8 都指向 87C240。
    pub(super) fn new(id: u16, now: i32) -> Option<Self> {
        matches!(native_rtti::ai_mode_callback(id), 0x87A0D0 | 0x87A370).then_some(Self {
            counter: false,
            started: now,
        })
    }
}

impl Monster {
    /// 87B083 把反击表首项 +0D 清零。50A355 同时要求它和生命门 +0C 生效。
    pub(super) fn thief_counter_open(&self) -> bool {
        self.thief.as_ref().is_none_or(|t| t.counter)
    }

    /// 4EA05B → 87ABD0 在 509FB0 后置位首行并说第 24 组第 2 句。控制权转移不重置。
    pub(super) fn thief_cube(&mut self) {
        if let Some(t) = &mut self.thief
            && !t.counter
        {
            t.counter = true;
            self.request_speech(24, Some(2), false);
        }
    }

    /// 50DEF7 → 50E00E → 87C240。4A69C0 读 X 轴方向，4 表示没有横向运动。
    pub(super) fn advance_thief(
        &mut self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        let Some(t) = &self.thief else { return Ok(()) };
        if self.hp <= 0
            || self.acknowledged
            || !matches!(self.state, State::Waiting | State::Moving)
            || self.walking_velocity[0].abs() <= 5.
            || now.wrapping_sub(t.started) <= 3000
        {
            return Ok(());
        }
        let Some((_, target)) = self.live_target(player, party, apcs) else {
            return Ok(());
        };
        // 87C298 的控制门只包住状态提交。87C2F0 的计时复位在两端执行。
        self.thief.as_mut().unwrap().started = now;
        if party.controller {
            let slide_right = target[0] < self.position()[0];
            self.start_native_slot(4, now)?;
            // 87A7E3…87A857 先取远离目标的方向，再交给 4C9040。观察端由 04 恢复运动。
            self.start_horizontal_slide(slide_right, 350, 1000)?;
        }
        Ok(())
    }
}

/// CNThiefMale 的九张最终虚表共用 87B9E0。87A0A0 和 87ADE0 在 879F40 前后额外检查阵营和目标。
pub(super) fn family(id: u16) -> bool {
    matches!(
        native_rtti::ai_mode_callback(id),
        0x879F40 | 0x87A0A0 | 0x87ADE0
    )
}

/// 879E60 读取 D0 至 D3。概率零的实例仍参与同类互斥，自己没有随机起跑入口。
pub(super) fn parameters(id: u16, mob: &Doc) -> Result<Option<[i32; 4]>> {
    if !family(id) {
        return Ok(None);
    }
    let d = mob.field("[int data]")?;
    Ok(Some([
        d.integer(0)?,
        d.integer(1)?,
        d.integer(2)?,
        d.integer(3)?,
    ]))
}

/// +3008、+3040 各用一只钟。两个随机偏移在实例初始化时独立抽取，此后只重启时钟。
pub(super) struct Chase {
    limit: i32,
    interval: i32,
    last: i32,
    start: Option<i32>,
}

impl Monster {
    /// +303C 同时供同类排斥检查和 +194 的动作维持读取。
    pub(super) fn thief_chasing(&self) -> bool {
        self.thief_chase.as_ref().is_some_and(|c| c.start.is_some())
    }

    /// 87BD82 的 +230 由 46F2F0 加入，87BAC0 由 46F410 撤下，不改变原属性。
    pub(super) fn thief_chase_bonus(&self) -> f32 {
        if self.thief_chasing() {
            self.data.thief_chase.unwrap()[3] as f32 * 0.001
        } else {
            0.
        }
    }

    /// 87BA90、87BBA4、87BFCD 同步撤下加速与 CNSuperArmor。到达目标和失败走不同语音。
    pub(super) fn finish_thief_chase(&mut self, now: i32, failed: bool) -> Result<()> {
        let Some(c) = self.thief_chase.as_mut() else {
            return Ok(());
        };
        if c.start.take().is_none() {
            return Ok(());
        }
        c.last = now;
        if failed {
            self.request_speech(24, Some(1), false);
        }
        self.change_native_ai_mode(4, now)?;
        if self.attack_motion.extra == Some(1)
            && matches!(self.state, State::Waiting | State::Moving)
        {
            self.replace_motion_body(None, Some(now))?;
        }
        Ok(())
    }

    /// 87B9E0 → 50D200。先查上一帧已锁定的目标，再进行普通选招。观察端不提交 05。
    pub(super) fn advance_thief_chase(
        &mut self,
        player: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        let [limit, interval, chance, _] = self.data.thief_chase.unwrap();
        if chance <= 0 || self.acknowledged {
            return Ok(());
        }
        let mut roll = || player.runtime.damage.random_value();
        let c = self.thief_chase.get_or_insert_with(|| {
            Box::new(Chase {
                limit: limit + (roll() % 1000) as i32,
                interval: interval + (roll() % 1000) as i32,
                last: self.created,
                start: None,
            })
        });
        let (start, limit, last, interval) = (c.start, c.limit, c.last, c.interval);
        let target = self.live_target(player, party, apcs).map(|(_, p)| p);
        if let Some(t) = start {
            // 87BA22 在超时之前执行，408580 对 Y 使用场景纵深换算。
            if target.is_some_and(|p| crate::global::motion::GetDistanceObject(self.position(), p, false) < 50) {
                self.finish_thief_chase(now, false)?;
                if party.controller {
                    self.start_native_slot(2, now)?;
                }
                return Ok(());
            }
            if now.wrapping_sub(t) > limit || self.hp <= 0 {
                self.finish_thief_chase(now, true)?;
                if party.controller && self.hp > 0 {
                    self.switch(State::Waiting, now)?;
                }
                return Ok(());
            }
        } else {
            if self.hp <= 0
                || !matches!(self.state, State::Waiting | State::Moving)
                || now.wrapping_sub(last) <= interval
                || self.hakudo_dog()
            {
                return Ok(());
            }
            self.thief_chase.as_mut().unwrap().last = now;
            if (player.runtime.damage.random_value() % 100) as i32 >= chance {
                return Ok(());
            }
            let Some([x, y, _]) = target else {
                return Ok(());
            };
            self.request_speech(24, Some(0), false);
            self.set_native_ai_destination([x, y], now)?;
            self.thief_chase.as_mut().unwrap().start = Some(now);
            // 87BE49 的 +3084 只允许在本次开始时扫描一次。FE9FE0 是 CNThiefMale 基类。
            for other in party.before.iter().chain(party.after) {
                if other.data.thief_chase.is_none() || other.acknowledged {
                    continue;
                }
                let busy = other.state_packet().state == 17;
                if busy || other.thief_chasing() {
                    if busy {
                        self.native.sounds.push("R_THIEF_CATCH");
                    }
                    self.finish_thief_chase(now, true)?;
                    if party.controller {
                        self.switch(State::Waiting, now)?;
                    }
                    return Ok(());
                }
            }
        }
        // 87C094 重装被切走的主体。只有模式或状态离开时才重新记录目的地。
        if (self.native_ai_mode.mode != 25 || !matches!(self.state, State::Moving | State::Waiting))
            && let Some([x, y, _]) = target
        {
            if party.controller {
                self.switch(State::Waiting, now)?;
            }
            self.set_native_ai_destination([x, y], now)?;
        }
        if matches!(self.state, State::Moving | State::Waiting) {
            self.replace_motion_body(Some(1), Some(now))?;
        }
        Ok(())
    }
}
