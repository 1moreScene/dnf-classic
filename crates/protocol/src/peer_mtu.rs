//! 原 93E7B0 的平台探测与离散化；平台不可提供 ICMP 时保留原失败分支数值。
use std::net::IpAddr;

/// 原动态库不可用返回 740；探测成功才使用 768/1024/1280/1472 四档。
#[cfg(not(windows))]
pub fn probe(_address: IpAddr) -> u32 {
    740
}

/// Windows 与原版共用系统 ICMP API；请求只发至频道声明的 NAT 主机。
#[cfg(windows)]
pub fn probe(address: IpAddr) -> u32 {
    use std::ffi::c_void;
    #[repr(C)]
    struct Options {
        ttl: u8,
        tos: u8,
        flags: u8,
        size: u8,
        data: *mut u8,
    }
    #[link(name = "iphlpapi")]
    unsafe extern "system" {
        /// 打开系统 ICMP 句柄，失败值沿用原平台探测分支。
        fn IcmpCreateFile() -> *mut c_void;
        /// 释放本次探测独占的系统 ICMP 句柄。
        fn IcmpCloseHandle(handle: *mut c_void) -> i32;
        /// 使用禁止分片选项发送给频道声明的 NAT 地址。
        fn IcmpSendEcho(
            handle: *mut c_void,
            destination: u32,
            data: *const u8,
            size: u16,
            options: *const Options,
            reply: *mut u8,
            capacity: u32,
            timeout: u32,
        ) -> u32;
    }
    let IpAddr::V4(address) = address else {
        return 740;
    };
    // 所有外部调用只读目标网络响应；缓冲长度和结构布局由系统 API 的指针契约约束。
    unsafe {
        let handle = IcmpCreateFile();
        if handle.is_null() || handle as usize == usize::MAX {
            return 740;
        }
        let options = Options {
            ttl: 255,
            tos: 0,
            flags: 2,
            size: 0,
            data: std::ptr::null_mut(),
        };
        let request = [0xaa; 1472];
        let mut reply = [0u8; 1800];
        let (mut low, mut high, mut size) = (0, 1472, 1472);
        loop {
            let ok = IcmpSendEcho(
                handle,
                u32::from_ne_bytes(address.octets()),
                request.as_ptr(),
                size as u16,
                &options,
                reply.as_mut_ptr(),
                reply.len() as u32,
                1000,
            ) != 0;
            if ok {
                if size == high {
                    break;
                }
                low = size;
                size = (size + 1 + high) >> 1;
            } else {
                if size == low {
                    break;
                }
                high = size - 1;
                size = (high + low) >> 1;
            }
        }
        IcmpCloseHandle(handle);
        match size {
            1472.. => 1472,
            1280.. => 1280,
            1024.. => 1024,
            _ => 768,
        }
    }
}
