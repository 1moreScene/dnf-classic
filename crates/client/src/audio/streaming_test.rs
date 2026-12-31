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
