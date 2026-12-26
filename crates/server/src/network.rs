//! 部署时把本机监听端口和玩家连接的端口分开。未指定配置时仍使用本机动态端口。
use crate::{Shared, channel, tls};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
    path::Path,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Config {
    pub listen: SocketAddrV4,
    public_ip: Ipv4Addr,
    public_port: Option<u16>,
    channels: Vec<Channel>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Channel {
    id: u8,
    pub relay: u16,
    pub nat: [u16; 2],
    pub public_relay: Option<u16>,
    pub public_nat: Option<[u16; 2]>,
}

impl Config {
    /// 在打开数据库或监听之前检查全部频道，配置缺项时不能退回随机端口。
    pub fn load(path: &Path) -> Result<Self> {
        let bytes =
            std::fs::read(path).with_context(|| format!("读取网络配置 {}", path.display()))?;
        let config: Self = serde_json::from_slice(&bytes)
            .with_context(|| format!("解析网络配置 {}", path.display()))?;
        for ip in [*config.listen.ip(), config.public_ip] {
            ensure!(
                ip.is_unspecified() || (1..224).contains(&ip.octets()[0]),
                "无效 IPv4 地址 {ip}"
            );
        }
        ensure!(
            !config.public_ip.is_unspecified(),
            "public_ip 不能是 0.0.0.0"
        );
        let mut ids = BTreeSet::new();
        for row in &config.channels {
            ensure!(channel::OPEN.contains(&row.id), "未开放的频道 {}", row.id);
            ensure!(ids.insert(row.id), "重复的频道 {}", row.id);
        }
        for id in channel::OPEN {
            ensure!(ids.contains(&id), "网络配置缺少频道 {id}");
        }
        // TCP 和 UDP 各自有独立的端口空间，映射前后的端口也分别检查。
        for public in [false, true] {
            let side = if public { "对外" } else { "监听" };
            let mut tcp = BTreeSet::new();
            let mut udp = BTreeSet::new();
            let port = if public {
                config.endpoint().port()
            } else {
                config.listen.port()
            };
            ensure!(port != 0, "{side}入口端口不能为 0");
            tcp.insert(port);
            for row in &config.channels {
                let (relay, nat) = if public {
                    row.published()
                } else {
                    (row.relay, row.nat)
                };
                ensure!(
                    relay != 0 && tcp.insert(relay),
                    "频道 {} {side} TCP 端口为零或重复 {relay}",
                    row.id
                );
                for port in nat {
                    ensure!(
                        port != 0 && udp.insert(port),
                        "频道 {} {side} UDP 端口为零或重复 {port}",
                        row.id
                    );
                }
            }
        }
        Ok(config)
    }

    /// 目录与登录使用同一个玩家可达的 IPv4，入口端口默认与本机相同。
    pub fn endpoint(&self) -> SocketAddrV4 {
        SocketAddrV4::new(
            self.public_ip,
            self.public_port.unwrap_or(self.listen.port()),
        )
    }

    /// 按实际频道编号关联端口，配置行的排列不会改变频道归属。
    pub fn channel(&self, id: u8) -> Result<&Channel> {
        self.channels
            .iter()
            .find(|row| row.id == id)
            .context("缺少频道端口配置")
    }

    /// 输出转换两侧的有效端口，部署前可离线对照路由器和防火墙规则。
    pub fn summary(&self) -> serde_json::Value {
        let channels: Vec<_> = self
            .channels
            .iter()
            .map(|row| {
                let (relay, nat) = row.published();
                serde_json::json!({"id": row.id, "relay": row.relay, "nat": row.nat,
                "public_relay": relay, "public_nat": nat})
            })
            .collect();
        serde_json::json!({"listen": self.listen, "public": self.endpoint(), "channels": channels})
    }
}

impl Channel {
    /// 未指定转换时，对外端口与固定监听端口一一对应。
    pub fn published(&self) -> (u16, [u16; 2]) {
        (
            self.public_relay.unwrap_or(self.relay),
            self.public_nat.unwrap_or(self.nat),
        )
    }
}

impl Shared {
    /// 目录、首次入场、登录和换线共用此入口。动态模式按本次连接的实际网卡发布。
    pub fn public_endpoint(&self, stream: &tls::Channel) -> Result<SocketAddr> {
        match &self.network {
            Some(config) => Ok(config.endpoint().into()),
            None => Ok(stream.sock.tcp.local_addr()?),
        }
    }
}
