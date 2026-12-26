//! 只读当前频道 TCP 连接的往返时间。采样不发送命令，也不改变套接字的阻塞模式。
use std::{net::TcpStream, time::Duration};

impl crate::Client {
    /// 从已建立的 TLS 底层连接读取内核估计值，查询失败时不影响频道收发。
    pub fn channel_rtt(&self) -> Option<Duration> {
        read_rtt(&self.stream.sock)
    }
}

/// Windows 的 SIO_TCP_INFO 版本零通过 RttUs 返回微秒数。
#[cfg(windows)]
fn read_rtt(socket: &TcpStream) -> Option<Duration> {
    use std::{os::windows::io::AsRawSocket, ptr};
    use windows_sys::Win32::Networking::WinSock::{SIO_TCP_INFO, TCP_INFO_v0, WSAIoctl};

    let version = 0u32;
    let mut info = TCP_INFO_v0::default();
    let mut returned = 0;
    // 两个缓冲区都使用系统绑定的实际类型和大小，同步调用结束前始终有效。
    let status = unsafe {
        WSAIoctl(
            socket.as_raw_socket() as _,
            SIO_TCP_INFO,
            (&raw const version).cast(),
            size_of_val(&version) as u32,
            (&raw mut info).cast(),
            size_of_val(&info) as u32,
            &mut returned,
            ptr::null_mut(),
            None,
        )
    };
    (status == 0 && returned as usize == size_of_val(&info))
        .then(|| Duration::from_micros(info.RttUs.into()))
}

/// Android 和 Linux 的 TCP_INFO 使用微秒，macOS 的 TCP_CONNECTION_INFO 使用毫秒。
#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
fn read_rtt(socket: &TcpStream) -> Option<Duration> {
    #[cfg(target_os = "android")]
    use linux_raw_sys::net::{TCP_INFO, tcp_info as Info};
    #[cfg(target_os = "android")]
    const OPTION: libc::c_int = TCP_INFO as libc::c_int;
    #[cfg(target_os = "macos")]
    use libc::{TCP_CONNECTION_INFO as OPTION, tcp_connection_info as Info};
    #[cfg(target_os = "linux")]
    use libc::{TCP_INFO as OPTION, tcp_info as Info};
    use std::os::fd::AsRawFd;

    // 系统结构只含数值字段。先清零以兼容旧内核，再检查返回长度是否覆盖所读字段。
    let mut info: Info = unsafe { std::mem::zeroed() };
    let mut len = size_of::<Info>() as libc::socklen_t;
    let status = unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            libc::IPPROTO_TCP,
            OPTION,
            (&raw mut info).cast(),
            &mut len,
        )
    };
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let (offset, rtt) = (
        std::mem::offset_of!(Info, tcpi_rtt),
        Duration::from_micros(info.tcpi_rtt.into()),
    );
    #[cfg(target_os = "macos")]
    let (offset, rtt) = (
        std::mem::offset_of!(Info, tcpi_srtt),
        Duration::from_millis(info.tcpi_srtt.into()),
    );
    (status == 0 && len as usize >= offset + size_of::<u32>()).then_some(rtt)
}

/// 当前平台没有接入 TCP 统计时，保持未测得状态。
#[cfg(not(any(windows, target_os = "linux", target_os = "android", target_os = "macos")))]
fn read_rtt(_socket: &TcpStream) -> Option<Duration> {
    None
}
