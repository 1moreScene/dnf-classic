// 仅在隔离构建的 nudp 子模块登记。两个线程共享进程内的帧编号，不写应用时钟或队列。
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicU32, Ordering},
};
static STEP: AtomicU32 = AtomicU32::new(0);
static LOG: OnceLock<Mutex<std::fs::File>> = OnceLock::new();

/// 每个客户端有自己独立的一份记录。真实时间只用来比较转发和主线程收取的先后。
pub fn note(kind: &str, detail: impl std::fmt::Display) {
    use std::io::Write;
    let mut f = LOG
        .get_or_init(|| {
            let p = std::path::PathBuf::from(std::env::var_os("DNF_H_TICK").unwrap());
            Mutex::new(
                std::fs::OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(p.with_file_name(format!("trace-{}.tsv", std::process::id())))
                    .unwrap(),
            )
        })
        .lock()
        .unwrap();
    let us = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_micros();
    let i = STEP.load(Ordering::Relaxed);
    writeln!(f, "{us}\t{i}\t{kind}\t{detail}").unwrap();
}

/// 进入驱动的一帧。双方同时就绪之前的帧也独立编号。
pub fn step() {
    STEP.fetch_add(1, Ordering::Relaxed);
    note("begin", "-");
}

/// 只记实际可靠应用消息，保留完整正文以识别同种类的不同状态。
pub fn packet(k: &str, m: &super::PeerMessage, ms: u32) {
    if m.kind == 2 {
        note(k, format_args!("{} {} {:?}", ms, m.opcode, m.body));
    }
}

/// 在粒子随机抽取前读取真实调用栈和当前种子，不增加任何一次随机抽取。
pub fn particle(seed: u32) {
    static N: AtomicU32 = AtomicU32::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    if n < 115 && std::env::var_os("P7_STACK").is_some() {
        let t = std::backtrace::Backtrace::force_capture().to_string();
        let s = t
            .lines()
            .map(str::trim)
            .filter(|v| v.contains("dnf_") && !v.contains("observe_test"))
            .collect::<Vec<_>>()
            .join(" | ");
        note("draw", format_args!("{} {} {}", n, seed, s));
    }
}

/// 记录一批原有的 PTL，区分发射器、帧原点和图形来源。
pub fn emitter(at: i32, origin: i32, point: [f32; 3], names: impl std::fmt::Debug) {
    if std::env::var_os("P7_STACK").is_some() {
        note("emitter", format_args!("{at} {origin} {point:?} {names:?}"));
    }
}
