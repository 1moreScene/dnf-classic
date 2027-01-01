//! 用实际音效、混音时钟和场景继承复现领主死亡后或回城仍反复播放初见语音的问题。
use super::*;

/// 打开与设备相同的音效声明和已挂载的样本，固定延迟抽样。
fn mixer() -> Result<AudioProcessor> {
    let mut audio = AudioProcessor::open(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../dnf-client"
    )))?;
    audio.random = AudioRandom(0);
    let tag = &audio.tags["PETER_MEET"];
    assert_eq!(
        (tag.loop_delay, tag.loop_range, tag.loop_times),
        (25000, 6000, 0)
    );
    Ok(audio)
}

/// 消费本帧按顺序排入的声音和停组命令。
fn submit(audio: &mut AudioProcessor, scene: &mut SceneAudio) -> Result<()> {
    for command in scene.drain() {
        audio.apply(command)?;
    }
    Ok(())
}

/// 通过真实采样推进到初见声结束，确认已根据 XML 再次安排下一轮。
fn wait_for_repeat(audio: &mut AudioProcessor) -> Result<()> {
    let frames = audio.voices[0].frames;
    let mut block = vec![[0.; 2]; frames];
    audio.mix(&mut block)?;
    assert!(block.iter().flatten().any(|sample| sample.abs() > 0.001));
    assert!(audio.voices.is_empty());
    assert!(!audio.pending.is_empty());
    for (at, _) in &audio.pending {
        assert!((19 * u64::from(RATE)..31 * u64::from(RATE)).contains(&(at - audio.frame)));
    }
    Ok(())
}

/// 跨过可能的最长循环间隔，防止只停掉播放槽而延迟队列仍会重新出声。
fn silent_after_deadline(audio: &mut AudioProcessor) -> Result<()> {
    let mut block = vec![[0.; 2]; RATE as usize];
    for _ in 0..32 {
        audio.mix(&mut block)?;
        assert!(block.iter().flatten().all(|v| *v == 0.));
    }
    assert!(audio.pending.is_empty() && audio.voices.is_empty());
    Ok(())
}

/// 同号异域的两个领主独立停声。播放中、已经排队及下一轮开始三种情形都保留单次死亡声。
#[test]
fn piper_sound_death_and_repeat() -> Result<()> {
    let mut audio = mixer()?;
    let mut scene = SceneAudio::default();
    let [first, second] = [[0x211, 10000], [0x212, 10000]];
    for id in [first, second] {
        scene.boss_appear(id, Some("PETER_MEET"));
    }
    submit(&mut audio, &mut scene)?;
    assert_eq!(audio.voices.len(), 2);
    assert!(audio.voices.iter().all(|v| v.x.is_none()));
    scene.boss_appear(first, None);
    submit(&mut audio, &mut scene)?;
    assert_eq!(audio.voices.len(), 1);
    assert_eq!(audio.voices[0].request.group, Group::BossAppear(second));
    wait_for_repeat(&mut audio)?;
    let delay = (audio.pending[0].0 - audio.frame) as usize;
    audio.mix(&mut vec![[0.; 2]; delay + 1])?;
    assert_eq!(audio.voices.len(), 1);
    assert_eq!(audio.voices[0].request.group, Group::BossAppear(second));
    scene.boss_appear(second, None);
    scene.boss_appear(first, Some("PETER_MEET"));
    submit(&mut audio, &mut scene)?;
    wait_for_repeat(&mut audio)?;
    scene.boss_appear(first, None);
    scene.object_sound_group(first, 439, -1, Some("PETER_DIE"));
    submit(&mut audio, &mut scene)?;
    assert!(audio.pending.is_empty());
    assert_eq!(audio.voices.len(), 1);
    let mut death = vec![[0.; 2]; audio.voices[0].frames];
    audio.mix(&mut death)?;
    assert!(death.iter().flatten().any(|sample| sample.abs() > 0.001));
    silent_after_deadline(&mut audio)
}

/// 同图重绘与换音乐保留进度。换房、回城、重建对象都清掉已排队和未派发的初见声，保留界面点击。
#[test]
fn piper_sound_map_and_town() -> Result<()> {
    let mut audio = mixer()?;
    let mut room = SceneAudio::default();
    room.map.path = "map/villigeoftemptation/b6416.map".into();
    room.map.room = Some([0, 0]);
    let id = [0x211, 10000];
    for next_room in [Some([0, 1]), None] {
        room.boss_appear(id, Some("PETER_MEET"));
        submit(&mut audio, &mut room)?;
        wait_for_repeat(&mut audio)?;
        audio.change_bgm(&[], 0)?;
        assert_eq!(audio.pending.len(), 1);
        room.boss_appear([0x211, 10001], Some("PETER_MEET"));
        room.play("CLICK_BUTTON2");
        let mut redraw = SceneAudio::default();
        redraw.map = room.map.clone();
        redraw.inherit(&mut room);
        assert_eq!(redraw.commands.len(), 2);
        let mut next = SceneAudio::default();
        next.map.room = next_room;
        next.map.path = if next_room.is_some() {
            room.map.path.clone()
        } else {
            "town".into()
        };
        next.inherit(&mut redraw);
        assert!(
            matches!(next.commands.as_slice(), [Command::Play { group: Group::Interface, tag, .. }] if tag == "CLICK_BUTTON2")
        );
        audio.enter_scene(&next.stage, next.listener, true)?;
        silent_after_deadline(&mut audio)?;
        room.boss_appear(id, Some("PETER_MEET"));
        submit(&mut audio, &mut room)?;
        assert_eq!(audio.voices.len(), 1);
        audio.enter_scene(&next.stage, next.listener, true)?;
        assert!(audio.voices.is_empty());
    }
    room.boss_appear(id, Some("PETER_MEET"));
    submit(&mut audio, &mut room)?;
    wait_for_repeat(&mut audio)?;
    audio.apply(Command::StopObjects)?;
    silent_after_deadline(&mut audio)
}
