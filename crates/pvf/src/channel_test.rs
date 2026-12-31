use super::*;
/// 完整处理原频道表和缓存，区分规则里的地下城与推荐表里的地下城。
#[test]
fn citris_channels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    if !root.join("Script.pvf").is_file() {
        return Ok(());
    }
    let archive = Archive::open(root.join("Script.pvf"), &Default::default())?;
    let script = Script::load(&archive)?;
    assert!(gm_senders(&archive, "first")?.is_empty());
    assert!(gm_senders(&archive, "cain")?.is_empty());
    assert_eq!(gm_senders(&archive, "seria")?.len(), 1);
    assert_eq!(script.servers.len(), 11);
    assert_eq!(script.dungeons.len(), 7);
    assert_eq!(script.recommendations.len(), 13);
    let first = script.channel(0, 1)?;
    let next = script.channel(0, 10)?;
    assert!(script.channel(0, 2).is_err());
    assert_eq!(script.clear_rate(first, 1), 10);
    assert_eq!(script.clear_rate(first, 3), 0);
    assert!(script.recommendations[&next.tag].indices.contains(&1));
    assert_eq!(script.clear_rate(next, 1), 0);
    assert_eq!(script.clear_rate(next, 3), 5);
    assert_eq!(script.clear_rate(next, 1000), 5);
    let path = root.join("ChannelScript.pvf");
    if path.is_file() {
        let bytes = std::fs::read(path)?;
        let file = ChannelScriptFile::read(&bytes)?;
        assert_eq!(file.write()?, bytes);
        let cached = Script::parse(file.text(), &archive.read(RECOMMEND)?)?;
        assert_eq!(cached.servers.keys().copied().collect::<Vec<_>>(), vec![3]);
        assert!(ChannelScriptFile::read(&bytes[..bytes.len() - 1]).is_err());
    }
    Ok(())
}

/// 通道行少列、结束标签缺失、重复编号与倒置等级都不能进入正式索引。
#[test]
fn invalid_channels() {
    for raw in [
        "[server] 1 1 [/server]",
        "[server] 1",
        "[server] 1 [/server] [server] 1 [/server]",
    ] {
        assert!(Script::parse(raw.as_bytes(), b"").is_err());
    }
    assert!(Script::parse(b"", b"[channel] tag 9 1 [/channel]").is_err());
}
