//! B013C0 的百分比只供街道显示和下一局初始化，不能把 0% 解释成阵亡。
use super::{PartyRegistry, Phase, Store, notification, now, params, war};
use anyhow::Result;
use dnf_protocol::Frame;

impl PartyRegistry {
    /// 只有本轮实际参战者携带 +214。处于活动 5 时，以复活通知 145 作为恢复满血的边界。
    pub(crate) fn assault_hp_notice(&self, actor: u16) -> Result<Option<Frame>> {
        let Some(percent) = self.online.get(&actor).and_then(|m| m.assault_hp) else {
            return Ok(None);
        };
        if self.is_assault_ghost(actor) {
            return Ok(None);
        }
        Ok(Some(notification(
            war::CHANGE_HP_NOTICE,
            war::ChangeHp { actor, percent }.body()?,
        )))
    }

    /// 159 不含角色号或回合号。战中只认在场存活席，已开打的幸存者可在 258 前补报。
    /// 同一连接可能还有早于 144 发出的 159 在途，故保留最后一笔合法值。
    fn assault_hp_allowed(&self, actor: u16, at: i64) -> bool {
        let Some(room) = self.pvp_room(actor).and_then(|id| self.rooms.get(&id)) else {
            return self.assault_returns.get(&actor) == Some(&true);
        };
        let Phase::Fighting(fight) = &room.phase else {
            return false;
        };
        room.assault_deadline.is_some_and(|end| at < end)
            && room
                .fighters()
                .any(|s| s.actor == actor && !fight.dead[usize::from(s.seat)])
    }
}

impl Store {
    /// 先保存同一频道场次下的角色记录再广播。普通决斗、场外角色与畸形上报均不写库。
    pub(crate) fn report_assault_hp(&mut self, actor: u16, body: &[u8]) -> Result<()> {
        let Ok(percent) = war::ChangeHp::parse_report(body) else {
            return Ok(());
        };
        let at = now()?;
        let Some(m) = self.parties.online.get(&actor) else {
            return Ok(());
        };
        let (c, id) = (m.channel, m.row.id);
        if m.assault_hp.is_none()
            || m.area.town != 7
            || !self
                .parties
                .power_rounds
                .get(&c)
                .is_some_and(|r| r.in_progress(at))
            || self.parties.is_assault_ghost(actor)
            || !self.parties.assault_hp_allowed(actor, at)
            || !self
                .world
                .fighters
                .lock()
                .unwrap()
                .get(&id)
                .is_some_and(|f| f.channel == c)
        {
            return Ok(());
        }
        let frame = notification(
            war::CHANGE_HP_NOTICE,
            war::ChangeHp { actor, percent }.body()?,
        );
        self.database.execute(
            "INSERT INTO power_war_hp(channel,character_id,hp_percent) VALUES(?1,?2,?3)
             ON DUPLICATE KEY UPDATE hp_percent=VALUES(hp_percent)",
            params![c, id, percent],
        )?;
        self.parties.online.get_mut(&actor).unwrap().assault_hp = Some(percent);
        self.town.send_to_area(actor, &frame);
        Ok(())
    }
}
