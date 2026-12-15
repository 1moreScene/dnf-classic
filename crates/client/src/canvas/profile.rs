//! 显式开启的公共控件耗时统计，不向游戏画面添加诊断文字。
use anyhow::Result;
use std::{collections::BTreeMap, path::PathBuf, time::Duration};

pub(super) struct Profile {
    output: PathBuf,
    controls: BTreeMap<String, (u64, u128, u128)>,
}

impl Profile {
    /// 只读取专用诊断环境变量，常规窗口不建立统计表。
    pub fn from_environment() -> Option<Self> {
        std::env::var_os("DNF_DRAW_PROFILE").map(|output| Self {
            output: output.into(),
            controls: BTreeMap::new(),
        })
    }

    /// 汇总真实消费者耗时，保留样本数、总量和最大值。
    pub fn record(&mut self, name: &str, elapsed: Duration) {
        let sample = self.controls.entry(name.into()).or_default();
        sample.0 += 1;
        sample.1 += elapsed.as_nanos();
        sample.2 = sample.2.max(elapsed.as_nanos());
    }

    /// 独占创建结果文件，避免覆盖之前的采样证据。
    pub fn finish(self) -> Result<()> {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.output)?;
        let controls: Vec<_> = self.controls.into_iter().map(|(name, (count, total, max))|
            serde_json::json!({"name":name,"samples":count,"total_ns":total,"mean_us":total as f64 / count as f64 / 1000.,"max_ns":max})).collect();
        serde_json::to_writer_pretty(std::io::BufWriter::new(file), &controls)?;
        Ok(())
    }
}
