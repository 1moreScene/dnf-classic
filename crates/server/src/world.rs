//! 跨频道只共享连接目录、角色独占租约和通知地址。目录锁内不访问存档，不写网络。
use crate::{Frame, Session, Shared, Store, channel, guild, town_presence::Outbox};
use anyhow::{Context, Result, anyhow};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Condvar, Mutex, MutexGuard, Weak},
};

pub(crate) struct Lane {
    pub store: Mutex<Store>,
    pub done: Condvar,
}

#[derive(Default)]
pub(crate) struct World {
    actors: Mutex<(u16, BTreeSet<u16>)>,
    pub leases: Leases,
    routes: Mutex<BTreeMap<i64, Route>>,
    pub invites: Mutex<BTreeMap<i64, guild::Invitation>>,
    pub accounts: Keys,
    pub guilds: Keys,
}

#[derive(Default)]
pub(crate) struct Keys(Mutex<BTreeMap<i64, Weak<Mutex<()>>>>);
impl Keys {
    /// 锁表只保留正在运行或等待的账号和公会，等待业务锁前释放索引。
    pub fn key(&self, id: i64) -> Arc<Mutex<()>> {
        let mut keys = self.0.lock().unwrap();
        keys.retain(|_, key| key.strong_count() > 0);
        if let Some(key) = keys.get(&id).and_then(Weak::upgrade) {
            return key;
        }
        let key = Arc::new(Mutex::new(()));
        keys.insert(id, Arc::downgrade(&key));
        key
    }
}

#[derive(Default, Clone)]
pub(crate) struct Leases(Arc<Mutex<BTreeSet<i64>>>);
impl Leases {
    /// 所有频道使用同一份租约，选角、删除按账号互斥。
    pub fn contains(&self, id: &i64) -> bool {
        self.0.lock().unwrap().contains(id)
    }
    /// 在成功生成全部角色数据后占用。
    pub fn insert(&self, id: i64) -> bool {
        self.0.lock().unwrap().insert(id)
    }
    /// 先撤销当前路由，再释放角色。
    pub fn remove(&self, id: &i64) {
        self.0.lock().unwrap().remove(id);
    }
}

struct Route {
    actor: u16,
    channel: u8,
    name: String,
    queue: Outbox,
}

impl World {
    /// 对照 TownPresence.Acquire，保留 10000 起的动态对象编号区间。
    pub fn acquire(&self) -> Result<u16> {
        let mut actors = self.actors.lock().unwrap();
        for _ in 1..10000 {
            let actor = actors.0 % 9999 + 1;
            actors.0 = actor;
            if actors.1.insert(actor) {
                return Ok(actor);
            }
        }
        anyhow::bail!("channel actor identifiers exhausted")
    }

    /// 连接释放在角色清理之后，频道切换不改变 ActorId。
    pub fn release(&self, actor: u16) {
        self.actors.lock().unwrap().1.remove(&actor);
    }

    /// 用选角期间独占的队列投递。重登后的角色拥有新队列。
    pub fn register(&self, s: &Session) -> Result<()> {
        let row = s.selected.as_ref().context("未选角")?;
        let queue = s.outbox.as_ref().context("缺少角色队列")?.clone();
        self.routes.lock().unwrap().insert(
            row.id,
            Route {
                actor: s.actor_id,
                channel: s.channel,
                name: row.character.name.clone(),
                queue,
            },
        );
        Ok(())
    }

    /// 离线使尚未处理的双向邀请失效。
    pub fn leave(&self, id: i64) {
        self.routes.lock().unwrap().remove(&id);
        self.invites
            .lock()
            .unwrap()
            .retain(|k, v| *k != id && v.source != id);
        self.leases.remove(&id);
    }

    /// 只返回通知地址，绝不在持有目录锁时获取其他频道的状态锁。
    pub fn recipient(&self, id: i64) -> Option<(u16, u8, Outbox)> {
        self.routes
            .lock()
            .unwrap()
            .get(&id)
            .map(|r| (r.actor, r.channel, r.queue.clone()))
    }

    /// 控制台先解析到具体频道，再由频道重新核验目标。
    pub fn locate(&self, name: &str) -> Result<u8> {
        self.routes
            .lock()
            .unwrap()
            .values()
            .find(|r| r.name == name)
            .map(|r| r.channel)
            .context("角色不在线")
    }
}

impl Shared {
    /// 旧 SQLite 回归仍使用一条本地连接；MySQL 每个开放频道有独立状态和等待队列。
    pub(crate) fn lane(&self, number: u8) -> &Lane {
        &self.lanes[&if self.pool.is_some() {
            number
        } else {
            channel::OPEN[0]
        }]
    }

    /// 频道之间共享只读脚本、全服序号和租约，各自持有在线名册、街道、店铺及房间。
    pub(crate) fn lanes(store: Store) -> Result<BTreeMap<u8, Lane>> {
        let mut lanes = BTreeMap::new();
        if store.database.pool().is_some() {
            for number in channel::OPEN.into_iter().skip(1) {
                let mut local = store.worker(store.database.channel()?, Default::default());
                local.parties.share_ids(&store.parties);
                lanes.insert(
                    number,
                    Lane {
                        store: Mutex::new(local),
                        done: Condvar::new(),
                    },
                );
            }
        }
        lanes.insert(
            channel::OPEN[0],
            Lane {
                store: Mutex::new(store),
                done: Condvar::new(),
            },
        );
        Ok(lanes)
    }

    /// 只锁定目标频道；同一队或决斗房的提交未归还时，等待者释放频道锁。
    pub(crate) fn actor_store(&self, channel: u8, actor: u16) -> Result<MutexGuard<'_, Store>> {
        let mut store = self.claim(channel, actor)?;
        store.parties.apply_patches(actor)?;
        Ok(store)
    }

    /// 断线清理也要等待所有本席事务结束。收件箱解析异常不能阻止回收角色和对象编号。
    pub(crate) fn claim(&self, channel: u8, actor: u16) -> Result<MutexGuard<'_, Store>> {
        let start = std::time::Instant::now();
        let lane = self.lane(channel);
        let store = lane.store.lock().map_err(|_| anyhow!("channel poisoned"))?;
        let store = lane
            .done
            .wait_while(store, |s| {
                s.busy.contains(&actor)
                    || (!s.busy.is_empty() && s.parties.duel_busy(actor, &s.busy))
                    || s.parties.find(actor).is_some_and(|p| {
                        p.members
                            .into_iter()
                            .flatten()
                            .any(|id| s.busy.contains(&id))
                    })
            })
            .map_err(|_| anyhow!("channel poisoned"))?;
        crate::metrics::sample("wait", start);
        Ok(store)
    }
}

impl Store {
    /// 短暂复制会话需要的只读规则，业务 SQL 及事务完全由临时连接处理。
    pub(crate) fn detached(&self) -> Result<Self> {
        Ok(self.worker(self.database.for_room()?, Default::default()))
    }

    /// 只按当前角色租约发送已提交的消息。
    pub(crate) fn notify_character(&self, id: i64, frame: &Frame) {
        if let Some((_, _, out)) = self.world.recipient(id) {
            out.queue(frame);
        }
    }
}

impl Session {
    /// 取出本次命令实际参与的席位。SQL 和报文生成期间不占用频道锁，失败时也唤醒等待者。
    pub(crate) fn outside<'a, T>(
        &mut self,
        shared: &'a Shared,
        mut store: MutexGuard<'a, Store>,
        actors: &[u16],
        mut worker: Store,
        metric: &'static str,
        work: impl FnOnce(&mut Self, &mut Store) -> Result<T>,
    ) -> Result<(MutexGuard<'a, Store>, crate::party::PartyRegistry, T)> {
        let lane = shared.lane(self.channel);
        anyhow::ensure!(
            actors.iter().all(|id| !store.busy.contains(id)),
            "席位正在处理"
        );
        store.busy.extend(actors);
        drop(store);
        let begin = std::time::Instant::now();
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(self, &mut worker)));
        crate::metrics::sample(metric, begin);
        let mail = worker.database.take_mail();
        drop(worker.database);
        let mut store = lane.store.lock().map_err(|_| anyhow!("channel poisoned"))?;
        for id in actors {
            store.busy.remove(id);
        }
        lane.done.notify_all();
        for (id, n) in mail {
            store.notify_character(id, &crate::mail::notice(n));
        }
        match result {
            Ok(r) => Ok((store, worker.parties, r?)),
            Err(panic) => {
                drop(store);
                std::panic::resume_unwind(panic)
            }
        }
    }

    /// 先冻结发起者，按公会编号串行化成员权限和扣费。尚未建会时使用角色自己的负编号。
    pub(crate) fn guild_event<'a, T>(
        &mut self,
        shared: &'a Shared,
        mut store: MutexGuard<'a, Store>,
        f: &Frame,
        before_reply: &mut Vec<Frame>,
        work: impl FnOnce(&mut Self, &mut Store) -> Result<T>,
    ) -> Result<(MutexGuard<'a, Store>, T)> {
        let Some(id) = self.item_owner(&store).filter(|_| shared.pool.is_some()) else {
            let result = work(self, &mut store)?;
            return Ok((store, result));
        };
        let worker = store.detached()?;
        let actor = self.actor_id;
        let (mut store, _, result) =
            self.outside(shared, store, &[actor], worker, "guild", |session, db| {
                // 回复邀请必须以实际取出的邀请决定公会，避免离线撤销与新邀请之间的竞态。
                let key = if f.opcode == dnf_protocol::guild::REPLY_GUILD_INVITE {
                    -id
                } else {
                    guild::membership(&db.database, id)?.map_or(-id, |g| g.0)
                };
                // 等待同会命令时不能一直占着连接池配额。
                db.database.release();
                let key = db.world.guilds.key(key);
                let _guard = key.lock().map_err(|_| anyhow!("guild poisoned"))?;
                // 排队期间可能收到了会长上一条指令的增量。在新事务读取会话前按提交顺序合入。
                if let (Some(out), Some(data)) = (&session.outbox, &mut session.loading_data) {
                    for patch in out.before_guild_command(before_reply)? {
                        data.receive(patch.opcode, &patch.body)?;
                    }
                }
                work(session, db)
            })?;
        store.parties.refresh(self)?;
        store.parties.apply_patches(actor)?;
        store.parties.sync_progress(self);
        Ok((store, result))
    }
}
