//! Citris DungeonAndTowerPackets 与 42A941、42AD85、42AF24 的三段通知。
use super::*;
pub const DEATHTOWER_RANKING: u16 = 156;
pub const DEATHTOWER_REWARD: u16 = 157;
pub const DEATHTOWER_EPLP: u16 = 158;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TowerRecord {
    pub members: [(String, u8, u8); 4],
    pub floor: u16,
    pub milliseconds: u32,
    pub rank: u32,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TowerRanking {
    pub milliseconds: u32,
    pub floor: u32,
    pub new_best: bool,
    pub rank: u32,
    pub best: Option<TowerRecord>,
    pub top: [TowerRecord; 5],
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TowerRewards {
    pub experience: u32,
    pub seats: [Vec<(u32, u32)>; 4],
}
impl TowerRecord {
    /// 42AB1F 和 42AC87 即使空席也读取名字长度、职业和成长类型。
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let mut v = Self::default();
        for m in &mut v.members {
            *m = (r.string(30)?, r.u8()?, r.u8()?);
        }
        v.floor = r.u16()?;
        v.milliseconds = r.u32()?;
        v.rank = r.u32()?;
        Ok(v)
    }
    /// 参考服 AppendTowerRecord 在第一席写入本人，其余空席仍占六字节。
    fn append(&self, b: &mut Vec<u8>) -> Result<()> {
        for (name, job, grow) in &self.members {
            let raw = if name.is_empty() {
                vec![]
            } else {
                crate::name_bytes(name)?
            };
            crate::put_string(b, &raw);
            b.extend([*job, *grow]);
        }
        b.extend(self.floor.to_le_bytes());
        b.extend(self.milliseconds.to_le_bytes());
        b.extend(self.rank.to_le_bytes());
        Ok(())
    }
}
impl TowerRanking {
    /// 42A9B4 至 42AD4F，当前层是四字节，个人纪录可选，榜单固定五项。
    pub fn parse(b: &[u8]) -> Result<Self> {
        let mut r = Reader::new(b);
        let mut v = Self {
            milliseconds: r.u32()?,
            floor: r.u32()?,
            new_best: r.u8()? != 0,
            rank: r.u32()?,
            ..Default::default()
        };
        if r.u8()? != 0 {
            v.best = Some(TowerRecord::read(&mut r)?);
        }
        for slot in &mut v.top {
            *slot = TowerRecord::read(&mut r)?;
        }
        r.finish()?;
        Ok(v)
    }
    /// 当前排名单独发送，不用前五名数组的下标替代。
    pub fn body(&self) -> Result<Vec<u8>> {
        let mut b = self.milliseconds.to_le_bytes().to_vec();
        b.extend(self.floor.to_le_bytes());
        b.push(self.new_best.into());
        b.extend(self.rank.to_le_bytes());
        b.push(self.best.is_some().into());
        for record in self.best.iter().chain(&self.top) {
            record.append(&mut b)?;
        }
        Ok(b)
    }
}
impl TowerRewards {
    /// 42ADAB 至 42AEC1。每席独立张数，零号为金币，FFFFFFFF 为空牌。
    pub fn parse(b: &[u8]) -> Result<Self> {
        let mut r = Reader::new(b);
        let mut v = Self {
            experience: r.u32()?,
            ..Default::default()
        };
        for seat in &mut v.seats {
            let n = r.u8()?;
            ensure!(n <= 10, "too many tower cards");
            for _ in 0..n {
                seat.push((r.u32()?, r.u32()?));
            }
        }
        r.finish()?;
        Ok(v)
    }
    /// 组队时所有人看到相同四席，仅经验取本人的结算值。
    pub fn body(&self) -> Result<Vec<u8>> {
        let mut b = self.experience.to_le_bytes().to_vec();
        for seat in &self.seats {
            ensure!(seat.len() <= 10, "too many tower cards");
            b.push(seat.len() as u8);
            for &(id, info) in seat {
                b.extend(id.to_le_bytes());
                b.extend(info.to_le_bytes());
            }
        }
        Ok(b)
    }
}

/// 校验有无个人纪录、空席、跨席翻牌、截断和超限。
#[test]
fn tower_settlement_fields() -> Result<()> {
    let mut v = TowerRanking {
        floor: 45,
        rank: 7,
        ..Default::default()
    };
    assert_eq!(v.body()?.len(), 14 + 5 * 34);
    let mut record = TowerRecord {
        floor: 45,
        milliseconds: 11234,
        rank: 7,
        ..Default::default()
    };
    record.members[0] = ("冒险家".to_owned(), 2, 3);
    v.best = Some(record);
    v.top[1] = v.best.clone().unwrap();
    let mut b = v.body()?;
    assert_eq!(TowerRanking::parse(&b)?, v);
    b.pop();
    assert!(TowerRanking::parse(&b).is_err());
    let mut cards = TowerRewards::default();
    cards.seats[2] = vec![(0, 123), (u32::MAX, 0), (39399, 5)];
    let mut b = cards.body()?;
    assert_eq!(TowerRewards::parse(&b)?, cards);
    b[6] = 11;
    assert!(TowerRewards::parse(&b).is_err());
    Ok(())
}
