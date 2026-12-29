//! 7CC8E0 检查房间中是否还有别的斗志机器人，4498C0 和 449910 使用无对象的第十组。
use super::{Command, SceneAudio};
use anyhow::{Context, Result};
use dnf_game::dungeon::battle::FightingSpiritAudio;

impl SceneAudio {
    /// 929320 首次查询 gunner.sd 的 float。549760 改变当前场景的倍率，不修改玩家保存的音量。
    pub(crate) fn fighting_spirit(
        &mut self,
        a: &dnf_pvf::Archive,
        count: usize,
        events: &[FightingSpiritAudio],
    ) -> Result<()> {
        if self.spirit_count == count && events.is_empty() {
            return Ok(());
        }
        if count != 0 && self.spirit_rate.is_none() {
            let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?;
            self.spirit_rate = Some(
                *sd.floats
                    .get("lfs volume rate")
                    .context("missing lfs volume rate")?,
            );
        }
        // 7CC8E0 在执行播放与注销时各查一次，不能按帧末数量合并两个不同实例。
        let mut released = false;
        for event in events {
            match event {
                FightingSpiritAudio::Start => {
                    self.room_loop(10, Some("FINALSPIRIT"));
                }
                FightingSpiritAudio::Release { last } => {
                    if *last {
                        self.room_loop(10, None);
                    }
                    self.commands.push(Command::MusicRate(1.));
                    released = true;
                }
            }
        }
        if count != 0 && (self.spirit_count == 0 || released) {
            self.commands.push(Command::MusicRate(
                self.spirit_rate.context("missing spirit rate")?,
            ));
        }
        self.spirit_count = count;
        Ok(())
    }
}

/// 组 10 只在首台出现时启动。两台交叠时不重新播放，最后一台退出复原原地图的音量和游标。
#[test]
fn mechanic_spirit_audio() -> Result<()> {
    use super::{
        AudioProcessor, Group, RATE, Volume,
        database::{Kind, Pcm},
    };
    use FightingSpiritAudio::{Release, Start};
    use std::path::Path;
    let stop = Release { last: true };
    let overlap = Release { last: false };
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let archive = dnf_pvf::Archive::open(root.join("Script.pvf"), &Default::default())?;
    let mut mixer = AudioProcessor::open(root)?;
    let mut scene = SceneAudio::default();
    let tag = &mixer.tags["FINALSPIRIT"];
    let Kind::Effect(sample) = &tag.kind else {
        anyhow::bail!("missing original effect")
    };
    assert!(matches!(sample.head, Pcm::Stereo16(_)));
    assert!(sample.frames > sample.head.len());
    let initial = Volume {
        effects: 100,
        music: 81,
    };
    mixer.apply(Command::Volume(initial))?;
    let mut frame = vec![[0.; 2]; RATE as usize];
    let mut cursor = 0;
    let mut audible = false;
    // 接到 16h 的观察席先在 7CCD20 调整音量，不能代替机体控制席 7CCAF0 的进入事件。
    scene.fighting_spirit(&archive, 1, &[])?;
    for command in scene.drain() {
        mixer.apply(command)?;
    }
    assert!(mixer.voices.is_empty());
    for (count, events) in [
        (1, &[Start][..]),
        (2, &[]),
        (2, &[]),
        (1, &[overlap]),
        (0, &[stop]),
    ] {
        scene.fighting_spirit(&archive, count, events)?;
        for command in scene.drain() {
            mixer.apply(command)?;
        }
        assert_eq!(mixer.volume, initial);
        assert_eq!(
            mixer.music_rate,
            if count == 0 {
                1.
            } else {
                scene.spirit_rate.unwrap()
            }
        );
        let mut playing = mixer
            .voices
            .iter()
            .filter(|v| v.request.group == Group::Room(10));
        if count == 0 {
            assert!(playing.next().is_none());
            break;
        }
        assert_eq!(playing.next().context("missing voice")?.cursor, cursor);
        assert!(playing.next().is_none());
        mixer.mix(&mut frame)?;
        audible |= frame.iter().any(|v| v[0] != 0. || v[1] != 0.);
        cursor += frame.len();
    }
    assert!(audible);
    scene.spirit_rate = Some(0.5);
    for (count, events) in [(2, &[][..]), (1, &[overlap]), (0, &[stop])] {
        scene.fighting_spirit(&archive, count, events)?;
        for command in scene.drain() {
            mixer.apply(command)?;
        }
        assert!(mixer.voices.is_empty());
        assert_eq!(mixer.music_rate, if count == 0 { 1. } else { 0.5 });
    }
    // 同一帧注销最后一台并重新登记，观察席不能留下上一台的组 10。
    scene.fighting_spirit(&archive, 1, &[Start])?;
    scene.fighting_spirit(&archive, 1, &[stop])?;
    for command in scene.drain() {
        mixer.apply(command)?;
    }
    assert_eq!(mixer.music_rate, 0.5);
    assert!(mixer.voices.is_empty());
    // 新控制席启动另一台时保留先停后播的顺序，游标从零开始。
    scene.fighting_spirit(&archive, 1, &[Start, stop, Start])?;
    for command in scene.drain() {
        mixer.apply(command)?;
    }
    assert_eq!(mixer.voices.len(), 1);
    assert_eq!(mixer.voices[0].cursor, 0);
    scene.stop_objects();
    for command in scene.drain() {
        mixer.apply(command)?;
    }
    assert_eq!(mixer.music_rate, 1.);
    assert_eq!(mixer.volume, initial);
    assert!(mixer.voices.is_empty());
    Ok(())
}
