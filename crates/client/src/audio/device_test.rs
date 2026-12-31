pub(super) static SIGNAL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 以 48 kHz 回调读完一块，检查预混数量、欠载恢复及关闭时的唤醒。
#[test]
fn refill_after_consumption() -> Result<()> {
    let (blocks, rx) = mpsc::sync_channel(2);
    let (refill, slots) = mpsc::sync_channel(2);
    let rate = 48_000;
    let mut source = Resampler::new(rx, refill, rate);
    let block = [[1.; 2]; RATE as usize / 100];
    blocks.send(block)?;
    for i in 0..rate / 100 {
        let sample = source.read(rate);
        if i > 1 {
            assert_eq!(sample, [1.; 2]);
        }
    }
    assert_eq!(slots.try_iter().count(), 1);
    for _ in 0..rate / 100 {
        assert_eq!(source.read(rate), [0.; 2]);
    }
    assert_eq!(slots.try_iter().count(), 1);
    blocks.send(block)?;
    assert_eq!(source.read(rate), [1.; 2]);
    assert_eq!(slots.try_iter().count(), 1);
    drop(source);
    assert_eq!(slots.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    Ok(())
}

/// 用实测的 48 kHz / 1024 帧请求模拟连续两次回调，期间不调度混音线程。
#[test]
fn android_burst_preserves_clock() -> Result<()> {
    check_bursts(ANDROID_RATE, 1024, ANDROID_BLOCKS)
}

/// 模拟不同路由的回调长短，另用旧版两块缓冲复现 1024 帧请求中的断点。
#[test]
fn ios_callback_sizes() -> Result<()> {
    let (tx, rx) = mpsc::sync_channel(2);
    let (refill, _slots) = mpsc::sync_channel(2);
    let rate = u64::from(ANDROID_RATE);
    let mut old = Resampler::new(rx, refill, rate);
    old.reserve = true;
    for _ in 0..2 {
        tx.try_send([[0.5; 2]; RATE as usize / 100])?;
    }
    for _ in 0..1024 {
        old.read(rate);
    }
    assert_eq!(old.missing, 64);
    for rate in [RATE, ANDROID_RATE] {
        for frames in [256, 512, 1024, 2048, 2180] {
            check_bursts(rate, frames, mobile_blocks(frames, rate))?;
        }
    }
    Ok(())
}

/// 每两次回调后再补齐空位，验证一秒内所有块的消耗、左右声道和跨块相位。
fn check_bursts(rate: u32, frames: usize, capacity: usize) -> Result<()> {
    let (tx, rx) = mpsc::sync_channel(capacity);
    let (refill, slots) = mpsc::sync_channel(capacity);
    let total = rate as usize;
    let rate = u64::from(rate);
    let mut audio = Resampler::new(rx, refill, rate);
    audio.reserve = true;
    audio.queued = capacity;
    audio.capacity = capacity;
    let block = [[0.5, -0.25]; RATE as usize / 100];
    for _ in 0..capacity {
        tx.try_send(block)?;
    }
    let mut consumed = 0;
    let mut out = 0;
    while out < total {
        audio.callback_size(frames, rate as u32);
        assert_eq!(audio.target, capacity);
        audio.callback_size(frames / 2, rate as u32);
        assert_eq!(audio.target, capacity);
        for _ in 0..(2 * frames).min(total - out) {
            let value = audio.read(rate);
            if out > 1 {
                assert_eq!(value, block[0]);
            }
            out += 1;
        }
        for () in slots.try_iter() {
            consumed += 1;
            tx.try_send(block)?;
        }
    }
    assert_eq!(audio.missing, 0);
    assert_eq!(consumed, 100);
    assert_eq!(audio.index, block.len());
    assert_eq!(audio.clock.phase, rate);
    Ok(())
}

/// 在 48 kHz 上模拟满幅到静音、恢复成反相满幅及边界期间再次中断。
#[test]
fn mobile_interruption_edges() {
    let mut edge = Boundary::default();
    let mut last = 0.;
    for (sample, count) in [(1., 96), (0., 12), (-1., 96), (0., 96), (1., 96)] {
        for _ in 0..count {
            let [l, r] = edge.process([sample, -sample], sample != 0., 48000);
            assert_eq!(l, -r);
            assert!((last - l).abs() <= 2. / 48. + f32::EPSILON);
            last = l;
        }
        if count >= 48 {
            assert_eq!(last, sample);
        }
    }
}

/// 真实欠载只扩充有限的预混队列，稳定一秒逐步退回，不长期增加按键延迟。
#[test]
fn mobile_adaptive_prebuffer() -> Result<()> {
    let (_tx, rx) = mpsc::sync_channel(6);
    let (refill, slots) = mpsc::sync_channel(6);
    let mut source = Resampler::new(rx, refill, 48000);
    source.capacity = 6;
    source.reserve = true;
    source.callback_size(512, 48000);
    assert_eq!(slots.try_iter().count(), 4);
    for _ in 0..4 {
        source.read(48000);
        source.adjust_after_callback(512, 48000);
        source.record(512, 0.);
    }
    assert_eq!(slots.try_iter().count(), 2);
    assert_eq!(source.extra, 2);
    for _ in 0..2 {
        source.adjust_after_callback(48000, 48000);
    }
    assert_eq!(source.extra, 0);
    assert_eq!(source.target, 4);
    Ok(())
}

/// 保存重采样结果的信号标志，测试运行时向设备交付静音。
fn sample_silent_device(l: f32, r: f32) -> (f32, f32) {
    if l.abs().max(r.abs()) > 0.00001 {
        SIGNAL.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    (0., 0.)
}
