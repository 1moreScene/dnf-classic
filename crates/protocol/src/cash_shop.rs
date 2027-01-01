//! A82AC4、A891D7 发起商城结算。商品选择与价格表分离，线上不接收客户端报价。
use crate::{Client, Reader, name_bytes, put_string};
use anyhow::{Result, ensure};
pub const BUY_CERASHOP_ITEM: u16 = 67;
pub const CITRIS_CASH_BUTTON_PROBE: u16 = 68;
pub const CERA: u16 = 53;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CashSelection {
    pub goods: u32,
    pub payment: u8,
    pub option: u8,
    pub period: u8,
    pub item_options: Vec<(u32, u8)>,
    pub choices: Vec<(u32, u16, u16)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Purchase {
    pub recipient: Option<String>,
    pub selections: Vec<CashSelection>,
}

impl CashSelection {
    /// 普通商品无可选属性和期限，两列均为 FF。复活倒计时专用期限为零。
    pub fn normal(goods: u32) -> Self {
        Self {
            goods,
            payment: 0,
            option: u8::MAX,
            period: u8::MAX,
            item_options: vec![],
            choices: vec![],
        }
    }
}

impl Purchase {
    /// A891D7..A89251 只选一件倒计时复活币，不带收件人和购物车附选表。
    pub fn countdown_coin(goods: u32) -> Self {
        Self {
            recipient: None,
            selections: vec![CashSelection {
                period: 0,
                ..CashSelection::normal(goods)
            }],
        }
    }

    /// 直接买币只允许本人、单件、默认支付、无选项和零期限。实际货号由频道核对目录。
    pub fn countdown_goods(&self) -> Option<u32> {
        let [row] = self.selections.as_slice() else {
            return None;
        };
        (self.recipient.is_none()
            && row.payment == 0 && row.option == u8::MAX && row.period == 0
            && row.item_options.is_empty() && row.choices.is_empty())
            .then_some(row.goods)
    }

    /// CashShopRules.ReadCashPurchases 和 ReadCashGiftPurchases 共用每件商品的八字节头和附选表。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        // CitrisCompat.AdaptCitrisCashPurchaseCommand 的原版单件布局没有内部 payment 字节。
        if body.starts_with(&[0, 1, u8::MAX, 0]) {
            r.take(4)?;
            let goods = r.u32()?;
            ensure!(goods != 0, "invalid countdown product");
            r.padding()?;
            return Ok(Self::countdown_coin(goods));
        }
        let mode = r.u8()?;
        ensure!(mode <= 1, "unknown purchase mode");
        let recipient = if mode == 1 {
            let name = r.gbk_string(30)?;
            ensure!(
                !name.is_empty() && !name.contains('\0'),
                "missing recipient"
            );
            Some(name)
        } else {
            None
        };
        let n = r.u8()?;
        ensure!((1..=36).contains(&n), "invalid cart size");
        let mut selections = Vec::new();
        for _ in 0..n {
            let payment = r.u8()?;
            let option = r.u8()?;
            let period = r.u8()?;
            let goods = r.u32()?;
            ensure!(payment <= 1 && goods != 0, "invalid product");
            let mut row = CashSelection {
                goods,
                payment,
                option,
                period,
                ..CashSelection::normal(goods)
            };
            if !(mode == 0 && n == 1 && body.len() == 9) {
                let options = r.u8()?;
                ensure!(options <= 35, "too many options");
                for _ in 0..options {
                    let id = r.u32()?;
                    ensure!(
                        id != 0 && !row.item_options.iter().any(|x| x.0 == id),
                        "repeated item"
                    );
                    row.item_options.push((id, r.u8()?));
                }
                let choices = r.u8()?;
                ensure!(choices <= 35, "too many choices");
                for _ in 0..choices {
                    let pair = (r.u32()?, r.u16()?);
                    ensure!(
                        pair.0 != 0 && !row.choices.iter().any(|x| (x.0, x.1) == pair),
                        "repeated choice"
                    );
                    row.choices.push((pair.0, pair.1, r.u16()?));
                }
            }
            selections.push(row);
        }
        r.padding()?;
        Ok(Self {
            recipient,
            selections,
        })
    }
    /// A82AC4 先写模式与购物车数量，赠送模式额外写收件人名称。
    pub fn body(&self) -> Result<Vec<u8>> {
        if let Some(goods) = self.countdown_goods() {
            ensure!(goods != 0, "invalid countdown product");
            let mut b = vec![0, 1, u8::MAX, 0];
            b.extend(goods.to_le_bytes());
            return Ok(b);
        }
        let mut b = vec![self.recipient.is_some() as u8];
        if let Some(name) = &self.recipient {
            put_string(&mut b, &name_bytes(name)?);
        }
        b.push(self.selections.len().try_into()?);
        for s in &self.selections {
            b.extend([s.payment, s.option, s.period]);
            b.extend(s.goods.to_le_bytes());
            b.push(s.item_options.len().try_into()?);
            for (id, opt) in &s.item_options {
                b.extend(id.to_le_bytes());
                b.push(*opt);
            }
            b.push(s.choices.len().try_into()?);
            for (id, group, index) in &s.choices {
                b.extend(id.to_le_bytes());
                b.extend(group.to_le_bytes());
                b.extend(index.to_le_bytes());
            }
        }
        ensure!(Self::parse(&b)? == *self, "invalid cart");
        Ok(b)
    }
}

/// 4190CC 和 CashPurchaseReply 使用逐件应答，序号从一开始。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurchaseReply {
    pub error: Option<u8>,
    pub gift: bool,
    pub category: u32,
    pub goods: u32,
    pub ordinal: u32,
    pub total: u32,
    pub rewards: Vec<(u32, u32)>,
}
impl PurchaseReply {
    /// 礼包明细仅在成功应答中出现。
    pub fn body(&self) -> Result<Vec<u8>> {
        let mut b = vec![self.error.is_none() as u8];
        b.extend(self.error);
        b.push(self.gift as u8);
        for n in [
            self.category,
            self.goods,
            self.ordinal,
            self.total,
            u32::MAX,
        ] {
            b.extend(n.to_le_bytes());
        }
        if self.error.is_none() {
            b.extend(u16::try_from(self.rewards.len())?.to_le_bytes());
            for (id, count) in &self.rewards {
                b.extend(id.to_le_bytes());
                b.extend(count.to_le_bytes());
            }
            // 419244..41928F 对最后一行再读赠品号与数量，未发赠品时以 -1、0 结束。
            if self.ordinal == self.total {
                b.extend(u32::MAX.to_le_bytes());
                b.extend(0u32.to_le_bytes());
            }
        }
        Ok(b)
    }
    /// 419107..419143 按顺序核对模式、五个整数及完整奖励表。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let success = r.u8()?;
        ensure!(success <= 1, "invalid purchase status");
        let error = if success == 0 { Some(r.u8()?) } else { None };
        let mode = r.u8()?;
        let (category, goods, ordinal, total) = (r.u32()?, r.u32()?, r.u32()?, r.u32()?);
        ensure!(
            mode <= 1 && ordinal > 0 && ordinal <= total && total <= 36 && r.u32()? == u32::MAX,
            "invalid purchase header"
        );
        let mut rewards = vec![];
        if success == 1 {
            for _ in 0..r.u16()? {
                rewards.push((r.u32()?, r.u32()?));
            }
            if ordinal == total && r.finish().is_err() {
                ensure!(r.u32()? == u32::MAX && r.u32()? == 0, "unexpected purchase bonus");
            }
        }
        r.finish()?;
        Ok(Self {
            error,
            gift: mode == 1,
            category,
            goods,
            ordinal,
            total,
            rewards,
        })
    }
}

impl Client {
    /// 购买与赠送逐件完成，扣款和物品变更由同一连接的通知 53、14、66 同步。
    pub fn buy_cash_items(&mut self, request: &Purchase) -> Result<Vec<PurchaseReply>> {
        self.send(BUY_CERASHOP_ITEM, &request.body()?)?;
        let mut out = vec![];
        for (i, row) in request.selections.iter().enumerate() {
            let reply = PurchaseReply::parse(&self.wait(1, BUY_CERASHOP_ITEM)?.body)?;
            ensure!(
                reply.gift == request.recipient.is_some()
                    && reply.ordinal as usize == i + 1
                    && reply.total as usize == request.selections.len()
                    && reply.goods == row.goods,
                "wrong purchase reply"
            );
            out.push(reply);
        }
        Ok(out)
    }
}
