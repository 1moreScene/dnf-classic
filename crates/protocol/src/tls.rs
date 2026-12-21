//! 项目传输层。TLS 内部仍使用 Citris 频道与中继帧，禁止回退到裸 TCP。
use anyhow::{Context, Result, ensure};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned, pki_types::ServerName};
use std::{
    env, fs,
    io::Read,
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

pub const CHANNEL: &[u8] = b"dnf-channel/1";
pub const RELAY: &[u8] = b"dnf-relay/1";
pub type Ticket = [u8; 32];
pub(crate) type ClientStream = StreamOwned<ClientConnection, TcpStream>;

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
pub(crate) fn channel(address: &str, socket: SocketAddr) -> Result<(ClientStream, RelayAccess)> {
    let host = address.rsplit_once(':').context("server port missing")?.0;
    let host = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host);
    let name = ServerName::try_from(host.to_owned())?;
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
    let mut stream = connect(socket, name.clone(), roots.clone(), CHANNEL)?;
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
        use std::io::Write;
        let mut stream = connect(socket, self.name.clone(), self.roots.clone(), RELAY)?;
        stream.write_all(&self.ticket)?;
        stream.flush()?;
        stream.sock.set_nonblocking(true)?;
        Ok(stream)
    }
}
