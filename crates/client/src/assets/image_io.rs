//! macOS 开发目录可替换、可截断。挂载时从同一份通过校验的快照建立范围与摘要，随后只读需要的 IMG。
use super::{IMAGE_BUDGET, ImageLocation};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::File,
    os::unix::fs::FileExt,
    path::PathBuf,
    sync::{
        Arc, OnceLock, Weak,
        mpsc::{SyncSender, sync_channel},
    },
};

pub(super) struct Index(Vec<(u32, u32)>);

impl Index {
    /// 范围已经由 NPK 的 entry_bytes 验证。释放原包、重复路径和临时文件句柄。
    pub(super) fn new(entries: &[dnf_npk::Entry]) -> Self {
        Self(entries.iter().map(|e| (e.offset, e.length)).collect())
    }

    /// 以目录中的条目序号绑定同一份清单的路径和摘要。
    pub(super) fn entry(&self, location: &ImageLocation) -> Result<Entry> {
        let &(offset, length) = self
            .0
            .get(location.entry)
            .context("NPK entry index out of range")?;
        Ok(Entry {
            path: location.package.clone(),
            offset,
            length,
            sha256: location.sha256,
        })
    }
}

pub(super) struct Entry {
    path: PathBuf,
    offset: u32,
    length: u32,
    sha256: [u8; 32],
}

impl Entry {
    /// 正常读取和预读统一复核条目，截断、短读及同名替换都不能注入未校验的数据。
    fn read(&self) -> Result<Vec<u8>> {
        let file = File::open(&self.path).with_context(|| self.path.display().to_string())?;
        let mut raw = vec![0; self.length as usize];
        file.read_exact_at(&mut raw, u64::from(self.offset))?;
        ensure!(
            <[u8; 32]>::from(Sha256::digest(&raw)) == self.sha256,
            "IMG SHA256 mismatch: {} @{}",
            self.path.display(),
            self.offset
        );
        Ok(raw)
    }
}

type Data = OnceLock<Vec<u8>>;
struct Job(Entry, Weak<Data>);

#[derive(Default)]
pub(super) struct Prefetch {
    sender: Option<SyncSender<Job>>,
    pending: BTreeMap<String, (usize, Arc<Data>)>,
    bytes: usize,
    pub(super) hits: usize,
    pub(super) misses: usize,
}

impl Prefetch {
    /// 惰性创建一个有界工作队列。已被直接读取或已淘汰的请求在打开文件前取消。
    fn worker() -> Option<SyncSender<Job>> {
        let (tx, rx) = sync_channel::<Job>(64);
        std::thread::Builder::new()
            .name("image-read".into())
            .spawn(move || {
                for Job(entry, target) in rx {
                    if let Some(data) = target.upgrade()
                        && let Ok(raw) = entry.read()
                    {
                        let _ = data.set(raw);
                    }
                }
            })
            .ok()?;
        Some(tx)
    }

    /// 只预读即将使用的动画所引用的 IMG，队满时主线程继续执行。
    pub(super) fn enqueue(&mut self, name: String, entry: Entry) {
        let bytes = entry.length as usize;
        if self.bytes + bytes > IMAGE_BUDGET || self.pending.contains_key(&name) {
            return;
        }
        if self.sender.is_none() {
            self.sender = Self::worker();
        }
        let data = Arc::new(OnceLock::new());
        if let Some(sender) = &self.sender
            && sender.try_send(Job(entry, Arc::downgrade(&data))).is_ok()
        {
            self.bytes += bytes;
            self.pending.insert(name, (bytes, data));
        }
    }

    /// 缓存还未准备好时不等待排在前面的无关图片。当帧必须使用的内容走相同的校验入口。
    pub(super) fn read(&mut self, name: &str, entry: Entry) -> Result<Vec<u8>> {
        if let Some((size, data)) = self.pending.remove(name) {
            self.bytes -= size;
            if let Some(raw) = Arc::into_inner(data).and_then(OnceLock::into_inner) {
                self.hits += 1;
                return Ok(raw);
            }
        }
        self.misses += 1;
        entry.read()
    }

    /// 每轮缓存回收一起清除未使用的预读任务，避免旧地图占住预算。
    pub(super) fn clear(&mut self) {
        self.pending.clear();
        self.bytes = 0;
    }
}

/// 原始条目不依赖整个包的生命周期。命中预读后再次按需读，修改摘要与截断都必须失败。
#[test]
fn validated_ranges_and_prefetch() -> Result<()> {
    use std::time::{Duration, Instant};
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let bytes = std::fs::read(&path)?;
    let entry = || Entry {
        path: path.clone(),
        offset: 1,
        length: bytes.len() as u32 - 1,
        sha256: Sha256::digest(&bytes[1..]).into(),
    };
    let mut queue = Prefetch::default();
    queue.enqueue("img".into(), entry());
    queue.enqueue("img".into(), entry());
    assert_eq!(queue.bytes, bytes.len() - 1);
    let start = Instant::now();
    let data = &queue.pending["img"].1;
    while data.get().is_none() || Arc::strong_count(data) != 1 {
        ensure!(start.elapsed() < Duration::from_secs(5), "IMG 预读超时");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(queue.read("img", entry())?, &bytes[1..]);
    assert_eq!((queue.hits, queue.misses, queue.bytes), (1, 0, 0));
    assert_eq!(queue.read("img", entry())?, &bytes[1..]);
    let mut changed = entry();
    changed.sha256[0] ^= 1;
    assert!(queue.read("img", changed).is_err());
    let mut truncated = entry();
    truncated.length += 1;
    assert!(queue.read("img", truncated).is_err());
    queue.enqueue("img".into(), entry());
    queue.clear();
    assert_eq!(queue.bytes, 0);
    assert!(queue.pending.is_empty());
    Ok(())
}
