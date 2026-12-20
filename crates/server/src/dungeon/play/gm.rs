//! 已鉴权的房间操作。网络客户端不能指定强制死亡来源或免费复活目标。
use super::*;
use dnf_protocol::chat::{CHAT, Chat, gm::Command};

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
                anyhow::ensure!(
                    state.dead.contains(&actor)
                        && state.revival_deadline.is_none_or(|t| Instant::now() < t),
                    "not revivable"
                );
                state.restore_life(actor);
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
                let mut targets = state
                    .alive
                    .values()
                    .filter(|m| {
                        m.is_box_monster == 0 && !state.companions.contains(&m.monster_unique_id)
                    })
                    .map(|m| {
                        (
                            state.bosses.get(&m.monster_unique_id).copied(),
                            m.monster_unique_id,
                        )
                    })
                    .collect::<Vec<_>>();
                targets.sort_unstable_by_key(|(boss, _)| boss.is_some());
                for (boss, uid) in targets {
                    if boss == Some(false) {
                        self.play_event(store, PlayEvent::GmBoss(uid), out)?;
                    }
                    self.play_event(store, PlayEvent::BossClear(uid), out)?;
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
