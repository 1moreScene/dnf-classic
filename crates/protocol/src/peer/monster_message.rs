//! 943215 → 虚接口 5EC → 501AA0。派生怪物通知保留控制角色和原子命令，不能用运动包代替。
use super::*;

pub const MONSTER_MESSAGE: u16 = 0x1d;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonsterMessagePacket {
    pub object: [u16; 2],
    pub controller: u16,
    pub command: u16,
    pub arguments: Vec<i32>,
}

impl MonsterMessagePacket {
    /// 837A70、81BE29…81BE38 使用一次 DWORD 写入种子。0Eh 同长度正文暂存为两个 WORD，交由派生类解释。
    pub fn with_seed(object: [u16; 2], controller: u16, command: u16, seed: u32) -> Result<Self> {
        let arguments = match command {
            0x0e => vec![(seed & 0xffff) as i32, (seed >> 16) as i32],
            0x0f => vec![seed as i32],
            _ => anyhow::bail!("invalid seed command"),
        };
        Ok(Self {object, controller, command, arguments})
    }

    /// 838090、81D958 的一次 DWORD 读取不把高位误作来源对象号。
    pub fn seed(&self) -> Option<u32> {
        match (self.command, &self.arguments[..]) {
            (0x0e, [lo, hi]) => Some(u32::from(u16::try_from(*lo).ok()?) | (u32::from(u16::try_from(*hi).ok()?) << 16)),
            (0x0f, [value]) => Some(*value as u32),
            _ => None,
        }
    }
    /// 506B4F 的 0Bh 正文是攻击归属的两个 WORD。6C31C0 的 0Eh 正文为四个 WORD；810DF0/811E80 的 11h/0Fh 为两个 DWORD。
    pub fn message(&self) -> Result<crate::nudp::PeerMessage> {
        let (count, words) = if self.command == 2 {
            let n = u16::try_from(
                *self
                    .arguments
                    .first()
                    .ok_or_else(|| anyhow::anyhow!("missing golem count"))?,
            )?;
            (3 + 2 * usize::from(n), true)
        } else {
            Self::layout(self.command, self.arguments.len())?
        };
        ensure!(
            self.arguments.len() == count,
            "invalid monster message argument count"
        );
        let mut body = Vec::with_capacity(8 + self.arguments.len() * 4);
        for value in [
            self.object[0],
            self.object[1],
            self.controller,
            self.command,
        ] {
            body.extend(value.to_le_bytes());
        }
        for (i, value) in self.arguments.iter().enumerate() {
            if words && !(self.command == 2 && i == 2) {
                body.extend(u16::try_from(*value)?.to_le_bytes());
            } else {
                body.extend(value.to_le_bytes());
            }
        }
        Ok(crate::nudp::PeerMessage {
            kind: 2,
            opcode: MONSTER_MESSAGE,
            body,
        })
    }

    /// 子命令决定原读取接口宽度，不能因两种正文同为八字节而交换对象标识与坐标。
    fn layout(command: u16, word_count: usize) -> Result<(usize, bool)> {
        Ok(match command {
            0x0b | 0x14 => (2, true),
            0x0f if word_count==0 => (0,false),
            0x0f if word_count==1 => (1,false),
            // 80F952 的天之驱逐者在 0Eh 后立即发送，不附加目标。
            0x0e if word_count == 0 => (0, false),
            // 7B15D2 的同族通知和 6C31C0 的亚德炎指令复用 0Eh，后者额外带一对标识。
            0x0e if word_count == 1 => (1, true), // 8082C7 只写分身 UID。
            0x0e if word_count == 2 => (2, true),
            0x0e => (4, true),
            0x0f | 0x11 => (2, false),
            // 81BE12…81BE3B 的 10h 在公共头后不写额外字段。
            // 800920 对 12h 也只写控制者与命令，不附带目标或物件参数。
            0x10 | 0x12 | 0x13 => (0, false),
            _ => anyhow::bail!("unsupported monster message"),
        })
    }

    /// 501AA0 先读控制角色，再读子命令；派生的 80A720、80DEA0 消费两个 DWORD。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let mut p = Self {
            object: [r.u16()?, r.u16()?],
            controller: r.u16()?,
            command: r.u16()?,
            arguments: vec![],
        };
        let (count, words) = if p.command == 2 {
            // 7F9FD0 的石巨人强化只有持续时间是 DWORD，随后是完整的双 WORD 身份表。
            let n = r.u16()?;
            p.arguments
                .extend([i32::from(n), i32::from(r.u16()?), r.u32()? as i32]);
            (2 * usize::from(n), true)
        } else {
            // 81D761 的 0Fh 写一项 DWORD，驱逐者的同号命令写两项。
            let unit = if p.command == 0x0f { 4 } else { 2 };
            Self::layout(p.command, (body.len() - 8) / unit)?
        };
        for _ in 0..count {
            p.arguments.push(if words {
                i32::from(r.u16()?)
            } else {
                r.u32()? as i32
            });
        }
        r.finish()?;
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 不同宽度、负坐标和残包均按原正文验证，避免把 DWORD 目标标识截成 WORD。
    #[test]
    fn monster_message_words() -> Result<()> {
        for (command, arguments) in [
            (2, vec![2, 50, 5000, 0x211, 11, 0x211, 12]),
            (0x0b, vec![0x211, 0xffff]),
            (0x11, vec![-123, 456]),
            (0x0f, vec![0x111, 22]),
            (0x0f, vec![]),
            (0x14, vec![0xfffe, 0x111]),
            (0x10, vec![]),
            (0x12, vec![]),
            (0x13, vec![]),
            (0x0e, vec![]),
            (0x0e, vec![0x8123]),
            (0x0e, vec![0x111, 0xFFFF]),
            (0x0e, vec![0x211, 0xFFFF, 0x21, 0xFEFE]),
        ] {
            let p = MonsterMessagePacket {
                object: [0x211, 1],
                controller: 11,
                command,
                arguments,
            };
            let message = p.message()?;
            assert_eq!(MonsterMessagePacket::decode_body(&message.body)?, p);
            assert!(
                MonsterMessagePacket::decode_body(&message.body[..message.body.len() - 1]).is_err()
            );
        }
        for arguments in [vec![0, 0, 0, -1], vec![0, 0, 0, 65536], vec![0; 3]] {
            assert!(
                MonsterMessagePacket {
                    object: [0x211, 1],
                    controller: 11,
                    command: 0x0e,
                    arguments
                }
                .message()
                .is_err()
            );
        }
        Ok(())
    }
}
