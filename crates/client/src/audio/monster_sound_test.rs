//! 对象延迟请求走实际 AudioTagDatabase 与混音器，覆盖同号异域、取消和换房。
use super::*;

/// 4BDD19 安排 5000 毫秒后播放，4CAE3D 停止自己的零组，不影响另一只怪物。
#[test]
fn delayed_entry() -> Result<()> {
    let mut audio = AudioProcessor::open(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../dnf-client"
    )))?;
    let mut scene = SceneAudio::default();
    let ids = [[0x211, 1], [0x212, 1]];
    for id in ids {
        scene.delayed_object_sound(id, 320, 0, "R_GOBLIN_TALK", 5000);
    }
    scene.object_sound_group(ids[0], 320, 0, None);
    for command in scene.drain() {
        audio.apply(command)?;
    }
    assert!(audio.voices.is_empty());
    assert_eq!(audio.pending.len(), 1);
    assert_eq!(audio.pending[0].1.group, Group::Object(0x02120001, 0));
    assert_eq!(audio.pending[0].0, u64::from(RATE) * 5);
    let mut block = vec![[0.; 2]; RATE as usize];
    for _ in 0..5 {
        audio.mix(&mut block)?;
        assert!(block.iter().flatten().all(|sample| *sample == 0.));
    }
    audio.mix(&mut block)?;
    assert!(block.iter().flatten().any(|sample| sample.abs() > 0.001));
    scene.delayed_object_sound(ids[1], 320, 0, "R_GOBLIN_TALK", 5000);
    for command in scene.drain() {
        audio.apply(command)?;
    }
    audio.apply(Command::StopObjects)?;
    assert!(audio.pending.is_empty() && audio.voices.is_empty());
    Ok(())
}

/// 同图清场只发一次注销。首见、零组延迟及子物件循环均随本体停止，同号异域的另一只保留。
#[test]
fn clear_monster_audio_by_identity() -> Result<()> {
    let mut audio = AudioProcessor::open(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../dnf-client"
    )))?;
    let mut scene = SceneAudio::default();
    let [one, other] = [[0x211, 1], [0x212, 1]];
    for id in [one, other] {
        scene.delayed_object_sound(id, 320, 0, "R_GOBLIN_TALK", 5000);
        scene.boss_appear(id, Some("PETER_MEET"));
        scene.map_object(
            Some(id),
            7,
            320,
            dnf_game::action::Command::Sound("B_FIRE_COLUMN_LOOP".into()),
        );
    }
    for command in scene.drain() {
        audio.apply(command)?;
    }
    let active = |audio: &AudioProcessor, id| {
        let owner = SceneAudio::apc_owner(id);
        [
            Group::Object(owner, 0),
            Group::BossAppear(id),
            Group::Passive(owner, 7, 0x1e83),
        ]
        .map(|group| {
            audio.voices.iter().any(|v| v.request.group == group)
                || audio.pending.iter().any(|(_, r)| r.group == group)
        })
    };
    assert_eq!(active(&audio, one), [true; 3]);
    assert_eq!(active(&audio, other), [true; 3]);
    scene.stop_monster(one);
    let commands = scene.drain();
    assert_eq!(commands, [Command::StopMonster(one)]);
    for command in commands {
        audio.apply(command)?;
    }
    assert_eq!(active(&audio, one), [false; 3]);
    assert_eq!(active(&audio, other), [true; 3]);
    audio.apply(Command::StopMonster(other))?;
    audio.mix(&mut vec![[0.; 2]; RATE as usize * 6])?;
    assert!(audio.pending.is_empty() && audio.voices.is_empty());
    Ok(())
}
