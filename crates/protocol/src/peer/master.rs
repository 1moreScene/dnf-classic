//! 项目 TLS 扩展只给 06 增加确认。该对象随后产生的状态必须排在确认之后，其他对象仍可立即发送。
use super::*;
use crate::nudp::PeerMessage;
use std::collections::VecDeque;

#[derive(Default)]
pub(crate) struct Assignments {
    waiting: VecDeque<Transfer>,
    pub(crate) ready: Vec<PeerMessage>,
}

struct Transfer {
    packet: PeerMessage,
    following: Vec<PeerMessage>,
}

impl Assignments {
    /// 连接内的确认与提交顺序一致。同对象再次换主时，其后产生的包跟随最近一次提交。
    pub(crate) fn submit(&mut self, packet: PeerMessage) {
        self.waiting.push_back(Transfer {
            packet,
            following: Vec::new(),
        });
    }

    /// 04、05、0C、13 和 17 均以实际发送对象开头。不能让同帧基准或注销越过 06。
    pub(crate) fn outbound(&mut self, p: PeerMessage) -> Option<PeerMessage> {
        // 同一份 22 可能跨越多个待确认的 06，只延迟其中尚未交接的行。
        if !self.waiting.is_empty() && (p.kind, p.opcode) == (2, MONSTER_AI_CONDITION) {
            let mut rows = MonsterAICondition::decode_body(&p.body).ok()?;
            rows.retain(|r| {
                if let Some(t) = self
                    .waiting
                    .iter_mut()
                    .rev()
                    .find(|t| t.packet.body[..4] == r.object.map(u16::to_le_bytes).concat())
                {
                    t.following
                        .extend(MonsterAICondition::messages(std::slice::from_ref(r)));
                    false
                } else {
                    true
                }
            });
            return MonsterAICondition::messages(&rows).next();
        }
        let source = match (p.kind, p.opcode) {
            (1, MOTION | SET_HP) | (2, SET_STATE | HIT | DESTROY_OBJECT) => p.body.get(..4),
            (2, CREATE_PASSIVE_OBJECT | SUMMON_MONSTER) => p.body.get(1..5),
            _ => None,
        };
        if let Some(id) = source
            && let Some(t) = self
                .waiting
                .iter_mut()
                .rev()
                .find(|t| t.packet.body[..4] == *id)
        {
            t.following.push(p);
            return None;
        }
        Some(p)
    }

    /// 只释放实际提交过的原包。拒绝的旧提交不补发，晚到或重复的确认无副作用。
    pub(crate) fn confirm(&mut self, body: &[u8]) {
        if let Some(index) = self.waiting.iter().position(|t| t.packet.body == body) {
            self.waiting.drain(..index);
            let mut t = self.waiting.pop_front().unwrap();
            self.ready.push(t.packet);
            self.ready.append(&mut t.following);
        }
    }

    /// 频道确认死亡后丢弃相同地图行被拒绝的迟到委派，不影响同号召唤物。
    pub(crate) fn died(&mut self, uid: u16) {
        let key = [0x211u16, uid].map(u16::to_le_bytes).concat();
        self.waiting.retain(|t| !t.packet.body.starts_with(&key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 多对象 22h 只延后等待频道确认的 06 目标，确认后按原次序恢复。
    #[test]
    fn breakable_monster_condition_order() -> Result<()> {
        let mut pending = Assignments::default();
        let object = [0x211, 10000];
        let master = ObjectMessage::SetMaster { object, actor: 22 }.message()?;
        pending.submit(master.clone());
        let first = MonsterAICondition {
            object,
            hp: 0,
            allies: 1,
        };
        let second = MonsterAICondition {
            object: [0x211, 10001],
            hp: 2,
            allies: 2,
        };
        let packet = MonsterAICondition::messages(&[first, second])
            .next()
            .unwrap();
        for n in 0..packet.body.len() {
            assert!(MonsterAICondition::decode_body(&packet.body[..n]).is_err());
        }
        let mut invalid = packet.body.clone();
        invalid[5] = 3;
        assert!(MonsterAICondition::decode_body(&invalid).is_err());
        invalid = packet.body.clone();
        invalid.push(0);
        assert!(MonsterAICondition::decode_body(&invalid).is_err());
        let now = pending.outbound(packet).unwrap();
        assert_eq!(MonsterAICondition::decode_body(&now.body)?, [second]);
        pending.confirm(&master.body);
        assert_eq!(pending.ready[0], master);
        assert_eq!(
            MonsterAICondition::decode_body(&pending.ready[1].body)?,
            [first]
        );
        Ok(())
    }

    /// 模拟两次交接、同号不同域和拒绝后恢复。确认前禁止发布本机刚接管对象的动作与销毁。
    #[test]
    fn confirm_before_baseline() -> Result<()> {
        let mut q = Assignments::default();
        let object = [passive_network(0), 10000];
        let stale = ObjectMessage::SetMaster {
            object: [0x211, 10000],
            actor: 22,
        }
        .message()?;
        let give = ObjectMessage::SetMaster { object, actor: 22 }.message()?;
        let take = ObjectMessage::SetMaster { object, actor: 11 }.message()?;
        let end = ObjectMessage::Destroy(object).message()?;
        q.submit(stale);
        q.submit(give.clone());
        q.died(10000);
        q.submit(take.clone());
        assert!(q.outbound(end.clone()).is_none());
        assert!(
            q.outbound(ObjectMessage::Destroy([0xf001, 10000]).message()?)
                .is_some()
        );
        q.confirm(&give.body);
        q.confirm(&give.body);
        assert_eq!(q.ready, std::slice::from_ref(&give));
        q.confirm(&take.body);
        assert_eq!(q.ready, [give, take, end]);
        Ok(())
    }
}
