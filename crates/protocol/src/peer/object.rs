//! CNRDUdpModule::942550 的对象通知。传输层保留原类型及操作码，按完整对象身份选择运动基准。
use super::*;
use crate::nudp::PeerMessage;

/// 50FF2E → 942E5A，房主分配单个对象的控制角色。
pub const SET_MASTER: u16 = 6;
pub const DESTROY_OBJECT: u16 = 0x17;

impl PeerMessage {
    /// 17h 的双标识只有角色域可用于清除频道 APC 击杀归属。
    pub fn destroyed_apc(&self) -> Option<u16> {
        let [a, b, lo, hi] = *self.body.as_slice() else { return None };
        ((self.kind, self.opcode) == (2, DESTROY_OBJECT)
            && u16::from_le_bytes([a, b]) == super::APC_NETWORK)
            .then_some(u16::from_le_bytes([lo, hi]))
    }
}
/// 51FCD2 写入 MAP 对象网络号，第二字沿用未筛选的行序。
pub const MAP_OBJECT_NETWORK: u16 = 0x21;

/// 7A7E60 使用创建角色的原席位，成员退出不压缩其他人的网络域。
pub fn passive_network(seat: u8) -> u16 {
    0xf000 + u16::from(seat)
}

#[derive(Debug, PartialEq)]
pub enum ObjectMessage {
    Motion(MotionPacket),
    State(SetStatePacket),
    SetMaster { object: [u16; 2], actor: u16 },
    Hp(HpPacket),
    Mp(MpPacket),
    UseSkill(UseSkillPacket),
    Create(PassiveObjectPacket),
    Destroy([u16; 2]),
    Hit(HitPacket),
}

impl HpPacket {
    /// 4BE060 的生命请求在城镇、地下城和怪物同步中使用同一种正文。
    pub fn message(&self) -> PeerMessage {
        PeerMessage {
            kind: 1,
            opcode: SET_HP,
            body: self.encode_body(),
        }
    }
}
impl MpPacket {
    /// 4BEC30 的魔力变化由控制端发送，不通过技能消耗重新计算。
    pub fn message(&self) -> PeerMessage {
        PeerMessage {
            kind: 1,
            opcode: SET_MP,
            body: self.encode_body(),
        }
    }
}

impl ObjectMessage {
    /// 非战斗会话只开放这两个通知，角色和怪物仍由同一解码器读取。
    pub fn decode_resource(opcode: u16, body: &[u8]) -> Result<Option<Self>> {
        Ok(match opcode {
            SET_HP => Some(Self::Hp(HpPacket::decode_body(body)?)),
            SET_MP => Some(Self::Mp(MpPacket::decode_body(body)?)),
            _ => None,
        })
    }

    /// 51CC50 使用网络号及对象号。创建通知先查发起者，命中通知先查碰撞源。
    pub fn identity(&self) -> [u16; 2] {
        match self {
            Self::Motion(p) => p.object,
            Self::SetMaster { object, .. } => *object,
            Self::State(p) => [p.network_id, p.object_id],
            Self::Hp(p) => p.identity,
            Self::Mp(p) => p.identity,
            Self::UseSkill(p) => [p.network_id, p.object_id],
            Self::Create(p) => p.owner,
            Self::Destroy(id) => *id,
            Self::Hit(p) => p.attacker,
        }
    }

    /// 93FE8A 和 93FF00 之前的正文。类型二的本机消费由对象执行器处理，不经中继回送。
    pub fn message(&self) -> Result<PeerMessage> {
        let (kind, opcode, body) = match self {
            Self::Motion(p) => (1, MOTION, p.encode_body()),
            Self::State(p) => (2, SET_STATE, p.encode_body()?),
            Self::SetMaster {
                object: [network, id],
                actor,
            } => (
                2,
                SET_MASTER,
                [*network, *id, *actor]
                    .into_iter()
                    .flat_map(u16::to_le_bytes)
                    .collect(),
            ),
            Self::Hp(p) => return Ok(p.message()),
            Self::Mp(p) => return Ok(p.message()),
            Self::UseSkill(p) => (2, USE_SKILL, p.encode_body()),
            Self::Create(p) => (2, CREATE_PASSIVE_OBJECT, p.encode_body()?),
            Self::Destroy(id) => (
                2,
                DESTROY_OBJECT,
                id.iter().copied().flat_map(u16::to_le_bytes).collect(),
            ),
            Self::Hit(p) => (2, HIT, p.encode_body()),
        };
        Ok(PeerMessage { kind, opcode, body })
    }

    /// 0x946AF4 按操作码分派。只在房间、控制者与本对象基准都匹配时才解码运动增量。
    pub fn decode(
        message: &PeerMessage,
        room: [u8; 2],
        owner: [u16; 2],
        baseline: impl FnOnce([u16; 2]) -> Option<MotionPacket>,
    ) -> Result<Option<Self>> {
        let b = &message.body;
        let packet = match (message.kind, message.opcode) {
            (1, MOTION) => {
                let mut r = Reader::new(b);
                let object = [r.u16()?, r.u16()?];
                if [r.u16()?, r.u16()?] != owner || r.take(2)? != room {
                    return Ok(None);
                }
                let last = baseline(object)
                    .filter(|m| m.object == object && m.owner == owner && m.room == room);
                if !MotionPacket::ready_for(b, room, last.is_some())? {
                    return Ok(None);
                }
                Self::Motion(MotionPacket::decode_after(b, last.as_ref())?)
            }
            (2, SET_MASTER) => {
                let mut r = Reader::new(b);
                let object = [r.u16()?, r.u16()?];
                let actor = r.u16()?;
                r.finish()?;
                Self::SetMaster { object, actor }
            }
            (2, SET_STATE) => Self::State(SetStatePacket::decode_body(b)?),
            (1, _) => return Self::decode_resource(message.opcode, b),
            (2, USE_SKILL) => Self::UseSkill(UseSkillPacket::decode_body(b)?),
            (2, CREATE_PASSIVE_OBJECT) => Self::Create(PassiveObjectPacket::decode_body(b)?),
            (2, DESTROY_OBJECT) => {
                let mut reader = Reader::new(b);
                let id = [reader.u16()?, reader.u16()?];
                reader.finish()?;
                Self::Destroy(id)
            }
            (2, HIT) => Self::Hit(HitPacket::decode_body(b)?),
            _ => return Ok(None),
        };
        Ok(Some(packet))
    }
}

impl MotionPacket {
    /// 5228A0 的角色和怪物沿用同一运动格式。换所有者、换房或周期校正时发送完整正文。
    pub fn collect(self, previous: &mut Option<(Self, i32)>, now: i32, out: &mut Vec<PeerMessage>) {
        let (body, at) = match *previous {
            Some((last, at)) if self.matches(&last) && now.wrapping_sub(at) < 500 => {
                if self == last {
                    return;
                }
                (self.encode_after(&last), at)
            }
            _ => (self.encode_body(), now),
        };
        out.push(PeerMessage {
            kind: 1,
            opcode: MOTION,
            body,
        });
        *previous = Some((self, at));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 复用同一控制者的两个对象不能共用运动基准。旧房、换主、无基准的增量均须忽略。
    #[test]
    fn motion_ownership() -> Result<()> {
        let owner = [0x111, 11];
        let mut m = MotionPacket {
            object: [0x211, 10000],
            owner,
            room: [1, 2],
            position: [0.; 3],
            velocity: [0.; 3],
            acceleration: [0; 3],
            remaining: [0; 3],
            direction: 1,
        };
        let mut baseline = None;
        let mut out = vec![];
        m.collect(&mut baseline, 0, &mut out);
        let previous = m;
        m.collect(&mut baseline, 1, &mut out);
        m.position[0] = 40.;
        m.collect(&mut baseline, 2, &mut out);
        assert_eq!(out.len(), 2);
        let delta = &out[1];
        assert_eq!(
            ObjectMessage::decode(delta, m.room, owner, |_| Some(previous))?,
            Some(ObjectMessage::Motion(m))
        );
        for wrong in [
            None,
            Some(MotionPacket {
                object: owner,
                ..previous
            }),
            Some(MotionPacket {
                owner: [0x111, 21],
                ..previous
            }),
        ] {
            assert!(ObjectMessage::decode(delta, m.room, owner, |_| wrong)?.is_none());
        }
        assert!(ObjectMessage::decode(delta, [0; 2], owner, |_| Some(previous))?.is_none());
        assert!(ObjectMessage::decode(delta, m.room, [0x111, 12], |_| Some(previous))?.is_none());
        Ok(())
    }

    /// 455B50 连读三个短整数。最后一个值是角色对象号，不能填入队伍座位。
    #[test]
    fn master_packet() -> Result<()> {
        let packet = ObjectMessage::SetMaster {
            object: [0x211, 10000],
            actor: 0x1234,
        };
        let mut m = packet.message()?;
        assert_eq!(
            (m.kind, m.opcode, m.body.as_slice()),
            (2, 6, &[0x11, 2, 0x10, 0x27, 0x34, 0x12][..])
        );
        assert_eq!(
            ObjectMessage::decode(&m, [0; 2], [0; 2], |_| None)?,
            Some(packet)
        );
        m.body.pop();
        assert!(ObjectMessage::decode(&m, [0; 2], [0; 2], |_| None).is_err());
        m.body.extend([0, 0]);
        assert!(ObjectMessage::decode(&m, [0; 2], [0; 2], |_| None).is_err());
        Ok(())
    }

    /// 4A5E05、9459A1 的注销正文严格为两个小端字。
    #[test]
    fn remove_only_one_object() -> Result<()> {
        let p = ObjectMessage::Destroy([passive_network(2), 0x1234]);
        let mut m = p.message()?;
        assert_eq!(
            (m.kind, m.opcode, m.body.as_slice()),
            (2, 0x17, &[2, 0xf0, 0x34, 0x12][..])
        );
        assert_eq!(
            ObjectMessage::decode(&m, [0; 2], [0; 2], |_| None)?,
            Some(p)
        );
        m.body.push(0);
        assert!(ObjectMessage::decode(&m, [0; 2], [0; 2], |_| None).is_err());
        m.body.truncate(3);
        assert!(ObjectMessage::decode(&m, [0; 2], [0; 2], |_| None).is_err());
        Ok(())
    }
}
