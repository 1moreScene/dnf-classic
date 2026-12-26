//! 服务端诊断日志与控制台应答分开，认证只记录结果，不记录原始请求。
use std::{
    env,
    fs::{self, File},
    io::{self, Write},
    path::PathBuf,
    sync::{Mutex, OnceLock},
};
use time::OffsetDateTime;

// 运维默认值，单个实例最多保留一个当前文件和五个历史文件。
const MAX_BYTES: u64 = 10 * 1024 * 1024;
const HISTORY: usize = 5;
static LOG: OnceLock<Mutex<Log>> = OnceLock::new();

struct Log {
    directory: PathBuf,
    file: Option<File>,
    bytes: u64,
}

/// Ubuntu 单元显式指定目录，桌面安装版使用用户可写目录，开发环境跟随工作区。
fn directory() -> io::Result<PathBuf> {
    if let Some(dir) = env::var_os("DNF_SERVER_LOG_DIR").filter(|s| !s.is_empty()) {
        return std::path::absolute(dir);
    }
    #[cfg(all(feature = "packaged", windows))]
    if let Some(dir) = env::var_os("LOCALAPPDATA") {
        return Ok(PathBuf::from(dir).join("dnf-classic/logs"));
    }
    #[cfg(all(feature = "packaged", target_os = "macos"))]
    if let Some(home) = env::var_os("HOME") {
        return Ok(PathBuf::from(home).join("Library/Logs/dnf-classic"));
    }
    std::path::absolute("runtime/logs")
}

impl Log {
    /// 追加到已有日志，重启不截断。Unix 新文件仅允许运行账号读写。
    fn open(&mut self) -> io::Result<()> {
        let mut options = File::options();
        options.append(true).create(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(self.directory.join("server.log"))?;
        self.bytes = file.metadata()?.len();
        self.file = Some(file);
        Ok(())
    }

    /// 从最旧编号往前移动，只处理本服务的固定文件名，写下一条之前恢复当前文件。
    fn rotate(&mut self) -> io::Result<()> {
        drop(self.file.take());
        for i in (1..=HISTORY).rev() {
            let from = if i == 1 {
                "server.log".into()
            } else {
                format!("server.log.{}", i - 1)
            };
            let to = self.directory.join(format!("server.log.{i}"));
            if let Err(e) = fs::rename(self.directory.join(from), to)
                && e.kind() != io::ErrorKind::NotFound
            {
                return Err(e);
            }
        }
        self.open()
    }

    /// 完整记录一次写入，避免多线程换行交错。磁盘错误后在下一条尝试重新打开。
    fn append(&mut self, line: &[u8]) -> io::Result<()> {
        if self.file.is_none() {
            self.open()?;
        }
        if self.bytes.saturating_add(line.len() as u64) > MAX_BYTES {
            self.rotate()?;
        }
        let mut file = self
            .file
            .take()
            .ok_or_else(|| io::Error::other("日志未打开"))?;
        file.write_all(line)?;
        self.bytes += line.len() as u64;
        self.file = Some(file);
        Ok(())
    }
}

/// 在网络配置、PVF 和数据库加载前创建文件，保留原有 panic 输出供 systemd 查询。
pub fn init() -> anyhow::Result<()> {
    use anyhow::Context;
    let directory = directory()?;
    fs::create_dir_all(&directory)
        .with_context(|| format!("创建日志目录 {}", directory.display()))?;
    let mut log = Log {
        directory,
        file: None,
        bytes: 0,
    };
    let path = log.directory.join("server.log");
    log.open()
        .with_context(|| format!("打开日志 {}", path.display()))?;
    LOG.set(Mutex::new(log))
        .map_err(|_| anyhow::anyhow!("日志重复初始化"))?;
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        // 避免在 panic 中记录潜在含有原始会话数据的负载或等待当前线程持有的锁。
        if let Some(mut log) = LOG.get().and_then(|log| log.try_lock().ok()) {
            let _ = log.append(&record(
                "ERROR",
                format_args!("panic {:?}", panic.location()),
            ));
        }
        previous(panic);
    }));
    write(
        "INFO",
        format_args!(
            "服务端启动 {} 日志 {}",
            env!("CARGO_PKG_VERSION"),
            path.display()
        ),
    );
    Ok(())
}

/// 每行一个 JSON 对象，UTC 时间和进程号用于对照不同实例。换行由序列化器转义。
fn record(level: &str, args: std::fmt::Arguments<'_>) -> Vec<u8> {
    let now = OffsetDateTime::now_utc();
    let timestamp = format!(
        "{}T{:02}:{:02}:{:02}.{:03}Z",
        now.date(),
        now.hour(),
        now.minute(),
        now.second(),
        now.millisecond()
    );
    let mut line = serde_json::json!({
        "time": timestamp, "pid": std::process::id(), "level": level, "message": args.to_string()
    })
    .to_string()
    .into_bytes();
    line.push(b'\n');
    line
}

/// 在日志锁外格式化，磁盘写入失败仍保留终端诊断，不递归记录日志错误。
pub fn write(level: &str, args: std::fmt::Arguments<'_>) {
    let Some(log) = LOG.get() else { return };
    let line = record(level, args);
    if let Err(error) = log.lock().unwrap_or_else(|e| e.into_inner()).append(&line) {
        let _ = writeln!(io::stderr(), "服务端日志写入失败 {error}");
    }
}

/// 保留原标准错误输出，避免改变现有命令行和自动化工具的契约。
pub fn error(args: std::fmt::Arguments<'_>) {
    write("ERROR", args);
    let _ = writeln!(io::stderr(), "{args}");
}

/// 业务错误同时交给文件和标准错误。
macro_rules! server_error {
    ($($arg:tt)*) => { crate::server_log::error(format_args!($($arg)*)) };
}

/// 常规状态仅写日志文件，保证标准输出的第一行仍为监听结果。
macro_rules! server_info {
    ($($arg:tt)*) => { crate::server_log::write("INFO", format_args!($($arg)*)) };
}
