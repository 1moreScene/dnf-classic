//! 本项目的显式注册和 Citris 频道登录。两者共用账号表，只有登录能授予会话。
use super::{Session, Shared, wire};
use super::{admission, tls};
use anyhow::{Result, ensure};
use pbkdf2::{
    Pbkdf2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
};
use crate::db::OptionalExtension;
use wire::account::{self, DENIED, INVALID, REGISTER};

/// 每次注册独立生成盐，继续使用已有数据库的 PHC 格式。
fn hash(password: &str) -> Result<String> {
    let salt = SaltString::encode_b64(&rand::random::<[u8; 16]>())
        .map_err(|e| anyhow::anyhow!("salt: {e}"))?;
    Ok(Pbkdf2
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| anyhow::anyhow!("password hash: {e}"))?
        .to_string())
}

impl Shared {
    /// 注册、登录从连接池独立借用连接，口令派生和账号 SQL 都不占用游戏状态锁。
    fn account_db<T>(&self, run: impl FnOnce(&crate::db::Connection) -> Result<T>) -> Result<T> {
        if let Some(pool) = &self.pool {
            return run(&crate::db::Connection::from_pool(pool.clone()));
        }
        let store = self
            .lane(crate::channel::OPEN[0])
            .store
            .lock()
            .map_err(|_| anyhow::anyhow!("store poisoned"))?;
        run(&store.database)
    }

    /// 唯一约束原子裁决并发注册；重复账号不覆盖原口令，也不分配角色或授权。
    fn register(&self, name: &str, password: &str) -> Result<Vec<u8>> {
        let encoded = hash(password)?;
        self.account_db(|db|db.execute(
                "INSERT INTO accounts(account_name,password) VALUES(?1,?2) ON CONFLICT(account_name) DO NOTHING",
                (name, encoded),
            ))?;
        // 新建和重名均完成同一派生与 INSERT，响应只表示请求已处理。
        Ok(vec![1])
    }

    /// 取出哈希后立即释放角色库锁，慢速口令校验不会阻塞其他玩家的城镇操作。
    fn authenticate(&self, name: &str, password: &str) -> Result<Option<u32>> {
        let row = self.account_db(|db| {
            db.query_row(
                "SELECT account_id,password FROM accounts WHERE account_name=?1",
                [name],
                |r| Ok((r.get::<_, u32>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()
        })?;
        let Some((id, encoded)) = row else {
            // 未知账号也执行相同成本的派生，拒绝结果不区分账号和口令。
            hash(password)?;
            return Ok(None);
        };
        let parsed =
            PasswordHash::new(&encoded).map_err(|e| anyhow::anyhow!("stored password: {e}"))?;
        Ok(Pbkdf2
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
            .then_some(id))
    }
}

impl Session {
    /// 频道握手后才能提交。注册、校验失败都保持未登录，拒绝已登录连接再次认证。
    pub(super) fn account_request(
        &mut self,
        stream: &mut tls::Channel,
        shared: &Shared,
        frame: wire::Frame,
    ) -> Result<()> {
        ensure!(
            self.handshake && self.account.is_none(),
            "invalid account state"
        );
        let credentials = account::read(&frame.body, frame.opcode == REGISTER);
        let peer = stream.sock.tcp.peer_addr()?;
        let permit = admission::attempt(
            &shared.limits,
            peer.ip(),
            credentials.as_ref().ok().map(|c| c.0),
        );
        let body = match credentials {
            _ if permit.is_none() => vec![0, DENIED],
            Err(_) => vec![0, INVALID],
            Ok((name, password)) if frame.opcode == REGISTER => shared.register(name, password)?,
            Ok((name, password)) => match shared.authenticate(name, password)? {
                None => vec![0, DENIED],
                Some(id) => {
                    let peers = &shared.peers[&self.channel];
                    let store = shared
                        .lobby
                        .lock()
                        .map_err(|_| anyhow::anyhow!("store poisoned"))?;
                    let kind = store
                        .script
                        .channel(crate::SERVER_GROUP, self.channel)?
                        .kind;
                    self.peer_lease = Some(peers.admit(id, self.ticket)?);
                    self.account = Some(id.into());
                    store
                        .connected
                        .lock()
                        .unwrap()
                        .insert(self.actor_id, self.channel);
                    peers.login_ok(shared.public_endpoint(stream)?.ip(), id, kind)
                }
            },
        };
        let limited = permit.is_none();
        drop(permit);
        // 不记录账号名、密码、票据和请求正文。重名与新建使用同一个结果。
        let action = if frame.opcode == REGISTER { "注册" } else { "登录" };
        let outcome = if limited {
            "限流"
        } else if body.first() == Some(&1) {
            "通过"
        } else {
            "拒绝"
        };
        server_info!("{action}请求{outcome} {peer} 频道 {}", self.channel);
        wire::write_server(
            stream,
            &wire::Frame {
                kind: 1,
                opcode: frame.opcode,
                body,
            },
        )?;
        ensure!(!limited, "account request limited");
        Ok(())
    }
}
