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
