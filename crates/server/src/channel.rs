//! 频道目录与入口共用只读脚本。登录与换线只更新连接目录，不锁各频道的角色状态。
use super::*;
use dnf_pvf::channel::{INFO, Script};
use std::{collections::BTreeMap, net::SocketAddr};
use wire::channel::Entry;

/// 普通入口沿用原两个频道。决斗场从第一大区 kind=4 的三行单独进入。
pub(super) const OPEN: [u8; 5] = [1, 10, 51, 52, 53];

#[derive(Clone)]
pub(super) struct Channels {
    pub script: Arc<Script>,
    raw: Arc<[u8]>,
    names: BTreeMap<u8, Vec<u8>>,
    pub connected: Arc<Mutex<BTreeMap<u16, u8>>>,
}

impl Channels {
    /// 频道名使用同一份中文词条表，服务端不从登录请求取得频道类别或倍率。
    pub fn load(archive: &dnf_pvf::Archive, text: &[u8]) -> Result<Self> {
        let raw = archive.read(INFO)?;
        let script = Script::parse(&raw, &archive.read(dnf_pvf::channel::RECOMMEND)?)?;
        let table = dnf_pvf::channel::strings(text)?;
        let mut names = BTreeMap::new();
        for number in OPEN {
            let row = script.channel(SERVER_GROUP, number)?;
            let name = dnf_pvf::channel::resolve(&row.name, &table)?;
            names.insert(number, wire::name_bytes(name)?);
        }
        Ok(Self {
            script: Arc::new(script),
            raw: raw.into(),
            names,
            connected: Default::default(),
        })
    }

    /// 频道类别来自服务端安装的 channel_info.etc。
    pub fn pvp(&self, number:u8)->bool {
        self.script.channel(SERVER_GROUP,number).is_ok_and(|row|row.kind==4)
    }

    /// 一次生成同一时刻的目录和人数，所有条目使用同一个对外入口。
    fn entries(&self, addr: SocketAddr) -> Result<Vec<Entry>> {
        let std::net::IpAddr::V4(host) = addr.ip().to_canonical() else {
            bail!("channel requires IPv4")
        };
        let connected = self.connected.lock().unwrap();
        Ok(OPEN
            .into_iter()
            .map(|number| Entry {
                number,
                host,
                port: addr.port(),
                capacity: admission::CONNECTIONS as u32,
                online: connected.values().filter(|&&n| n == number).count() as u32,
            })
            .collect())
    }
}

impl Session {
    /// 只有已返回角色列表的连接能进入入口帧分派，不在写网络时持有角色库。
    pub fn directory(&self, shared: &Shared, stream: &mut tls::Channel) -> Result<()> {
        ensure!(
            self.account.is_some() && self.selected.is_none(),
            "invalid channel directory state"
        );
        let (script, entries) = {
            let store = shared
                .lobby
                .lock()
                .map_err(|_| anyhow::anyhow!("store poisoned"))?;
            (
                store.raw.clone(),
                store
                    .entries(shared.public_endpoint(stream)?)?
                    .into_iter()
                    .filter(|e| !store.pvp(e.number))
                    .collect::<Vec<_>>(),
            )
        };
        wire::channel::serve(stream, &script, SERVER_GROUP, &entries)
    }

    /// 切换先验证目标，再分配新票据并撤销旧中继租约。失败保留原频道。
    pub fn change_channel(
        &mut self,
        shared: &Shared,
        stream: &mut tls::Channel,
        mut reader: Reader<'_>,
    ) -> Result<()> {
        let account = self.account.context("unauthenticated channel change")? as u32;
        let number = reader.u8()?;
        reader.padding()?;
        let addr = shared.public_endpoint(stream)?;
        let store = shared
            .lobby
            .lock()
            .map_err(|_| anyhow::anyhow!("store poisoned"))?;
        let target = store
            .entries(addr)?
            .into_iter()
            .find(|e| e.number == number);
        let mut frames = vec![Frame {
            kind: 1,
            opcode: wire::channel::CHANGE,
            body: vec![0, 19],
        }];
        if self.selected.is_none()
            && let Some(entry) = target
        {
            if self.channel != number && entry.full() {
                frames[0].body = vec![0, 152];
            } else {
                let peers = &shared.peers[&number];
                let ticket = rand::random();
                let kind = store.script.channel(SERVER_GROUP, number)?.kind;
                let info = peers.channel_info(addr.ip(), number, &store.names[&number]);
                self.peer_lease = Some(peers.admit(account, ticket)?);
                self.ticket = ticket;
                self.channel = number;
                self.address = None;
                self.loading_mask = None;
                self.roster.clear();
                store
                    .connected
                    .lock()
                    .unwrap()
                    .insert(self.actor_id, number);
                frames[0].body = vec![1];
                frames[0].body.extend(ticket);
                frames.push(Frame {
                    kind: 0,
                    opcode: 1,
                    body: info,
                });
                frames.push(Frame {
                    kind: 1,
                    opcode: wire::LOGIN,
                    body: peers.login_ok(addr.ip(), account, kind),
                });
            }
        }
        drop(store);
        for frame in frames {
            wire::write_server(stream, &frame)?;
        }
        Ok(())
    }

    /// 建连时选择未满的默认频道，账号登录后才计入当前人数。
    pub fn initial_info(&mut self, shared: &Shared, address: SocketAddr) -> Result<Vec<u8>> {
        let store = shared
            .lobby
            .lock()
            .map_err(|_| anyhow::anyhow!("store poisoned"))?;
        let entry = store
            .entries(address)?
            .into_iter()
            .find(|e| !store.pvp(e.number) && !e.full())
            .context("all channels full")?;
        self.channel = entry.number;
        Ok(shared.peers[&self.channel].channel_info(
            address.ip(),
            self.channel,
            &store.names[&self.channel],
        ))
    }
}
