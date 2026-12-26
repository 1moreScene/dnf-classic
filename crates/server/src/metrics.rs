//! 可选的服务端分段耗时，按二进制微秒桶聚合，不记录账号、请求内容或参数。
use std::{
    collections::BTreeMap,
    sync::{LazyLock, Mutex},
    time::Instant,
};

#[derive(Default)]
struct Stats {
    count: u64,
    total: u64,
    max: u64,
    bins: [u64; 32],
}
static ENABLED: LazyLock<bool> = LazyLock::new(|| std::env::var_os("DNF_SERVER_METRICS").is_some());
static METRICS: LazyLock<Mutex<BTreeMap<&'static str, Stats>>> = LazyLock::new(Default::default);

/// 热路径只更新内存计数，关闭统计时不加锁。
pub fn sample(name: &'static str, start: Instant) {
    if !*ENABLED {
        return;
    }
    let us = start.elapsed().as_micros().min(u32::MAX as u128) as u64;
    if let Ok(mut metrics) = METRICS.lock() {
        let m = metrics.entry(name).or_default();
        m.count += 1;
        m.total += us;
        m.max = m.max.max(us);
        m.bins[us.max(1).ilog2() as usize] += 1;
    }
}

/// 指标单独写到诊断文件，避免阻塞玩家网络或控制台输出。
pub fn start() {
    if let Some(path) = std::env::var_os("DNF_SERVER_METRICS") {
        let Ok(mut file) = std::fs::File::create_new(path) else {
            server_error!("统计文件无法创建或已存在，跳过写入");
            return;
        };
        std::thread::spawn(move || {
            use std::io::{Seek, Write};
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let Ok(metrics) = METRICS.lock() else { return };
                let rows = metrics
                    .iter()
                    .map(|(name, m)| {
                        (
                            *name,
                            serde_json::json!({
                                "count":m.count,"total_us":m.total,"max_us":m.max,"log2_us":m.bins
                            }),
                        )
                    })
                    .collect::<BTreeMap<_, _>>();
                drop(metrics);
                if let Err(e) = file
                    .rewind()
                    .and_then(|_| file.write_all(&serde_json::to_vec(&rows).unwrap()))
                    .and_then(|_| file.stream_position().and_then(|length| file.set_len(length)))
                {
                    server_error!("写入服务端统计失败 {e}");
                    return;
                }
            }
        });
    }
}
