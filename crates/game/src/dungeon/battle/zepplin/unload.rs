//! CNZepplin 的 +6F8 只启动投放读条。+194 交付 16h，再请求不换主体的状态 20。
use super::super::{Monster, PartyFrame, PlayerCharacter, State, summon};
use crate::character::casting;
use anyhow::Result;
use dnf_protocol::peer::SummonPacket;

struct Cast {
    jump: bool,
    last: i32,
    elapsed: i32,
}

pub(super) struct Unload {
    remaining: u8,
    cast: Option<Cast>,
    /// 状态 20 时的三轴坐标与朝向。16h 到达前观察端可以继续推进飞行。
    pending: Option<([i32; 3], bool)>,
}

impl Default for Unload {
    /// 835D38、835D4E 初始化五次投放，共用一份计数和待投放方式。
    fn default() -> Self {
        Self {
            remaining: 5,
            cast: None,
            pending: None,
        }
    }
}

impl Monster {
    /// 836F90 先检查目标、控制席及 1092204，再按 92B830 的两次余数决定是否重启读条。
    pub(in crate::dungeon::battle) fn try_zepplin_unload(
        &mut self,
        player: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        has_target: bool,
        now: i32,
    ) -> Result<()> {
        let Some(flight) = self.zepplin.as_mut() else {
            return Ok(());
        };
        if !matches!(self.state, State::Waiting | State::Moving)
            || flight.unload.remaining == 0
            || flight.unload.pending.is_some()
            || !has_target
            || !party.controller
        {
            return Ok(());
        }
        // 510BB4、504688 的计数包括自身、同伴、敌方召唤物和死亡演出中的怪物。
        let others = party
            .before
            .iter()
            .chain(party.after)
            .filter(|m| !m.acknowledged);
        if others.take(4).count() == 4 || player.runtime.damage.random_value() % 300 >= 10 {
            return Ok(());
        }
        // 83700F 的零分支写 2，非零写 1。4BACF0 允许新一次命中覆盖未结束的施法。
        flight.unload.cast = Some(Cast {
            jump: player.runtime.damage.random_value() & 1 != 0,
            last: now,
            elapsed: 0,
        });
        Ok(())
    }

    /// 836050 在 50A220 前停止施法并清空投放方式，STUCK 也会触发，不回滚已投放的次数。
    pub(in crate::dungeon::battle) fn cancel_zepplin_unload(&mut self) {
        if let Some(flight) = self.zepplin.as_mut() {
            flight.unload.cast = None;
        }
    }

    /// 4BAD20 使用 +50 的对象时间。移动和待机互换时，主体动画可以重启，施法时间独立保留。
    pub(in crate::dungeon::battle) fn zepplin_unload_gauge(&self) -> Option<i32> {
        let cast = self.zepplin.as_ref()?.unload.cast.as_ref()?;
        Some(casting::gauge_width(
            cast.elapsed,
            self.data.zepplin.as_ref()?.unload_ms,
        ))
    }

    /// 836AD0…836C6B 在公共更新后消费刚结束的读条。返回值要求调用方在本帧提交状态 20。
    pub(in crate::dungeon::battle) fn advance_zepplin_unload(
        &mut self,
        player: &mut PlayerCharacter,
        controller: bool,
        now: i32,
        dt: i32,
    ) -> Result<bool> {
        if !controller || self.hp <= 0 {
            self.cancel_zepplin_unload();
            return Ok(false);
        }
        let Some(flight) = self.zepplin.as_mut() else {
            return Ok(false);
        };
        let Some(cast) = flight.unload.cast.as_mut() else {
            return Ok(false);
        };
        let template = self.data.zepplin.as_ref().unwrap();
        cast.elapsed = cast
            .elapsed
            .saturating_add(now.wrapping_sub(cast.last).clamp(0, dt));
        cast.last = now;
        if casting::gauge_width(cast.elapsed, template.unload_ms) < casting::GAUGE_WIDTH {
            return Ok(false);
        }
        let jump = cast.jump;
        flight.unload.cast = None;
        let mut position = self.position.map(crate::physics::round_coordinate);
        self.objects
            .effects
            .push(template.end_of_casting.AddDrawOnlyAniFromParent(
                now,
                position,
                casting::completion_offset(self.hit_height()),
                true,
            )?);
        if jump {
            position[2] += 10;
        }
        let mut packet = crate::passive_object::native_summon_packet(
            self.identity(),
            260,
            self.team(),
            self.info.monster_level,
            position,
            self.right,
            self.inheritance(),
            0,
        )?;
        if jump {
            let row = &mut packet.monsters[0];
            row.action = 1;
            row.data = summon::starfish_launch(|n| player.runtime.damage.random_value() % n);
        }
        self.native_summons.push((false, packet));
        Ok(true)
    }

    /// 83728F 只请求 AIRSHIP_UNLOAD 并减一次剩余数，不经过 50EF20，不中断飞行或攻击。
    pub(in crate::dungeon::battle) fn apply_zepplin_unload(&mut self) -> bool {
        let Some(flight) = self.zepplin.as_mut() else {
            return false;
        };
        let unload = &mut flight.unload;
        if unload.remaining == 0 || unload.pending.is_some() || self.acknowledged {
            return false;
        }
        unload.remaining -= 1;
        unload.pending = Some((
            self.position.map(crate::physics::round_coordinate),
            self.right,
        ));
        self.native.sounds.push("AIRSHIP_UNLOAD");
        true
    }

    /// 16h 已核验控制席和队伍。按 836BBB…836C51 检查来源的一次投放，不在观察席重抽随机数。
    pub(in crate::dungeon::battle) fn permits_zepplin_unload(&self, p: &SummonPacket) -> bool {
        let [row] = p.monsters.as_slice() else {
            return false;
        };
        let Some((mut position, right)) = self
            .zepplin
            .as_ref()
            .and_then(|flight| flight.unload.pending)
        else {
            return false;
        };
        if summon::valid_starfish_launch(row) {
            position[2] += 10;
        } else if row.action != 0 || !row.data.is_empty() {
            return false;
        }
        !self.acknowledged
            && row.index == 260
            && row.level == self.info.monster_level
            && row.position.map(i32::from) == position
            && row.direction == u8::from(right)
            && p.inherited == self.inheritance()
            && row.factory_argument == 0
            && row.field_2d50 == 0
            && row.parameters.is_none()
    }

    /// 完成登记或 06 移交后核销投放。错误的 16h 不阻止后续正确的同一份创建。
    pub(in crate::dungeon::battle) fn finish_zepplin_delivery(&mut self) {
        if let Some(flight) = self.zepplin.as_mut() {
            flight.unload.pending = None;
        }
    }
}
