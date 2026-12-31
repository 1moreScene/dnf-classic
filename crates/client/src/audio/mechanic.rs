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

#[cfg(test)]
include!("mechanic_test.rs");
