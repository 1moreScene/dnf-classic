//! 4A40C3、5386A0、5386E0。留言仅由本频道上次结算时的获奖角色在雕像所在地编辑。
use super::notification;
use crate::{Session, Store, db::params};
use anyhow::{Context, Result};
use dnf_protocol::{Frame, Reader, guild::power::*};
use dnf_pvf::{
    npc::Npc,
    town::{Map, Town},
};

impl Store {
    /// 按 196 的结算快照取姓名。重登不从现有公会或同名角色推定旧名次的归属。
    pub(crate) fn power_messages(&self, channel: u8, out: &mut Vec<Frame>) -> Result<()> {
        let mut stmt = self.database.prepare(
            "SELECT place,message FROM power_war_messages WHERE channel=?1 ORDER BY place",
        )?;
        let mut messages = stmt.query([channel])?;
        let mut body = vec![0, 0];
        while let Some(row) = messages.next()? {
            let place = row.get::<_, u8>(0)?;
            let Some(author) = self.statue_name(channel, place)? else {
                continue;
            };
            EventMessage {
                place,
                message: row.get(1)?,
                author,
            }
            .write(&mut body)?;
            body[1] += 1;
        }
        if body[1] > 0 {
            out.push(notification(SERVER_MESSAGE_INFO, body));
        }
        Ok(())
    }

    /// 同一频道的榜单只有三行，按角色编号读取对应的原始名称。
    fn statue_name(&self, channel: u8, place: u8) -> Result<Option<String>> {
        let bytes: Vec<u8> = self.database.query_row(
            "SELECT appearance FROM power_war_ranking WHERE channel=?1",
            [channel],
            |r| r.get(0),
        )?;
        let Some(Notice::Ranking(rows)) =
            Notice::parse(POWER_WAR_REWARD_CHARACTER_RANKING, &bytes)?
        else {
            return Ok(None);
        };
        Ok(rows
            .get(usize::from(place).wrapping_sub(1))
            .map(|r| r.name.clone()))
    }
}

impl Session {
    /// 两次提交分别检查当前租约、地图、NPC 角色和结算编号，拒绝换图及跨场失效的申请。
    fn statue_owner(&self, store: &Store, place: u8) -> Result<Option<String>> {
        let Some(id) = self.item_owner(store) else {
            return Ok(None);
        };
        if store.parties.pvp_room(self.actor_id).is_some()
            || store.power_statue_id(self.channel, place)? != Some(id)
        {
            return Ok(None);
        }
        let area = self.area.as_ref().context("missing statue area")?;
        let town = Town::load(&store.archive, area.town)?;
        let (_, map) = Map::load(&store.archive, town.area(area.area)?)?;
        for row in map.npcs {
            let npc = Npc::load(&store.archive, row.id.try_into()?)?;
            if npc.role("[powerwar statue]") == Some(i32::from(place)) {
                let author = store.statue_name(self.channel, place)?;
                return Ok(author.filter(|a| {
                    store
                        .parties
                        .online
                        .get(&self.actor_id)
                        .is_some_and(|m| m.name == *a)
                }));
            }
        }
        Ok(None)
    }

    /// 41F83C 检查失败仍读名次。41F7D4 保存时只读一字节结果，显示始终由通知 206 更新。
    pub(crate) fn power_statue_message(&self, store: &mut Store, frame: &Frame) -> Result<Vec<u8>> {
        let mut reader = Reader::new(&frame.body);
        if frame.opcode == SERVER_MESSAGE_CHECK {
            let place = reader.u8().unwrap_or_default();
            return Ok(
                if reader.padding().is_ok() && self.statue_owner(store, place)?.is_some() {
                    vec![1, place]
                } else {
                    vec![0, 3, place]
                },
            );
        }
        let Ok(message) = EventMessage::read(&mut reader) else {
            return Ok(vec![0, 1]);
        };
        if reader.padding().is_err() || event_message_bytes(&message.message).is_err() {
            return Ok(vec![0, 1]);
        }
        let place = message.place;
        if self.statue_owner(store, place)?.as_ref() != Some(&message.author) {
            return Ok(vec![0, 3]);
        }
        let mut body = vec![1, 1];
        message.write(&mut body)?;
        let tx = store.database.transaction()?;
        tx.execute(
            "DELETE FROM power_war_messages WHERE channel=?1 AND place=?2",
            params![self.channel, place],
        )?;
        tx.execute(
            "INSERT INTO power_war_messages(channel,place,message) VALUES(?1,?2,?3)",
            params![self.channel, place, message.message],
        )?;
        tx.commit()?;
        store
            .parties
            .broadcast_channel(self.channel, &notification(SERVER_MESSAGE_INFO, body));
        Ok(vec![1, place])
    }
}
