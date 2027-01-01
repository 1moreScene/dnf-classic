//! 507180 先处理本次 HP 请求，只有未消耗的致死请求进入死亡流程。
use super::*;
use dnf_protocol::peer::StationaryObjectPacket;

impl Monster {
    /// 5071F8…507295 的地下城分支。场景清除和已经确认的频道死亡不重放本地受击。
    pub(super) fn requested_hp(&mut self, value: i32, now: i32) -> Result<i32> {
        if self.training.is_some_and(|t| t.unlimited_hp) && self.hp > 0 && value < self.hp {
            return Ok(self.hp);
        }
        // 5D7EA0 在解除附着前只修改请求值，复活和死亡仍由原有入口处理。
        if let Some(delay)=self.held.as_mut().and_then(|g|g.deferred_death.as_mut()) {
            return Ok(delay.intercept(value));
        }
        // 7DF820 在公共死亡与复活消费前处理致死请求。
        if value <= 0 && self.hp > 0 && self.intercept_buffalo_death() {
            return Ok(self.max_hp() / 10);
        }
        if value > 0 || self.hp <= 0 || self.resurrected || self.data.resurrection_blast.is_none() {
            self.hela_hp_speech(value);
            return Ok(value.max(0));
        }
        let hp = self.max_hp();
        self.pending_blast = Some((self.position(), self.right, now));
        self.consume_resurrection(now)?;
        Ok(hp)
    }

    /// 507100 从本实例删除 20013。505BE2 和 505BF0 通过 +618 切换 AI 模式。
    fn consume_resurrection(&mut self, now: i32) -> Result<()> {
        self.resurrected = true;
        // 6B5961 的通知 0 带参数 1，4BE24D 反转后关闭 +49D。6B596E 延迟恢复。
        self.resurrection_protected = true;
        self.notification_events.schedule(now, 2000, 0);
        self.enter_timed_mode_16(now, 2000)
    }

    /// 50725D 记录致死时的位置和朝向，在本轮取得房间物件分配器后只创建一次。
    pub(super) fn flush_resurrection(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
    ) -> Result<()> {
        let Some((pos, right, now)) = self.pending_blast else {
            return Ok(());
        };
        if !party.controller {
            return Ok(());
        }
        let def = self
            .data
            .resurrection_blast
            .clone()
            .context("missing resurrection blast")?;
        self.objects
            .install_native_scene(self.identity(), self.objects.snapshot());
        self.native_stationary(
            player,
            party,
            now,
            self.identity(),
            def,
            pos,
            right.into(),
            3,
            false,
        )?;
        self.pending_blast = None;
        Ok(())
    }
}

impl Battle {
    /// 15 的 48001 参数 3 是复活产生的对象。HP 由 0C/14 覆盖，避免迟到的创建包抹掉后续伤害。
    pub fn receive_resurrection(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<Option<bool>> {
        if p.index != 48001 || p.parameter != 3 {
            return Ok(None);
        }
        if !self.accepts_stationary(sender, p) || !p.direction.horizontal() {
            return Ok(Some(false));
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.master() == Some(sender)
                && !m.acknowledged
                && !m.resurrected
        }) else {
            return Ok(Some(false));
        };
        let Some(def) = m.data.resurrection_blast.clone() else {
            return Ok(Some(false));
        };
        m.objects
            .install_native_scene(m.identity(), m.objects.snapshot());
        m.install_stationary(p, def, now)?;
        m.consume_resurrection(now)?;
        Ok(Some(true))
    }
}
