//! 角色库会话。MySQL 使用二进制预处理，一笔事务只占用一条物理连接。
use anyhow::{Context, ensure};
use mysql::{
    OptsBuilder, Pool, PoolConstraints, PoolOpts, PooledConn, Value,
    prelude::{FromValue, Queryable},
};
pub type Result<T> = anyhow::Result<T>;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    ops::Deref,
    path::Path,
    time::{Duration, Instant},
};

mod dialect;
#[cfg(test)]
#[path = "db/fixture_test.rs"]
mod fixture;
use dialect::Plan;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    host: String,
    port: u16,
    user: String,
    password: String,
    database: String,
    ca: Option<std::path::PathBuf>,
}

pub struct Connection {
    server: Server,
    active: Cell<bool>,
    events: RefCell<Vec<Event>>,
    mail: RefCell<BTreeMap<i64, i64>>,
    committed_premiums: RefCell<Vec<(i64, u8, i64)>>,
    premiums: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

struct Server {
    pool: Pool,
    socket: RefCell<Option<PooledConn>>,
    last: Cell<Instant>,
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    main: bool,
    failed: Cell<bool>,
}

// 调试连接与全源码预处理测试使用相同的临时表。发布服务端不编译 GM 命令或建表语句。
#[cfg(any(test, all(debug_assertions, not(feature = "packaged"))))]
const GM_UPGRADE_TABLE: &str = "CREATE TEMPORARY TABLE IF NOT EXISTS gm_upgrade(
    character_id BIGINT, amplify BIGINT, success BIGINT,
    PRIMARY KEY(character_id,amplify)) ENGINE=InnoDB";

enum Event {
    Mail(i64),
    Premium(i64, u8, i64),
}

impl Connection {
    /// 投递与续期通知随事务暂存，回滚时一并丢弃。
    fn new(server: Server) -> Self {
        Self {
            server,
            active: Cell::default(),
            events: RefCell::default(),
            mail: RefCell::default(),
            committed_premiums: RefCell::default(),
            premiums: Default::default(),
        }
    }

    /// 在已安装的项目库上启动。非回环连接必须验证服务器证书和主机名。
    pub fn mysql(path: &Path) -> Result<Self> {
        let raw = std::fs::read(path)
            .with_context(|| format!("读取 MySQL 配置 {} 失败", path.display()))?;
        let cfg: Config =
            serde_json::from_slice(&raw).map_err(|_| anyhow::anyhow!("MySQL 配置格式错误"))?;
        ensure!(
            !cfg.password.is_empty() && !cfg.database.is_empty(),
            "MySQL 账号或库未配置"
        );
        let local = cfg
            .host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
        ensure!(local || cfg.ca.is_some(), "跨主机连接必须指定 MySQL ca");
        let opts = OptsBuilder::default()
            .ip_or_hostname(Some(cfg.host))
            .tcp_port(cfg.port)
            .prefer_socket(false)
            .db_name(Some(cfg.database))
            .user(Some(cfg.user))
            .pass(Some(cfg.password))
            .ssl_opts(
                cfg.ca
                    .map(|ca| mysql::SslOpts::default().with_root_cert_path(Some(ca))),
            )
            .tcp_connect_timeout(Some(Duration::from_secs(5)))
            .read_timeout(Some(Duration::from_secs(10)))
            .write_timeout(Some(Duration::from_secs(10)))
            .additional_capabilities(mysql::consts::CapabilityFlags::CLIENT_FOUND_ROWS)
            .pool_opts(
                PoolOpts::default()
                    .with_reset_connection(false)
                    .with_constraints(PoolConstraints::new(0, 16).unwrap()),
            )
            .init(vec![
                "SET time_zone='+00:00',SESSION innodb_lock_wait_timeout=5",
                "SET NAMES utf8mb4 COLLATE utf8mb4_0900_bin",
            ]);
        let db = Self::build(Pool::new(opts)?, true);
        ensure!(
            db.query_row("SELECT version FROM schema_version", [], |r| r
                .get::<_, i64>(0))?
                == 3,
            "不支持的存档版本"
        );
        Ok(db)
    }

    /// 认证和独立副本可复用连接池，事务、预处理缓存及投递事件分别持有。
    pub fn from_pool(pool: Pool) -> Self {
        Self::build(pool, false)
    }

    /// 只有常驻主会话会执行调试 GM 指令，房间和登录连接不创建临时表。
    fn build(pool: Pool, _main: bool) -> Self {
        Self::new(Server {
            pool,
            socket: RefCell::default(),
            last: Cell::new(Instant::now()),
            #[cfg(all(debug_assertions, not(feature = "packaged")))]
            main: _main,
            failed: Cell::default(),
        })
    }

    /// 各频道独立持有会话及调试临时表；契约版本覆盖同一账号的跨频道续期。
    pub fn channel(&self) -> Self {
        let mut channel = Self::build(self.pool(), true);
        channel.premiums = self.premiums.clone();
        channel
    }
    /// 等待公会或账号的业务锁前归还空闲会话，事务中禁止归还。
    pub(crate) fn release(&self) {
        assert!(!self.active.get());
        if let Some(mut connection) = self.server.socket.borrow_mut().take()
            && self.server.failed.replace(false)
        {
            connection.reset_connection(true);
        }
    }

    /// 复制同一连接池的句柄，避免为每个房间重复建池。
    pub fn pool(&self) -> Pool {
        self.server.pool.clone()
    }

    /// 房间独立持有事务，复用跨频道的契约版本。
    pub fn for_room(&self) -> Self {
        let mut worker = Self::from_pool(self.pool());
        worker.premiums = self.premiums.clone();
        worker
    }

    /// 执行服务端固定的事务控制语句，业务数据只能通过参数绑定传入。
    pub fn execute_batch(&self, sql: &str) -> Result<()> {
        self.server.run(self.active.get(), |c| c.query_drop(sql))
    }

    /// 只取本连接上一次插入的自增主键。
    pub fn last_insert_id(&self) -> i64 {
        self.server
            .socket
            .borrow()
            .as_ref()
            .unwrap()
            .last_insert_id() as i64
    }
    /// 预处理语句按实际连接缓存，动态构造的 SQL 在调用结束前拥有自己的文本。
    pub fn prepare(&self, sql: &str) -> Result<Statement<'_>> {
        Ok(Statement {
            db: self,
            sql: sql.into(),
        })
    }
    /// 统一复用驱动的语句缓存。
    pub fn prepare_cached(&self, sql: &str) -> Result<Statement<'_>> {
        self.prepare(sql)
    }
    /// 常规写入保留所有错误，同一条预处理语句也可供允许重复登记的入口使用。
    pub fn execute(&self, sql: &str, params: impl Bind) -> Result<usize> {
        self.execute_write(sql, params, false)
    }

    /// 已有唯一键时返回零。不能用 INSERT IGNORE 吞掉外键、字段越界或其他约束错误。
    pub fn insert_if_absent(&self, sql: &str, params: impl Bind) -> Result<usize> {
        self.execute_write(sql, params, true)
    }

    /// 重复键策略属于本次调用，与连接池及预处理缓存无关。
    fn execute_write(&self, sql: &str, params: impl Bind, duplicate_ok: bool) -> Result<usize> {
        let plan = self.server.plan(sql)?;
        let args = plan.args(params.bind())?;
        self.server
            .run(self.active.get(), |c| {
                match c.exec_drop(plan.sql.as_str(), args) {
                    Err(mysql::Error::MySqlError(e)) if e.code == 1062 && duplicate_ok => {
                        Ok(0)
                    }
                    Err(e) => Err(e),
                    Ok(()) => Ok(if plan.upsert {
                        c.affected_rows().min(1)
                    } else {
                        c.affected_rows()
                    } as usize),
                }
            })
            .with_context(|| format!("MySQL 写入失败 {}", plan.sql))
    }

    /// 取出结果后释放物理游标，允许处理各行时在同一事务执行后续命令。
    fn rows(&self, sql: &str, params: impl Bind) -> Result<Rows> {
        let plan = self.server.plan(sql)?;
        let args = plan.args(params.bind())?;
        let rows: Vec<mysql::Row> = self
            .server
            .run(self.active.get(), |c| c.exec(plan.sql.as_str(), args))
            .with_context(|| format!("MySQL 查询失败 {}", plan.sql))?;
        Ok(Rows {
            rows: rows.into_iter().map(Row).collect(),
            index: 0,
        })
    }
    /// 空结果与 SQL 执行失败分开处理。
    pub fn query_row<T>(
        &self,
        sql: &str,
        params: impl Bind,
        f: impl FnOnce(&Row) -> Result<T>,
    ) -> Result<T> {
        f(self.rows(sql, params)?.next()?.ok_or(NoRow)?)
    }
    /// InnoDB 的普通读取可能仍使用本事务先前的快照。对待更新的记录加锁，读取最新提交值。
    pub fn query_row_for_update<T>(
        &self,
        sql: &str,
        params: impl Bind,
        f: impl FnOnce(&Row) -> Result<T>,
    ) -> Result<T> {
        ensure!(self.active.get(), "加锁读取必须在事务内");
        self.query_row(&format!("{sql} FOR UPDATE"), params, f)
    }
    /// 条件扣减后在同一次事务中读取最终余额，不允许事务外先写后查。
    pub fn update_value<T>(
        &self,
        sql: &str,
        params: impl Bind,
        read: &str,
        id: i64,
        f: impl FnOnce(&Row) -> Result<T>,
    ) -> Result<T> {
        ensure!(self.active.get(), "余额更新必须在事务内");
        if self.execute(sql, params)? == 0 {
            return Err(NoRow.into());
        }
        self.query_row_for_update(read, [id], f)
    }
    /// 显式写入入口和只读入口共享事务生命周期。
    pub fn transaction(&mut self) -> Result<Transaction<'_>> {
        self.unchecked_transaction()
    }

    /// 开始角色事务，禁止隐式嵌套提交。InnoDB 在写入时获取行锁。
    pub fn unchecked_transaction(&self) -> Result<Transaction<'_>> {
        ensure!(!self.active.get(), "重复开启角色事务");
        self.execute_batch("BEGIN")?;
        self.committed_premiums.borrow_mut().clear();
        self.active.set(true);
        Ok(Transaction {
            db: self,
            done: false,
            save: None,
        })
    }
    /// 在投递本身的事务中登记收件人。
    pub fn posted(&self, id: i64) {
        self.events.borrow_mut().push(Event::Mail(id));
    }
    /// 记录发放者即将通知的确切截止时间，外层提交成功后才对外可见。
    pub fn premium_changed(&self, id: i64, kind: u8, end: i64) {
        self.events.borrow_mut().push(Event::Premium(id, kind, end));
    }
    /// 只交付本会话刚提交的契约，其他频道提交的变更仍由契约版本触发同步。
    pub fn take_premium_changes(&self) -> Vec<(i64, u8, i64)> {
        self.committed_premiums.take()
    }
    /// 只统计已提交的变动。
    pub fn premium_version(&self) -> u64 {
        self.premiums.load(std::sync::atomic::Ordering::Acquire)
    }
    /// 同一批邮件只向同一收件人推一次未读数量。
    pub fn take_mail(&self) -> BTreeMap<i64, i64> {
        self.mail.take()
    }
}

impl Drop for Server {
    /// 不把健康状态未知的会话交给下一笔事务。
    fn drop(&mut self) {
        if self.failed.get()
            && let Some(c) = self.socket.get_mut().as_mut()
        {
            c.reset_connection(true);
        }
    }
}

impl Server {
    /// 连接异常后整笔事务失败，禁止换连接重放。空闲断线仅在下一笔业务前恢复。
    fn run<T>(
        &self,
        active: bool,
        f: impl FnOnce(&mut PooledConn) -> mysql::Result<T>,
    ) -> Result<T> {
        let mut socket = self.socket.borrow_mut();
        if self.failed.get() {
            ensure!(!active, "MySQL 事务连接已失效");
            if let Some(mut connection) = socket.take() {
                connection.reset_connection(true);
            }
            self.failed.set(false);
        }
        if !active
            && self.last.get().elapsed() > Duration::from_secs(30)
            && socket.as_mut().is_some_and(|c| c.as_mut().ping().is_err())
        {
            if let Some(mut connection) = socket.take() {
                connection.reset_connection(true);
            }
        }
        if socket.is_none() {
            ensure!(!active, "MySQL 事务连接已断开");
            *socket = Some(self.pool.try_get_conn(Duration::from_secs(5))?);
            #[cfg(all(debug_assertions, not(feature = "packaged")))]
            if self.main {
                socket.as_mut().unwrap().query_drop(GM_UPGRADE_TABLE)?;
            }
        }
        self.last.set(Instant::now());
        let begin = Instant::now();
        let result = f(socket.as_mut().unwrap());
        crate::metrics::sample("sql", begin);
        if let Err(error) = &result
            && !matches!(error, mysql::Error::MySqlError(_))
        {
            self.failed.set(true);
        }
        Ok(result?)
    }
    /// 固定语句只编排一次参数顺序，查询值从不拼入语句。
    fn plan(&self, sql: &str) -> Result<Plan> {
        thread_local! {static PLANS:RefCell<BTreeMap<String,Plan>>=const{RefCell::new(BTreeMap::new())};}
        PLANS.with_borrow_mut(|plans| {
            if let Some(p) = plans.get(sql) {
                return Ok(p.clone());
            }
            let p = Plan::compile(sql)?;
            if plans.len() < 512 {
                plans.insert(sql.to_owned(), p.clone());
            }
            Ok(p)
        })
    }
}

pub struct Transaction<'a> {
    db: &'a Connection,
    done: bool,
    save: Option<usize>,
}
impl Deref for Transaction<'_> {
    type Target = Connection;
    /// 事务内所有调用都使用开启事务的连接。
    fn deref(&self) -> &Connection {
        self.db
    }
}
impl Transaction<'_> {
    /// 任务补发保存点同时记住尚未发布的事件长度。
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    pub fn savepoint(&mut self) -> Result<Transaction<'_>> {
        ensure!(self.save.is_none(), "不支持重复保存点");
        self.execute_batch("SAVEPOINT dnf_grant")?;
        Ok(Transaction {
            db: self.db,
            done: false,
            save: Some(self.events.borrow().len()),
        })
    }
    /// 只有外层提交成功才发布暂存事件。
    pub fn commit(mut self) -> Result<()> {
        if self.save.is_some() {
            self.execute_batch("RELEASE SAVEPOINT dnf_grant")?;
        } else {
            let start = Instant::now();
            self.execute_batch("COMMIT")?;
            crate::metrics::sample("commit", start);
            self.active.set(false);
            for event in self.events.take() {
                match event {
                    Event::Mail(id) => *self.mail.borrow_mut().entry(id).or_default() += 1,
                    Event::Premium(id, kind, end) => {
                        self.committed_premiums.borrow_mut().push((id, kind, end));
                        self.premiums
                            .fetch_add(1, std::sync::atomic::Ordering::Release);
                    }
                }
            }
        }
        self.done = true;
        Ok(())
    }
    /// 撤销未提交写入及相应通知。
    fn undo(&self) -> Result<()> {
        if let Some(n) = self.save {
            self.events.borrow_mut().truncate(n);
            self.execute_batch("ROLLBACK TO SAVEPOINT dnf_grant")?;
            self.execute_batch("RELEASE SAVEPOINT dnf_grant")
        } else {
            self.events.borrow_mut().clear();
            let result = self.execute_batch("ROLLBACK");
            if result.is_err() {
                self.server.failed.set(true);
            }
            self.active.set(false);
            result
        }
    }
    /// 确认事务已撤销后才允许向客户端返回拒绝。
    pub fn rollback(mut self) -> Result<()> {
        self.done = true;
        self.undo()
    }
}
impl Drop for Transaction<'_> {
    /// 提前返回或校验失败时回滚，绝不提交部分发放。
    fn drop(&mut self) {
        if !self.done
            && let Err(error) = self.undo()
        {
            server_error!("角色事务回滚失败 {error:#}");
        }
    }
}

pub struct Statement<'a> {
    db: &'a Connection,
    sql: String,
}
impl Statement<'_> {
    /// 执行已缓存写语句。
    pub fn execute(&mut self, p: impl Bind) -> Result<usize> {
        self.db.execute(&self.sql, p)
    }
    /// 读取可逐行处理的结果。
    pub fn query(&mut self, p: impl Bind) -> Result<Rows> {
        self.db.rows(&self.sql, p)
    }
    /// 仅判断是否有匹配行。
    pub fn exists(&mut self, p: impl Bind) -> Result<bool> {
        Ok(self.query(p)?.next()?.is_some())
    }
    /// 读取首行并应用业务字段映射。
    pub fn query_row<T>(&mut self, p: impl Bind, f: impl FnOnce(&Row) -> Result<T>) -> Result<T> {
        self.db.query_row(&self.sql, p, f)
    }
    /// 映射结果时保留每行的转换错误。
    pub fn query_map<T>(
        &mut self,
        p: impl Bind,
        mut f: impl FnMut(&Row) -> Result<T>,
    ) -> Result<std::vec::IntoIter<Result<T>>> {
        Ok(self
            .query(p)?
            .rows
            .iter()
            .map(&mut f)
            .collect::<Vec<_>>()
            .into_iter())
    }
}
pub struct Rows {
    rows: Vec<Row>,
    index: usize,
}
impl Rows {
    /// 保留逐行读取接口。
    pub fn next(&mut self) -> Result<Option<&Row>> {
        let r = self.rows.get(self.index);
        self.index += 1;
        Ok(r)
    }
}
pub struct Row(mysql::Row);
impl Row {
    /// 使用 MySQL 驱动的严格数值范围、文本及二进制转换。
    pub fn get<I: TryInto<usize>, T: FromValue>(&self, index: I) -> Result<T> {
        let i = index.try_into().map_err(|_| anyhow::anyhow!("列号越界"))?;
        self.0.get_opt(i).context("缺少字段")?.map_err(|_| {
            anyhow::anyhow!("MySQL 第 {i} 列无法读取为 {}", std::any::type_name::<T>())
        })
    }
}

#[derive(Debug)]
struct NoRow;

impl std::fmt::Display for NoRow {
    /// 区分未命中与驱动报错，供必需行查询向调用方解释。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("没有匹配的记录")
    }
}

impl std::error::Error for NoRow {}

pub trait OptionalExtension<T> {
    /// 只把空结果转为 None，保留连接及解码错误。
    fn optional(self) -> Result<Option<T>>;
}
impl<T> OptionalExtension<T> for Result<T> {
    /// 匹配明确的空行错误。
    fn optional(self) -> Result<Option<T>> {
        match self {
            Err(e) if e.is::<NoRow>() => Ok(None),
            v => v.map(Some),
        }
    }
}

/// 混合参数按出现顺序绑定，借用字段以免移走调用方仍在使用的值。
macro_rules! params {
    ($($v:expr),+ $(,)?) => { vec![$(mysql::prelude::ToValue::to_value(&$v)),+] };
}
pub(crate) use params;

pub trait Bind {
    /// 收集类型化参数，保留 NULL 和二进制内容。
    fn bind(self) -> Vec<Value>;
}

impl Bind for [(); 0] {
    /// 无参数查询。
    fn bind(self) -> Vec<Value> {
        vec![]
    }
}

macro_rules! arrays {($($n:literal),*)=>{$(
    impl<T:Into<Value>> Bind for [T;$n]{
        /// 定长同类型参数。
        fn bind(self)->Vec<Value>{self.into_iter().map(Into::into).collect()}
    }
)*}}
arrays!(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12);

impl<A: Into<Value>, B: Into<Value>> Bind for (A, B) {
    /// 双参数绑定。
    fn bind(self) -> Vec<Value> {
        vec![self.0.into(), self.1.into()]
    }
}

impl<T: Into<Value>> Bind for Vec<T> {
    /// 可变长度或混合类型的参数。
    fn bind(self) -> Vec<Value> {
        self.into_iter().map(Into::into).collect()
    }
}

#[cfg(test)]
include!("db_test.rs");

#[cfg(test)]
#[path = "db/mysql_types_test.rs"]
mod mysql_types_test;
