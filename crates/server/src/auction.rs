//! 拍卖行的资格、查询、托管和结算。数据库事务按挂单串行，离线收件人由邮箱处理。
use crate::{
    Frame, Session, Store, avatar,
    db::{Connection, OptionalExtension, Transaction, params},
    mail, premium,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{auction::*, inventory::Item};
use std::time::Duration;

mod browse;
mod escrow;

/// 角色删除须排除当前卖家与最高出价者。已结清的历史随卖方删除。
pub(super) fn pending(tx: &Connection, id: i64) -> Result<bool> {
    tx.prepare_cached(
        "SELECT 1 FROM auction_escrow WHERE closed=0 AND (seller=?1 OR bidder=?1) LIMIT 1",
    )?
    .exists([id])
}

/// 423310 读取服务开关。频道在首次进城时发送一次。
pub(super) fn notice() -> Frame {
    crate::town_presence::notification(AUCTION_SERVICE_STATE, vec![1])
}

/// ServerCore.MaintenanceLoop 每秒检查一次，同一服务器的全部频道只启动一份。
pub(super) fn start(worker: Store) -> Result<()> {
    // 启动时先验证托管表，避免在未升级的正式库向用户宣告服务开启。
    worker
        .database
        .prepare("SELECT id,deadline,revision,settlement FROM auction_escrow LIMIT 1")?
        .exists([])
        .context("请先应用 crates/server/auction_upgrade.sql")?;
    worker
        .database
        .prepare("SELECT mail_id,expires_at FROM auction_mail LIMIT 1")?
        .exists([])
        .context("请先应用 crates/server/auction_upgrade.sql")?;
    // 先处理一批上次停服期间到期的挂单，进城未读数可直接包含这些邮件。
    escrow::expire(&worker)?;
    worker.database.release();
    std::thread::Builder::new()
        .name("auction".into())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(1));
                if let Err(error) = escrow::expire(&worker) {
                    server_error!("拍卖行到期结算失败，下轮重试 {error:#}");
                }
                worker.database.release();
            }
        })?;
    Ok(())
}

impl Session {
    /// 只接受已进城且持有当前角色租约的会话。每个请求仅提交一次，失败时丢弃预览通知。
    pub(super) fn auction(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        before: &mut Vec<Frame>,
    ) -> Result<Frame> {
        let opcode = reply_opcode(frame.opcode);
        let mut response = Frame {
            kind: 1,
            opcode,
            body: vec![0, 151],
        };
        let (Some(id), Some(data), Ok(req)) = (
            self.commerce_owner(store),
            &self.loading_data,
            Request::parse(frame.opcode, &frame.body),
        ) else {
            return Ok(response);
        };
        let now = avatar::now()?;
        let mut updates = vec![];
        let result = match &req {
            Request::Average(item, level) if *item != 0 && *level <= 31 => {
                Ok(Reply::Average(store.auction_average(*item, *level)?))
            }
            Request::Average(..) => Err(151),
            Request::Search(_) | Request::Mine | Request::Bids => {
                store.browse_auction(id, &req, now)?
            }
            _ => {
                let Some(balance) = data.inventory.currency(0) else {
                    return Ok(response);
                };
                let tx = store
                    .database
                    .unchecked_transaction()?;
                let mut notices = escrow::Notices::default();
                let outcome = match req {
                    Request::Register(reg) => store.register_auction(
                        &tx,
                        id,
                        &reg,
                        &data.inventory,
                        balance,
                        now,
                        &mut updates,
                    )?,
                    Request::Cancel(key) => escrow::cancel(&tx, id, key, now, &mut notices)?,
                    Request::Bid(key, amount) => {
                        escrow::bid(&tx, id, key, amount, balance, now, &mut notices)?
                    }
                    _ => unreachable!(),
                };
                match outcome {
                    Err(code) => Err(code),
                    Ok(cost) => {
                        if cost > 0 {
                            let Some(gold) = balance.checked_sub(cost) else {
                                response.body = vec![0, 145];
                                return Ok(response);
                            };
                            if tx.execute("UPDATE character_progress SET gold=?2 WHERE character_id=?1 AND gold=?3",params![id,gold,balance])?!=1 {
                                response.body=vec![0,145];return Ok(response);
                            }
                            updates.push(crate::cash_shop::currency(0, gold)?);
                        }
                        if !updates.is_empty() {
                            let mut preview = data.clone();
                            for f in &updates {
                                preview.receive(f.opcode, &f.body)?;
                            }
                        }
                        notices.commit(tx, store)?;
                        Ok(Reply::Done)
                    }
                }
            }
        };
        match result {
            Ok(reply) => {
                if !updates.is_empty() {
                    self.install_grant(store, id, &updates)?;
                    before.extend(updates);
                }
                response.body = reply.body(opcode)?;
            }
            Err(code) => response.body = vec![0, code],
        }
        Ok(response)
    }
}
