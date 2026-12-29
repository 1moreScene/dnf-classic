//! 项目传输层。TLS 内部仍使用 Citris 频道与中继帧，禁止回退到裸 TCP。
use anyhow::{Context, Result, ensure};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned, pki_types::ServerName};
use std::{
    env, fs,
    io::{Read, Write},
    net::{SocketAddr, SocketAddrV4, TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

pub const CHANNEL: &[u8] = b"dnf-channel/2";
pub const RELAY: &[u8] = b"dnf-relay/1";
/// 频道服务端预认证读取和客户端登录、注册应答使用相同的超时时长。
pub const PRE_AUTH_TIMEOUT: Duration = Duration::from_secs(10);
pub type Ticket = [u8; 32];
pub(crate) type ClientStream = StreamOwned<ClientConnection, TcpStream>;

/// 频道扩展只验证资源版本。持有发行文件的人也能算出应答，不能据此信任客户端结算。
#[derive(Clone)]
pub struct PvfCheck(ring::hmac::Key);

/// 原版词条 159 对应的版本不一致，与网络断开和凭据拒绝分开处理。
#[derive(Debug)]
pub struct PvfMismatch;

impl std::fmt::Display for PvfMismatch {
    /// 日志只报告不一致，不输出归档摘要、挑战或票据。
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output.write_str("Script.pvf 与频道版本不一致")
    }
}
impl std::error::Error for PvfMismatch {}

impl PvfCheck {
    /// 只对当前已挂载的完整原始归档计算一次摘要，不重开路径或读取来源清单。
    pub fn new(archive: &[u8]) -> Self {
        let digest = ring::digest::digest(&ring::digest::SHA256, archive);
        Self(ring::hmac::Key::new(
            ring::hmac::HMAC_SHA256,
            digest.as_ref(),
        ))
    }

    /// 服务端每次连接发独立随机挑战，只有本次应答通过后才允许创建频道票据。
    pub fn verify(&self, stream: &mut (impl Read + Write), challenge: [u8; 32]) -> Result<()> {
        stream.write_all(&challenge)?;
        stream.flush()?;
        let mut proof = [0; 32];
        stream.read_exact(&mut proof)?;
        let valid = ring::hmac::verify(&self.0, &challenge, &proof).is_ok();
        stream.write_all(&[u8::from(valid)])?;
        stream.flush()?;
        ensure!(valid, PvfMismatch);
        Ok(())
    }

    /// 客户端先确认版本结果，再读取票据和频道帧，失败时不提交账号信息。
    fn respond(&self, stream: &mut ClientStream) -> Result<()> {
        let mut challenge = [0; 32];
        stream.read_exact(&mut challenge)?;
        stream.write_all(ring::hmac::sign(&self.0, &challenge).as_ref())?;
        stream.flush()?;
        let mut status = [0];
        stream.read_exact(&mut status)?;
        match status[0] {
            1 => Ok(()),
            0 => Err(PvfMismatch.into()),
            _ => anyhow::bail!("invalid PVF check response"),
        }
    }
}

/// 两端固定使用同一 ring 提供程序，与开发证书生成共用依赖，不提供后量子密钥交换。
#[allow(deprecated, reason = "rustls 0.23 的 ring 提供程序不支持后量子算法")]
pub fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// 开发证书只从本机受信任目录读取，客户端不从网络学习信任根。
pub fn development_dir() -> PathBuf {
    if let Some(path) = env::var_os("DNF_DEV_TLS_DIR") {
        return path.into();
    }
    // 发布版两端的工作目录可能不同，回环证书只在当前用户下共享。
    #[cfg(all(target_os = "macos", feature = "packaged"))]
    if let Some(base) = crate::macos_data_dir() {
        return base.join("runtime/tls");
    }
    #[cfg(all(windows, feature = "packaged"))]
    if let Some(base) = env::var_os("LOCALAPPDATA") {
        return PathBuf::from(base).join("dnf-classic/runtime/tls");
    }
    "runtime/tls".into()
}

#[derive(Clone)]
pub struct RelayAccess {
    name: ServerName<'static>,
    roots: RootCertStore,
    pub(crate) ticket: Ticket,
}

/// 将发行包内的频道入口和专用信任根绑定在一起，避免影响其他服务器或系统证书库。
#[derive(Clone)]
pub struct ChannelTarget {
    pub(crate) address: String,
    roots: Option<RootCertStore>,
    #[cfg(target_os = "android")]
    emulator_host: Option<std::net::Ipv4Addr>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishedChannel {
    address: String,
    ca_der: Vec<u8>,
    #[cfg(target_os = "android")]
    emulator_host: Option<std::net::Ipv4Addr>,
}

/// 随包入口只接受原有 IPv4 格式或单个 Bonjour 主机名，禁止任意 DNS 域名。
fn published_address(value: &str) -> Result<String> {
    if let Ok(addr) = value.parse::<SocketAddrV4>() {
        ensure!(addr.port() != 0 && !addr.ip().is_unspecified(), "客户端频道入口无效");
        return Ok(addr.to_string());
    }
    let (host, port) = value.rsplit_once(':').context("缺少频道端口")?;
    let label = host.strip_suffix(".local").context("需要 IPv4 或 Bonjour 主机名")?;
    ensure!(
        (1..=63).contains(&label.len())
            && !label.starts_with('-') && !label.ends_with('-')
            && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>()? != 0,
        "客户端局域网入口无效"
    );
    Ok(value.to_owned())
}

impl ChannelTarget {
    /// 显式指定地址时沿用原有的独立信任配置，供本地工具和人工部署使用。
    pub fn explicit(address: String) -> Self {
        Self {
            address,
            roots: None,
            #[cfg(target_os = "android")]
            emulator_host: None,
        }
    }

    /// 只从客户端资源目录读取随包配置。配置存在却无效时拒绝连接，不向远程请求信任根。
    pub fn load(root: &Path, address: Option<String>) -> Result<Self> {
        if let Some(address) = address {
            return Ok(Self::explicit(address));
        }
        let file = root.join("native/connection.json");
        let bytes = match fs::read(&file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::explicit(crate::DEFAULT_SERVER.to_owned()));
            }
            Err(error) => return Err(error).with_context(|| format!("读取 {}", file.display())),
        };
        let config: PublishedChannel =
            serde_json::from_slice(&bytes).with_context(|| format!("解析 {}", file.display()))?;
        let address = published_address(&config.address)?;
        #[cfg(target_os = "android")]
        if let Some(host) = config.emulator_host {
            ensure!(address.parse::<SocketAddrV4>()?.ip().is_loopback() && host.is_private(),
                "模拟器映射只允许回环服务和私有宿主地址");
        }
        let mut roots = RootCertStore::empty();
        roots
            .add(config.ca_der.into())
            .context("客户端频道信任根无效")?;
        Ok(Self {
            address,
            roots: Some(roots),
            #[cfg(target_os = "android")]
            emulator_host: config.emulator_host,
        })
    }

    /// 每次登录和注册都重新解析，跳过本机的回环和 IPv6 记录，TLS 仍校验原主机名。
    pub(crate) fn resolve(&self) -> Result<SocketAddr> {
        let lan = self.roots.is_some() && self.address.contains(".local:");
        crate::channel_endpoint(&self.address)
            .to_socket_addrs()?
            .find(|addr| !lan || matches!(addr, SocketAddr::V4(v4) if v4.ip().is_private()))
            .context("找不到可用的频道地址")
    }

    /// 模拟器到宿主的回环别名只改变传输目的地，证书仍校验原地址，各服务保留公告端口。
    #[cfg(target_os = "android")]
    pub(crate) fn route(&self, mut addr: SocketAddr) -> SocketAddr {
        if addr.ip().is_loopback() && let Some(host) = self.emulator_host {
            addr.set_ip(host.into());
        }
        addr
    }

    /// 发行配置只信任对应 CA。手工指定地址及本机开发连接继续使用单独的证书来源。
    fn trust(&self, socket: SocketAddr) -> Result<RootCertStore> {
        if let Some(roots) = &self.roots {
            return Ok(roots.clone());
        }
        let path = match env::var_os("DNF_TLS_CA") {
            Some(path) => PathBuf::from(path),
            None => {
                ensure!(
                    socket.ip().is_loopback(),
                    "remote channel requires DNF_TLS_CA"
                );
                development_dir().join("server.der")
            }
        };
        let mut roots = RootCertStore::empty();
        roots.add(
            fs::read(&path)
                .with_context(|| format!("TLS trust: {}", path.display()))?
                .into(),
        )?;
        Ok(roots)
    }
}

/// 只信任显式配置的证书或回环开发证书，TLS 1.3 校验原始主机名或 IP。
fn connect(
    socket: SocketAddr,
    name: ServerName<'static>,
    roots: RootCertStore,
    role: &[u8],
) -> Result<ClientStream> {
    let mut config = ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.alpn_protocols = vec![role.to_vec()];
    let timeout = Duration::from_secs(5);
    let mut sock = TcpStream::connect_timeout(&socket, timeout)?;
    sock.set_nodelay(true)?;
    sock.set_read_timeout(Some(timeout))?;
    sock.set_write_timeout(Some(timeout))?;
    let mut conn = ClientConnection::new(Arc::new(config), name)?;
    conn.complete_io(&mut sock)?;
    ensure!(
        conn.alpn_protocol() == Some(role),
        "unexpected TLS protocol"
    );
    Ok(StreamOwned::new(conn, sock))
}

/// 接收本次频道的随机票据，服务端只在登录成功后激活它。
pub(crate) fn channel(
    target: &ChannelTarget,
    socket: SocketAddr,
    pvf: &PvfCheck,
) -> Result<(ClientStream, RelayAccess)> {
    let host = target
        .address
        .rsplit_once(':')
        .context("server port missing")?
        .0;
    let host = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host);
    let name = ServerName::try_from(host.to_owned())?;
    let roots = target.trust(socket)?;
    let mut stream = connect(socket, name.clone(), roots.clone(), CHANNEL)?;
    pvf.respond(&mut stream)?;
    let mut ticket = Ticket::default();
    stream.read_exact(&mut ticket)?;
    Ok((
        stream,
        RelayAccess {
            name,
            roots,
            ticket,
        },
    ))
}

impl RelayAccess {
    /// 复用已验证频道的服务端身份和信任根，票据只在中继 TLS 握手成功后发送。
    pub(crate) fn open(&self, socket: SocketAddr) -> Result<ClientStream> {
        let mut stream = connect(socket, self.name.clone(), self.roots.clone(), RELAY)?;
        stream.write_all(&self.ticket)?;
        stream.flush()?;
        stream.sock.set_nonblocking(true)?;
        Ok(stream)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// 固定 IPv4 与单标签 Bonjour 入口可用，其他域名和非法端口不能成为随包入口。
    fn published_channel_addresses() {
        for value in ["127.0.0.1:18002", "192.168.1.5:18002", "Mac-Air.local:18002"] {
            assert_eq!(published_address(value).unwrap(), value);
        }
        for value in [
            "0.0.0.0:18002", "example.org:18002", ".local:1", "-mac.local:1",
            "a.b.local:1", "mac.local:0", "mac.local:65536", "mac.local:+1",
        ] {
            assert!(published_address(value).is_err(), "{value}");
        }
    }
}
