//! 发布版窗口没有可见终端。将标准错误交给本次进程的文件，保留标准输出供离屏命令使用。
use std::{
    env,
    fs::{self, File},
    io::{self, Write},
    path::PathBuf,
    process,
};
use time::OffsetDateTime;

/// Finder 与资源管理器启动都不依赖当前工作目录。
fn directory() -> io::Result<PathBuf> {
    #[cfg(target_os = "macos")]
    let (home, subdir) = ("HOME", "Library/Logs/dnf-classic");
    #[cfg(windows)]
    let (home, subdir) = ("LOCALAPPDATA", "dnf-classic/logs");
    let base = env::var_os(home)
        .filter(|path| !path.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, home))?;
    Ok(PathBuf::from(base).join(subdir))
}

/// 在启动窗口和工作线程之前安装，捕获库内诊断、错误链和默认 panic 报告。
pub fn init() -> io::Result<()> {
    let dir = directory()?;
    fs::create_dir_all(&dir)?;
    let now = OffsetDateTime::now_utc();
    let pid = process::id();
    let name = format!("client-{}-{pid}.log", now.unix_timestamp_nanos());
    let path = dir.join(name);
    let mut file = File::create_new(&path)?;
    writeln!(
        file,
        "{now} dnf-client {} {} {} pid={pid}",
        env!("CARGO_PKG_VERSION"),
        env::consts::OS,
        env::consts::ARCH
    )?;
    redirect(file)?;
    // 仅清理本程序按时间和进程号命名的旧日志，其他诊断文件保持原样。
    let mut logs = Vec::new();
    for entry in fs::read_dir(dir)?.flatten() {
        let name = entry.file_name();
        if let Some((stamp, id)) = name
            .to_str()
            .and_then(|s| s.strip_prefix("client-"))
            .and_then(|s| s.strip_suffix(".log"))
            .and_then(|s| s.split_once('-'))
            && let (Ok(stamp), Ok(_)) = (stamp.parse::<u128>(), id.parse::<u32>())
            && entry.path() != path
        {
            logs.push((stamp, entry.path()));
        }
    }
    logs.sort_unstable_by_key(|(stamp, _)| std::cmp::Reverse(*stamp));
    for (_, old) in logs.into_iter().skip(9) {
        let _ = fs::remove_file(old);
    }
    Ok(())
}

/// GUI 子系统没有继承控制台时也显式设置标准错误句柄。成功后句柄由进程持有至退出。
#[cfg(windows)]
fn redirect(file: File) -> io::Result<()> {
    use std::os::windows::io::{AsRawHandle, IntoRawHandle};
    use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, SetStdHandle};
    // SAFETY: 文件在调用期间有效，成功后不再由 File 关闭。
    if unsafe { SetStdHandle(STD_ERROR_HANDLE, file.as_raw_handle()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let _ = file.into_raw_handle();
    Ok(())
}

/// 复制到标准错误描述符，原描述符即使恰好是 2 也要保留到进程结束。
#[cfg(target_os = "macos")]
fn redirect(file: File) -> io::Result<()> {
    use std::os::fd::{AsRawFd, IntoRawFd};
    unsafe extern "C" {
        // Darwin 的 dup2 将目标描述符指向同一文件。
        fn dup2(source: i32, destination: i32) -> i32;
    }
    if file.as_raw_fd() == 2 {
        let _ = file.into_raw_fd();
    } else if unsafe { dup2(file.as_raw_fd(), 2) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
