//! 参考服 AccountHandlers 按登录账号保存两段数据。命令没有独立应答。
use super::Store;
use anyhow::{Result, ensure};
use dnf_protocol::{Reader, options::*};
use crate::db::{OptionalExtension, params};

impl Store {
    /// 分别恢复游戏设置及键盘设置，旧账号或只保存过一页时补上另一页的默认值。
    pub(super) fn options(&self, account: i64) -> Result<GameOptions> {
        let record = self
            .database
            .query_row(
                "SELECT settings,keys FROM game_options WHERE account_id=?1",
                [account],
                |row| {
                    Ok((
                        row.get::<_, Option<Vec<u8>>>(0)?,
                        row.get::<_, Option<Vec<u8>>>(1)?,
                    ))
                },
            )
            .optional()?
            .unwrap_or_default();
        Ok(GameOptions {
            game: record
                .0
                .as_deref()
                .map(GameSettings::decode)
                .transpose()?
                .unwrap_or_default(),
            keys: record
                .1
                .as_deref()
                .map(KeyMap::decode)
                .transpose()?
                .unwrap_or_default(),
        })
    }

    /// 校验原始长度、实际值和对齐字节后只更新当前一列，避免两个客户端相互覆盖另一页。
    pub(super) fn save_options(
        &self,
        account: i64,
        opcode: u16,
        mut reader: Reader<'_>,
    ) -> Result<()> {
        let game = opcode == SAVE_GAME_OPTION_1;
        let size = if game { GAME_BYTES } else { KEY_BYTES };
        ensure!(reader.u32()? as usize == size, "invalid game option length");
        let bytes = reader.take(size)?;
        reader.padding()?;
        let statement = if game {
            GameSettings::decode(bytes)?;
            "INSERT INTO game_options(account_id,settings) VALUES(?1,?2)
             ON CONFLICT(account_id) DO UPDATE SET settings=excluded.settings"
        } else {
            KeyMap::decode(bytes)?;
            "INSERT INTO game_options(account_id,keys) VALUES(?1,?2)
             ON CONFLICT(account_id) DO UPDATE SET keys=excluded.keys"
        };
        self.database.execute(statement, params![account, bytes])?;
        Ok(())
    }
}
