//! 489890 / 415DFD。永久增长道具在成功回复扣减，城镇药剂另由通知 14 校准。
use super::*;
use anyhow::Context;
use crate::avatar::Cell;
pub const INCREASE_STATUS: u16 = 32;

/// INCREASE_STATUS 和 USE_BOOSTER_ITEM 只传主背包槽号，允许补零到一个传输块。
pub fn main_slot(body: &[u8]) -> Result<u16> {
    ensure!(matches!(body.len(), 2 | 16), "invalid slot request size");
    let mut reader = Reader::new(body);
    let slot = reader.u16()?;
    reader.padding()?;
    Ok(slot)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum IncreaseEffect {
    SkillPoints = 0,
    Experience = 1,
    MaxHp = 2,
    MaxMp = 3,
    Strength = 4,
    Vitality = 5,
    Intelligence = 6,
    Spirit = 7,
    MoveSpeed = 8,
    AllResistance = 9,
    SkillReset = 10,
    Fatigue = 11,
    EventCoin = 13,
    RevivalCoin = 21,
    CeraVoucher = 255,
}

impl TryFrom<u8> for IncreaseEffect {
    type Error = anyhow::Error;

    /// 命令 32 和永久道具使用记录共用原效果编号。
    fn try_from(value: u8) -> Result<Self> {
        use IncreaseEffect::*;
        Ok(match value {
            0 => SkillPoints,
            1 => Experience,
            2 => MaxHp,
            3 => MaxMp,
            4 => Strength,
            5 => Vitality,
            6 => Intelligence,
            7 => Spirit,
            8 => MoveSpeed,
            9 => AllResistance,
            10 => SkillReset,
            11 => Fatigue,
            13 => EventCoin,
            21 => RevivalCoin,
            255 => CeraVoucher,
            _ => anyhow::bail!("unexpected effect"),
        })
    }
}

impl IncreaseEffect {
    /// 416330..41655E 的字段顺序与 USERINFO1 一致。先校验整组，再写回四个属性抗性。
    pub fn add_to_stats(
        self,
        stats: &mut crate::player::CharacterStats,
        amount: u32,
    ) -> Result<()> {
        let mut next = stats.clone();
        ensure!(
            self.restore_stones(&mut next, u64::from(amount))?,
            "permanent attribute overflow"
        );
        *stats = next;
        Ok(())
    }

    /// 从 CHR 重建属性时保留已消费记录，按各字段上限写回。返回值表示能否完整容纳增量。
    /// 新消费由 add_to_stats 在副本上核验，任一抗性超限都不能扣除道具或部分生效。
    pub fn restore_stones(
        self,
        stats: &mut crate::player::CharacterStats,
        amount: u64,
    ) -> Result<bool> {
        use IncreaseEffect::*;
        match self {
            MaxHp | MaxMp | MoveSpeed => {
                let (offset, limit) = match self {
                    MaxHp => (0, u32::MAX),
                    MaxMp => (4, u32::MAX),
                    _ => (0x42, u32::from(u16::MAX)),
                };
                let current = stats.u32(offset)?;
                let room = limit.checked_sub(current).context("invalid base attribute")?;
                let gained = amount.min(u64::from(room)) as u32;
                stats.raw[offset..offset + 4].copy_from_slice(&(current + gained).to_le_bytes());
                Ok(u64::from(gained) == amount)
            }
            Strength | Vitality | Intelligence | Spirit | AllResistance => {
                let offsets: &[usize] = match self {
                    Strength => &[8],
                    Vitality => &[10],
                    Intelligence => &[12],
                    Spirit => &[14],
                    _ => &[16, 18, 20, 22],
                };
                let mut fits = true;
                for &offset in offsets {
                    let current = stats.i16(offset)?;
                    let room = u64::from(i16::MAX.abs_diff(current));
                    let gained = amount.min(room);
                    fits &= gained == amount;
                    let value = current.saturating_add_unsigned(gained as u16);
                    stats.raw[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
                }
                Ok(fits)
            }
            _ => anyhow::bail!("not a permanent attribute"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct IncreaseStatus {
    pub source: Cell,
    pub effect: IncreaseEffect,
    pub gained: u32,
}

impl IncreaseStatus {
    /// 415E24..415E44 读取槽号、效果、实际增加量和附加值。
    pub fn body(self) -> Vec<u8> {
        let mut body = vec![1];
        body.extend(self.source.slot.to_le_bytes());
        body.push(self.effect as u8);
        body.extend(self.gained.to_le_bytes());
        body.extend(0u16.to_le_bytes());
        body
    }

    /// 从回显槽恢复物品编号，保留效果以区分后续的经验、疲劳和账号余额通知。
    pub fn parse(body: &[u8], inventory: &CNRDInventory) -> Result<Self> {
        let mut r = Reader::new(body);
        ensure!(r.u8()? == 1, "not an increase status success");
        let slot = r.u16()?;
        let effect = IncreaseEffect::try_from(r.u8()?)?;
        let gained = r.u32()?;
        ensure!(r.u16()? == 0, "unexpected extra reward");
        r.finish()?;
        let item = inventory
            .item(0, slot)
            .ok_or_else(|| anyhow::anyhow!("missing source"))?;
        Ok(Self {
            source: Cell { slot, id: item.id },
            effect,
            gained,
        })
    }

    /// 415F82 与 416640 直接更新当前角色。经验、疲劳和点券由各自的后续通知同步。
    pub fn install_growth(self, data: &mut crate::player::PlayerData) -> Result<()> {
        match self.effect {
            IncreaseEffect::SkillPoints => {
                let info = data
                    .skill_info
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("missing skill info"))?;
                info.sp = info
                    .sp
                    .checked_add(self.gained.try_into()?)
                    .ok_or_else(|| anyhow::anyhow!("SP overflow"))?;
                if let Some(progress) = &mut data.progress {
                    progress.skill_points = info.sp;
                }
            }
            IncreaseEffect::SkillReset | IncreaseEffect::RevivalCoin | IncreaseEffect::EventCoin
            | IncreaseEffect::Experience | IncreaseEffect::CeraVoucher | IncreaseEffect::Fatigue => {
                ()
            }
            effect => {
                let details = data
                    .details
                    .iter_mut()
                    .find(|d| Some(d.actor_id) == data.actor_id)
                    .ok_or_else(|| anyhow::anyhow!("missing character details"))?;
                effect.add_to_stats(&mut details.stats, self.gained)?;
            }
        }
        Ok(())
    }

    /// 415EBF 按回复槽减一，数量为零时释放原槽。连接、窗口和频道使用同一规则。
    pub fn consume(self, inventory: &mut CNRDInventory) -> Result<()> {
        let bag = inventory
            .spaces
            .get_mut(&0)
            .ok_or_else(|| anyhow::anyhow!("missing main bag"))?;
        let item = bag
            .get_mut(&self.source.slot)
            .ok_or_else(|| anyhow::anyhow!("missing source"))?;
        ensure!(
            item.id == self.source.id && item.additional > 0,
            "stale source"
        );
        item.additional -= 1;
        if item.additional == 0 {
            bag.remove(&self.source.slot);
        }
        Ok(())
    }
}

impl crate::Client {
    /// 强化之灵药在 47 回包后依次收到余量、冷却和效果，不触发第二次扣料。
    pub fn use_upgrade_potion(&mut self, source: Cell, mask: u16) -> Result<()> {
        let cost = Material { slot: source.slot, id: source.id, amount: 1 };
        if self.use_stackable(source.slot, source.id, &[cost], mask)? {
            for op in [COOLTIME_ITEM_INFO, EFFECT_ITEM_INFO] {
                self.wait_matching(0, op, |frame| {
                    Ok(cooltime_item_info(&frame.body)?.iter().any(|(id, _)| *id == source.id))
                })?;
            }
        }
        Ok(())
    }

    /// 类型 23 先请求 47，频道已结算疲劳并保留原槽，随后与类型 11 共用命令 32。
    pub fn increase_status(&mut self, source: Cell, town_potion_mask: Option<u16>) -> Result<()> {
        if self
            .player_data
            .inventory
            .first_stack(source.id)
            .map(|i| i.slot)
            != Some(source.slot)
        {
            return Ok(());
        }
        if let Some(mask) = town_potion_mask {
            if !self.use_stackable(source.slot, source.id, &[], mask)? {
                return Ok(());
            }
            self.wait(0, crate::town::FATIGUE)?;
        }
        self.send(INCREASE_STATUS, &source.slot.to_le_bytes())?;
        let frame = self.wait(1, INCREASE_STATUS)?;
        if matches!(frame.body.as_slice(), [0, _]) {
            return Ok(());
        }
        let result = IncreaseStatus::parse(&frame.body, &self.player_data.inventory)?;
        ensure!(result.source == source, "unexpected increase status source");
        result.consume(&mut self.player_data.inventory)?;
        result.install_growth(&mut self.player_data)?;
        self.notifications.push_back(frame);
        match result.effect {
            IncreaseEffect::SkillReset => {
                self.wait(0, crate::skill::SKILL_INFO)?;
            }
            IncreaseEffect::RevivalCoin | IncreaseEffect::EventCoin => {
                self.wait_matching(0, UPDATE_ITEM_LIST, |f| {
                    let list = ItemList::parse(&f.body, false)?;
                    Ok(list.space == 0 && list.items.iter().any(|v| v.slot == 1 && v.id == 1))
                })?;
            }
            IncreaseEffect::Experience => {
                self.wait(0, PROGRESS)?;
                self.wait(0, crate::quest::ACCEPTABLE_QUEST_LIST)?;
            }
            IncreaseEffect::Fatigue if town_potion_mask.is_none() => {
                self.wait(0, crate::town::FATIGUE)?;
            }
            IncreaseEffect::CeraVoucher | IncreaseEffect::Fatigue => {
                self.wait_matching(0, UPDATE_ITEM_LIST, |f| {
                    let list = ItemList::parse(&f.body, false)?;
                    Ok(list.space == 0 && list.items.iter().any(|v| v.slot == source.slot))
                })?;
                if result.effect == IncreaseEffect::CeraVoucher {
                    self.wait(0, crate::cash_shop::CERA)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::CharacterStats;

    /// 四抗逐栏封顶，跨负数时保留有效增量。新石必须四栏全部可用才生效。
    #[test]
    fn stone_resistance_bounds() -> Result<()> {
        let mut stats = CharacterStats::new(vec![0; 83])?;
        stats.raw[16..18].copy_from_slice(&i16::MIN.to_le_bytes());
        stats.raw[18..20].copy_from_slice(&(i16::MAX - 1).to_le_bytes());
        let before = stats.clone();
        let effect = IncreaseEffect::AllResistance;
        assert!(effect.add_to_stats(&mut stats, 2).is_err());
        assert_eq!(stats, before);
        effect.add_to_stats(&mut stats, 1)?;
        assert_eq!(stats.i16(18)?, i16::MAX);
        assert!(!effect.restore_stones(&mut stats, 32768)?);
        assert_eq!(stats.i16(16)?, 1);
        for offset in [18, 20, 22] {
            assert_eq!(stats.i16(offset)?, i16::MAX);
        }
        Ok(())
    }

    /// 从数据库恢复的合计值可能比单件增量宽，不能提前缩窄或溢出回绕。
    #[test]
    fn stone_scalar_bounds() -> Result<()> {
        use IncreaseEffect::*;
        let mut stats = CharacterStats::new(vec![0; 83])?;
        for (effect, offset, limit) in [
            (MaxHp, 0, u32::MAX),
            (MaxMp, 4, u32::MAX),
            (MoveSpeed, 0x42, u32::from(u16::MAX)),
        ] {
            assert!(!effect.restore_stones(&mut stats, u64::MAX)?);
            assert_eq!(stats.u32(offset)?, limit);
            assert!(effect.add_to_stats(&mut stats, 1).is_err());
        }
        for (effect, offset) in [(Strength, 8), (Vitality, 10), (Intelligence, 12), (Spirit, 14)] {
            assert!(!effect.restore_stones(&mut stats, u64::MAX)?);
            assert_eq!(stats.i16(offset)?, i16::MAX);
            assert!(effect.add_to_stats(&mut stats, 1).is_err());
        }
        Ok(())
    }
}
