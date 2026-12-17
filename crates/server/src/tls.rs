//! 频道和中继共用证书，使用不同的 TLS 应用协议标识。
use anyhow::{Context, Result, ensure};
use dnf_protocol::tls::{self, Ticket};
use rustls::{ServerConfig, ServerConnection, StreamOwned, pki_types::PrivateKeyDer};
use std::{
    env, fs,
    io::{self, Read, Write},
    net::TcpStream,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

pub type Channel = StreamOwned<ServerConnection, Socket>;
pub type Relay = StreamOwned<ServerConnection, TcpStream>;
pub const CHANNEL_IDLE: Duration = Duration::from_secs(120);

/// 仅在两条命令之间接受 TLS 正常关闭。缺少关闭通知或读到半帧仍由读取器报错。
pub fn next_kind(reader: &mut impl Read) -> io::Result<Option<[u8; 1]>> {
    let mut kind = [0];
    loop {
        match reader.read(&mut kind) {
            Ok(0) => return Ok(None),
            Ok(_) => return Ok(Some(kind)),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}

/// 开发文件只能新建，拒绝覆盖、自动修复或替换已有信任材料。
fn create(path: &std::path::Path, data: &[u8]) -> Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(data)?;
    file.sync_all()?;
    Ok(())
}

/// 只为回环监听自动签发本机证书。非回环必须提供部署证书和匹配的 PKCS#8 私钥。
pub fn configs(local: bool) -> Result<(Arc<ServerConfig>, Arc<ServerConfig>)> {
    let (cert, key) = match (env::var_os("DNF_TLS_CERT"), env::var_os("DNF_TLS_KEY")) {
        (Some(cert), Some(key)) => (PathBuf::from(cert), PathBuf::from(key)),
        (None, None) if local => {
            let dir = tls::development_dir();
            let cert = dir.join("server.der");
            let key = dir.join("server.key.der");
            if !cert.try_exists()? && !key.try_exists()? {
                fs::create_dir_all(&dir)?;
                let pair = rcgen::generate_simple_self_signed(vec![
                    "localhost".into(),
                    "127.0.0.1".into(),
                    "::1".into(),
                ])?;
                create(&key, &pair.signing_key.serialize_der())?;
                create(&cert, pair.cert.der().as_ref())?;
            }
            (cert, key)
        }
        _ => anyhow::bail!("DNF_TLS_CERT and DNF_TLS_KEY required together for deployment"),
    };
    let cert = fs::read(cert).context("read TLS certificate")?;
    let key = fs::read(key).context("read TLS key")?;
    let mut config = ServerConfig::builder_with_provider(tls::provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(vec![cert.into()], PrivateKeyDer::Pkcs8(key.into()))?;
    config.send_tls13_tickets = 0;
    config.alpn_protocols = vec![tls::CHANNEL.to_vec()];
    let mut relay = config.clone();
    relay.alpn_protocols = vec![tls::RELAY.to_vec()];
    Ok((Arc::new(config), Arc::new(relay)))
}

pub struct Socket {
    pub tcp: TcpStream,
    deadline: Option<Instant>,
}
impl Read for Socket {
    /// 认证前每次底层读取都受同一绝对截止时间约束，包括 TLS 半包。
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if let Some(end) = self.deadline {
            let left = end
                .checked_duration_since(Instant::now())
                .ok_or(io::ErrorKind::TimedOut)?;
            self.tcp.set_read_timeout(Some(left))?;
        }
        self.tcp.read(bytes)
    }
}
impl Write for Socket {
    /// 保留 TCP 短写语义，由 rustls 维护未发送记录。
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.tcp.write(bytes)
    }
    /// 刷出底层传输缓冲。
    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}
impl Socket {
    /// 登录成功后恢复原频道空闲超时。
    pub fn authenticated(&mut self) -> Result<()> {
        self.deadline = None;
        self.tcp.set_read_timeout(Some(CHANNEL_IDLE))?;
        Ok(())
    }
}

/// 完成 TLS 协商后发送独立随机票据；此时仍未取得中继权限。
pub fn channel(tcp: TcpStream, config: Arc<ServerConfig>) -> Result<(Channel, Ticket)> {
    tcp.set_nodelay(true)?;
    tcp.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut sock = Socket {
        tcp,
        deadline: Some(Instant::now() + Duration::from_secs(10)),
    };
    let mut conn = ServerConnection::new(config)?;
    conn.complete_io(&mut sock)?;
    ensure!(
        conn.alpn_protocol() == Some(tls::CHANNEL),
        "channel TLS protocol required"
    );
    let mut stream = StreamOwned::new(conn, sock);
    let ticket = rand::random::<Ticket>();
    stream.write_all(&ticket)?;
    stream.flush()?;
    Ok((stream, ticket))
}
