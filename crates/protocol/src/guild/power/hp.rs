//! B013C0 只提交本人 HP 百分比，435FE4 按通知中的 ActorId 更新对应角色。
use super::PowerWar;
use crate::Reader;
use anyhow::{Result, ensure};

pub const CHANGE_HP: u16 = 159;
pub const CHANGE_HP_NOTICE: u16 = 148;

/// 百分比向下取整。零可能表示尚有不足 1% 的 HP，阵亡另由命令 157 确认。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeHp {
    pub actor: u16,
    pub percent: u32,
}

impl ChangeHp {
    /// 两个方向都以四字节整数表示百分比，拒绝超过满血的值。
    fn checked(percent: u32) -> Result<u32> {
        ensure!(percent <= 100, "突袭 HP 百分比越界");
        Ok(percent)
    }

    /// B01431..B01450 发命令 159，角色由连接确定。
    pub fn report_body(percent: u32) -> Result<Vec<u8>> {
        Ok(Self::checked(percent)?.to_le_bytes().to_vec())
    }

    /// 命令的定长字段后只允许传输层对齐填充。
    pub fn parse_report(body: &[u8]) -> Result<u32> {
        let mut r = Reader::new(body);
        let percent = Self::checked(r.u32()?)?;
        r.padding()?;
        Ok(percent)
    }

    /// 435FEB、435FF7 依次读取角色号及 HP，通知不附带场次或存档编号。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let change = Self {
            actor: r.u16()?,
            percent: Self::checked(r.u32()?)?,
        };
        r.finish()?;
        Ok(change)
    }

    /// 通知 148 使用当前频道的在线角色号。
    pub fn body(self) -> Result<Vec<u8>> {
        let mut body = self.actor.to_le_bytes().to_vec();
        body.extend(Self::checked(self.percent)?.to_le_bytes());
        Ok(body)
    }
}

impl PowerWar {
    /// 424D9A 重收身份时保留原值，首次参战及 435A96 复活时使用 100。
    pub fn hp_percent(&self, actor: u16) -> u32 {
        self.assault_hp.get(&actor).copied().unwrap_or(100)
    }

    /// 仅缓存非满血值。重复通知不重绘，被判罚者离开后仍可看到其他参战者的资料。
    pub fn set_hp_percent(&mut self, actor: u16, percent: u32) -> bool {
        if percent > 100 || self.hp_percent(actor) == percent {
            return false;
        }
        if percent == 100 {
            self.assault_hp.remove(&actor);
        } else {
            self.assault_hp.insert(actor, percent);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guild::power::Notice;

    /// 两个方向的长度、字节序、上下界和命令对齐分别检查。
    #[test]
    fn assault_hp_frames() -> Result<()> {
        assert_eq!((CHANGE_HP, CHANGE_HP_NOTICE), (159, 148));
        for percent in 0..=100 {
            let value = ChangeHp {
                actor: 0x2410,
                percent,
            };
            let raw = value.body()?;
            assert_eq!(raw, [0x10, 0x24, percent as u8, 0, 0, 0]);
            assert_eq!(ChangeHp::parse(&raw)?, value);
            for i in 0..6 {
                assert!(ChangeHp::parse(&raw[..i]).is_err());
            }
            let mut command = ChangeHp::report_body(percent)?;
            assert_eq!(command, raw[2..]);
            assert_eq!(ChangeHp::parse_report(&command)?, percent);
            command.resize(16, 0);
            assert_eq!(ChangeHp::parse_report(&command)?, percent);
            command[12] = 1;
            assert!(ChangeHp::parse_report(&command).is_err());
        }
        for len in [0, 3, 5, 6, 15, 17] {
            assert!(ChangeHp::parse_report(&vec![0; len]).is_err());
        }
        assert!(ChangeHp::parse(&[0; 7]).is_err());
        assert!(ChangeHp::parse(&[1, 0, 101, 0, 0, 0]).is_err());
        assert!(ChangeHp::parse_report(&u32::MAX.to_le_bytes()).is_err());
        assert!(ChangeHp::report_body(101).is_err());
        Ok(())
    }

    /// 同一场次分角色记录，死亡、被判罚及换场不能混淆。
    #[test]
    fn assault_hp_lifetime() {
        let mut war = PowerWar::default();
        war.apply(Notice::Start);
        assert_eq!(war.hp_percent(7), 100);
        assert!(war.set_hp_percent(7, 63));
        assert!(!war.set_hp_percent(7, 63));
        assert!(!war.set_hp_percent(7, 101));
        assert!(war.set_hp_percent(8, 0));
        assert_eq!(war.hp_percent(8), 0);
        war.apply(Notice::Banned);
        assert_eq!(war.hp_percent(7), 63);
        assert!(war.set_hp_percent(8, 100));
        assert_eq!(war.hp_percent(8), 100);
        war.apply(Notice::End {
            side: 1,
            actors: vec![],
        });
        assert_eq!(war.hp_percent(7), 100);
        war.set_hp_percent(7, 1);
        war.apply(Notice::Start);
        assert_eq!(war.hp_percent(7), 100);
    }
}
