//! 首段 PCM 随索引登记。剩余采样和换曲由后台线程预读，设备回调只消费混音块。
use super::{Pcm, wave_from};
use crate::assets::checked_file;
use anyhow::{Context, Result, ensure};
use bytes::Bytes;
use dnf_pvf::FileBytes;
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Debug)]
pub(crate) struct Track {
    root: PathBuf,
    record: serde_json::Value,
}

impl Track {
    /// 保留启动时完整的清单校验，但不持有已扫描的文件、映射或压缩数据。
    pub(crate) fn index(root: &Path, record: &serde_json::Value) -> Result<Self> {
        checked_file(root, record, "path")?;
        Ok(Self {
            root: root.to_owned(),
            record: record.clone(),
        })
    }

    /// 换曲时独立校验将要播放的快照，同曲延续和循环不重开文件。
    pub(crate) fn open(&self) -> Result<FileBytes> {
        checked_file(&self.root, &self.record, "path")
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Sample {
    path: Arc<PathBuf>,
    offset: u32,
    bytes: usize,
    digest: [u8; 32],
    pub(crate) head: Pcm,
    pub(crate) frames: usize,
    pub(crate) onset: usize,
}

impl Sample {
    /// 整包摘要已通过，沿用原 WAV 格式检查，单独保存条目摘要以防再次打开时正文改变。
    pub(crate) fn index(path: Arc<PathBuf>, offset: u32, raw: Bytes) -> Result<Self> {
        // 覆盖实测慢读的 79 ms，预留一个以上的 10 ms 混音块。属于缓存策略，不改变播放时间。
        // 先查数字静音再截取，武器跳过静音与普通声音共享同一份前缀。
        // Android 实测音频服务会成批取走约 91 ms，起音另覆盖这次突发，给文件线程留下完整时间。
        let guard = super::super::RATE as usize / 10;
        #[cfg(target_os = "android")]
        let guard = guard * 2;
        let (pcm,frames) = if raw.starts_with(b"OggS") {
            super::effect_vorbis::decode(&raw, Some(guard))?
        } else {
            let pcm = wave_from(&raw, |data| raw.slice_ref(data))?;
            let frames = pcm.len();
            (pcm, frames)
        };
        let onset = pcm.onset();
        let end = frames.min(onset.saturating_add(guard));
        let head = match pcm {
            Pcm::Unsigned8(b) => Pcm::Unsigned8(Bytes::copy_from_slice(&b[..end])),
            Pcm::Stereo16(b) => Pcm::Stereo16(b),
            Pcm::Signed16(b) => Pcm::Signed16(Bytes::copy_from_slice(&b[..end * 2])),
            Pcm::Unsigned8HalfRate(b) => {
                // 奇数帧依赖后一采样，另留一个原始采样作为插值边界。
                let n = (end.div_ceil(2) + 1).min(b.len());
                Pcm::Unsigned8HalfRate(Bytes::copy_from_slice(&b[..n]))
            }
        };
        Ok(Self {
            path,
            offset,
            bytes: raw.len(),
            digest: Sha256::digest(raw).into(),
            head,
            frames,
            onset,
        })
    }

    /// 只读取本条 WAV，PCM 切片与原始字节共用分配，离开缓存后由播放槽独立持有。
    pub(crate) fn read(&self) -> Result<Pcm> {
        let mut file =
            File::open(self.path.as_ref()).with_context(|| self.path.display().to_string())?;
        file.seek(SeekFrom::Start(u64::from(self.offset)))?;
        let mut data = vec![0; self.bytes];
        file.read_exact(&mut data)?;
        ensure!(
            <[u8; 32]>::from(Sha256::digest(&data)) == self.digest,
            "WAV 摘要不一致 {} @{}",
            self.path.display(),
            self.offset
        );
        let data = Bytes::from(data);
        if data.starts_with(b"OggS") {
            return super::effect_vorbis::decode(&data, None).map(|v|v.0);
        }
        wave_from(&data, |pcm| data.slice_ref(pcm))
    }
}

#[derive(Default)]
pub(crate) struct Cache {
    entries: VecDeque<([u8; 32], usize, Pcm)>,
    bytes: usize,
}

impl Cache {
    /// 与压缩 IMG 采用相同的 8 MiB 独立预算。按整条 WAV 分配计费，过大的样本只由当前声音持有。
    pub(crate) fn get(&mut self, sample: &Sample) -> Result<Pcm> {
        self.get_with_budget(sample, 8 * 1024 * 1024)
    }

    /// 相同正文的别名共用样本，最近播放的放在队尾，读取失败不改变已有缓存。
    fn get_with_budget(&mut self, sample: &Sample, budget: usize) -> Result<Pcm> {
        if let Some(i) = self
            .entries
            .iter()
            .rposition(|entry| entry.0 == sample.digest)
        {
            let entry = self.entries.remove(i).expect("已找到的声音缓存");
            let pcm = entry.2.clone();
            self.entries.push_back(entry);
            return Ok(pcm);
        }
        let pcm = sample.read()?;
        // 压缩样本按实际展开的双声道内存计费，不能占用 WAV 预算之外的空间。
        let bytes = match &pcm {
            Pcm::Stereo16(data) => data.len(),
            _ => sample.bytes,
        };
        if bytes <= budget {
            while self.bytes > budget - bytes {
                let (_, size, _) = self.entries.pop_front().expect("缓存字节与条目对应");
                self.bytes -= size;
            }
            self.entries
                .push_back((sample.digest, bytes, pcm.clone()));
            self.bytes += bytes;
        }
        Ok(pcm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::database::wave;

    /// 读取安装版清单，不依赖旧的磁盘位置或完整来源包。
    fn fixture() -> Result<(PathBuf, serde_json::Value)> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let raw = std::fs::read(root.join("audio-resources.json"))?;
        Ok((root, serde_json::from_slice(&raw)?))
    }

    /// 独立读取原 WAV 与按范围读取的样本必须逐点一致，覆盖缓存命中、淘汰和在播引用。
    #[test]
    fn bounded_samples_match_archive() -> Result<()> {
        let (root, manifest) = fixture()?;
        let mut cache = Cache::default();
        let mut sources = Vec::new();
        for record in manifest["packages"].as_array().unwrap() {
            let path = Arc::new(root.join(record["path"].as_str().unwrap()));
            let mut pack = dnf_npk::Archive::open(path.as_ref())?;
            for i in 0..pack.entries().len() {
                let raw = Bytes::from(pack.read_entry(i)?);
                let source = Sample::index(path.clone(), pack.entries()[i].offset, raw.clone())?;
                let expected = wave(&raw)?;
                let actual = cache.get(&source)?;
                assert_eq!(actual.len(), expected.len());
                assert_eq!(actual.onset(), expected.onset());
                assert!((0..actual.len()).all(|j| actual.sample(j) == expected.sample(j)));
                if sources.iter().all(|s: &Sample| s.digest != source.digest) {
                    sources.push(source);
                }
            }
        }
        sources.sort_by_key(|s| s.bytes);
        let [a, b, c, ..] = sources.as_slice() else {
            anyhow::bail!("缺少不同样本")
        };
        let mut cache = Cache::default();
        let budget = a.bytes + c.bytes;
        let playing = cache.get_with_budget(a, budget)?;
        cache.get_with_budget(b, budget)?;
        cache.get_with_budget(&a.clone(), budget)?;
        assert_eq!(cache.entries.len(), 2);
        cache.get_with_budget(c, budget)?;
        assert_eq!(cache.entries.len(), 2);
        assert_eq!(cache.entries.front().unwrap().0, a.digest);
        assert_eq!(cache.bytes, budget);
        let mut changed = b.clone();
        changed.offset += 1;
        assert!(cache.get_with_budget(&changed, budget).is_err());
        assert_eq!(cache.bytes, budget);
        // 重新读入 b 时 a 被淘汰，仍在播放的切片继续有效。
        cache.get_with_budget(b, budget)?;
        assert!(cache.entries.iter().all(|e| e.0 != a.digest));
        let original = a.read()?;
        assert!((0..playing.len()).all(|i| playing.sample(i) == original.sample(i)));
        let mut small = Cache::default();
        assert_eq!(small.get_with_budget(a, a.bytes - 1)?.len(), original.len());
        assert_eq!(small.bytes, 0);
        Ok(())
    }

    /// 音乐在登记和播放时都检查归档摘要，失败不会把损坏文件交给解码器。
    #[test]
    fn current_music_only() -> Result<()> {
        let (root, manifest) = fixture()?;
        let record = &manifest["music"][0];
        let mut track = Track::index(&root, record)?;
        let data = track.open()?;
        assert!(data.starts_with(b"OggS"));
        track.record["sha256"] = serde_json::json!("invalid");
        assert!(Track::index(&root, &track.record).is_err());
        assert!(track.open().is_err());
        Ok(())
    }
}
