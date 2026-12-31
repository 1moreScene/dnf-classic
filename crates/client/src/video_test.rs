/// 真实 AVI 的时基、跨组定位、回放、越界以及截断输入共用客户端解码路径。
#[test]
fn class_change_video_clock() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Video");
    let bytes = std::fs::read(root.join("ClassChange1.avi"))?;
    let mut video = Video::open(bytes.clone())?;
    let first = video.sprite().pixels.clone();
    assert!(video.seek(33)? && Arc::ptr_eq(&first, &video.sprite().pixels));
    assert!(video.seek(34)? && !Arc::ptr_eq(&first, &video.sprite().pixels));
    let mut jumped = video.clone();
    for step in 2..=60 {
        assert!(video.seek(step * 1001 / 30 + 1)?);
    }
    assert!(jumped.seek(2003)?);
    assert_eq!(video.sprite().pixels, jumped.sprite().pixels);
    assert_ne!(*first, *jumped.sprite().pixels);
    let end =
        (video.frames.len() as u64 * 1000 * u64::from(video.scale)).div_ceil(video.rate.into());
    assert!(video.seek(end - 1)?);
    assert!(!video.seek(end)?);
    assert!(video.seek(0)?);
    assert_eq!(*first, *video.sprite().pixels);
    let mut corrupt = bytes;
    let first_packet = video.frames[0].clone();
    corrupt[first_packet.clone()].fill(0);
    assert!(Video::open(corrupt.clone()).is_err());
    corrupt.truncate(first_packet.start);
    assert!(Video::open(corrupt).is_err());
    Ok(())
}

/// 按 AVI 时基逐帧读取清单内的所有原片，包含 RIFF 后有额外字节的文件。
#[test]
#[ignore = "完整解码 23 段转职视频"]
fn class_change_video_all_frames() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("class-change-videos.json"))?)?;
    let files = manifest["files"].as_array().context("转职视频清单")?;
    assert_eq!(files.len(), 23);
    let mut total = 0;
    for entry in files {
        let mut video = Video::open(crate::assets::checked(&root, entry, "path")?)?;
        let frame_time = 1000 * u64::from(video.scale);
        let rate = u64::from(video.rate);
        for n in 0..video.frames.len() {
            assert!(video.seek((n as u64 * frame_time).div_ceil(rate))?);
            assert_eq!(video.next, n + 1);
            total += 1;
        }
        assert!(!video.seek((video.frames.len() as u64 * frame_time).div_ceil(rate))?);
    }
    assert_eq!(total, 15054);
    Ok(())
}
