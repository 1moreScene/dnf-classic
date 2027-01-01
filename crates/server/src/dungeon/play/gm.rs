//! 已鉴权的房间操作。网络客户端不能指定强制死亡来源或免费复活目标。
use super::*;
use dnf_protocol::chat::{
    CHAT, Chat,
    gm::{Command, ROOM_CLEARED},
};

impl Session {
    /// 只取已加载房间内激活的敌人。箱子与地图友军不参与清场。
    pub(crate) fn gm_dungeon(
        &mut self,
        store: &mut Store,
        action: Command<'_>,
        out: &mut Vec<Frame>,
    ) -> Result<()> {
        let actor = self.actor_id;
        let party = store.parties.find(actor);
        let (entry, state) = if let Some(p) = party {
            store.parties.battle(p)
        } else {
            self.dungeon.as_mut().map(|i| (&mut i.entry, &mut i.combat))
        }
        .context("missing dungeon")?;
        anyhow::ensure!(
            entry.phase() == EntryPhase::Ready && state.clear.is_none(),
            "inactive room"
        );
        match action {
            Command::Revive => {
                let now = Instant::now();
                anyhow::ensure!(state.revivable(actor, now), "not revivable");
                state.restore_life(actor);
                let seats = party.map_or([Some(actor), None, None, None], |p| p.members);
                state.tower_deadline(entry, seats, now);
                let mut body = actor.to_le_bytes().to_vec();
                body.push(1);
                let f = notification(CHANGE_CHARAC_LIVE, body);
                if let Some(p) = party {
                    store.parties.broadcast(p, &f);
                } else {
                    out.push(f);
                }
            }
            Command::Kill => {
                // 登记领主时只包含常驻敌人，先按 UID 结算普通行，再逐个检查领主。
                let targets = state
                    .alive
                    .iter()
                    .filter(|&(uid, m)| {
                        m.is_box_monster == 0
                            && !state.companions.contains(uid)
                            && !state.bosses.contains_key(uid)
                    })
                    .map(|(&uid, _)| uid)
                    .collect::<Vec<_>>();
                let bosses = state
                    .bosses
                    .iter()
                    .map(|(&uid, &checked)| (uid, checked, state.alive.contains_key(&uid)))
                    .collect::<Vec<_>>();
                for uid in targets {
                    self.play_event(store, PlayEvent::BossClear(uid), out)?;
                }
                for (uid, checked, alive) in bosses {
                    // 42 和 127 可分开到达。已结算的领主仅补校验，不重复发放击杀奖励。
                    if !checked {
                        self.play_event(store, PlayEvent::GmBoss(uid), out)?;
                    }
                    if alive {
                        self.play_event(store, PlayEvent::BossClear(uid), out)?;
                    }
                }
                // 29 只预留条件怪的 UID，频道看不到物件实际释放和席位域召唤。
                // 即使普通行已清空，也要按 38 的顺序通知本房各控制席核对在场敌人。
                let receipt = notification(CHAT, Chat::system_body(ROOM_CLEARED)?);
                if let Some(p) = party {
                    store.parties.broadcast(p, &receipt);
                } else {
                    out.push(receipt);
                }
            }
            Command::Score { style, value } => {
                anyhow::ensure!(entry.script().normal_entry(), "special dungeon");
                let metric = if style { "style" } else { "tech" };
                out.push(notification(
                    CHAT,
                    Chat::system_body(&format!("{metric}: {value} (this dungeon)"))?,
                ));
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
