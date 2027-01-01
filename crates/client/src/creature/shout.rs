//! CNBobo 与 CNVBobo 分别从战斗对象和城镇随行对象取得同一组 CRE 整数及台词。
use super::*;
use dnf_game::random::{INITIAL_GLOBAL_RANDOM_SEED, SeededRandom, next_time_random};
use dnf_protocol::chat::{CREATURE_MESSAGE_LIMIT, Channel};
use dnf_pvf::{equipment::CreatureSkillInfo, names::SlangList};

pub(super) struct Shout {
    prefix: String,
    durations: [u64; 2],
    interval: u64,
    bubble: u64,
    message: Option<Message>,
    random: SeededRandom,
}
struct Message {
    text: String,
    channel: Channel,
    start: u64,
    last: Option<u64>,
    duration: u64,
    blocked: bool,
}
impl Shout {
    /// 887C60、888360 以四个整数选择两档总时间、发送间隔和气泡预留时间。
    pub(super) fn load(
        assets: &Assets,
        info: &CreatureSkillInfo,
        species: u32,
    ) -> Result<Option<Self>> {
        if species != 20 {
            return Ok(None);
        }
        let [short, long, interval, reserve] = info.integers[..] else {
            anyhow::bail!("invalid Bobo timings")
        };
        anyhow::ensure!(
            short > 0 && long > 0 && interval > reserve && reserve >= 0 && info.texts.len() == 4,
            "invalid Bobo CRE"
        );
        let name = assets.script_text(info.name.as_ref().context("missing Bobo name")?)?;
        Ok(Some(Self {
            prefix: name,
            durations: [short as u64, long as u64],
            interval: interval as u64,
            bubble: (interval - reserve) as u64,
            message: None,
            random: SeededRandom {
                seed: INITIAL_GLOBAL_RANDOM_SEED,
            },
        }))
    }
}

impl Pet {
    /// 本机同模板换装时，待发喊话不得借用新宠物的 UID。
    pub(crate) fn owns_shout(&self, uid: u32) -> bool {
        self.shout.is_some() && self.equipment[1] == uid
    }

    /// A63B7D 在常规发言前检查宠物前缀。空正文取消；8879F0 和 887AE0 将控制符换为空格。
    pub(crate) fn submit_shout(
        &mut self,
        channel: Channel,
        text: &str,
        level: u8,
        now: u64,
    ) -> bool {
        let Some(shout) = &mut self.shout else {
            return false;
        };
        // A5B61A..A5B66F 对比名称原文和追加一个 D180D0 空格的形式。
        let Some(body) = text
            .strip_prefix(&shout.prefix)
            .and_then(|s| s.strip_prefix(':').or_else(|| s.strip_prefix(" :")))
        else {
            return false;
        };
        let text = body.replace(|c: char| c <= '\u{1f}', " ");
        shout.message = (!text.trim().is_empty()).then_some(Message {
            channel,
            text,
            start: now,
            last: None,
            duration: shout.durations[usize::from(i32::from(level) >= self.info.learn)],
            blocked: false,
        });
        true
    }

    /// A5952D 经各实例的 +10 设定发言气泡。波比使用间隔扣除预留时长的结果。
    pub(crate) fn say(&mut self, text: &str) {
        if let Some(shout) = &self.shout {
            self.balloon.show_for(text, shout.bubble);
        } else {
            self.balloon.show(text);
        }
    }

    /// 8880B0、888120 在超过时长才结束，间隔也要求严格大于。丢帧只发一次。
    pub(crate) fn advance_shout(
        &mut self,
        assets: &Assets,
        chat: &mut crate::game_ui::CNRDChatting,
        actor: u16,
        now: u64,
    ) -> Result<Option<Vec<u8>>> {
        let Some(shout) = &mut self.shout else {
            return Ok(None);
        };
        let Some(message) = &mut shout.message else {
            return Ok(None);
        };
        if now.saturating_sub(message.start) > message.duration {
            shout.message = None;
            return Ok(None);
        }
        if message
            .last
            .is_some_and(|last| now.saturating_sub(last) <= shout.interval)
        {
            return Ok(None);
        }
        if message.last.is_none() {
            // 887B78、887D59 的超长文本只由当前宠物随机回应一次，不经过频道。
            if message.text.encode_utf16().count() > CREATURE_MESSAGE_LIMIT {
                let choice = next_time_random(None, &mut shout.random, &mut || now as u32) as usize
                    % self.info.texts.len();
                self.balloon
                    .show_for(&assets.script_text(&self.info.texts[choice])?, shout.bubble);
                shout.message = None;
                return Ok(None);
            }
            // 8881EF、88830B 把上次发送时刻初始化为本帧时间减间隔。
            if now <= message.start {
                return Ok(None);
            }
            let words = SlangList::parse(&assets.pvf.read("etc/slanglist.etc")?)?;
            message.blocked = words.contains(&message.text);
        }
        message.last = Some(now);
        if message.blocked {
            chat.system_notice_color(
                31,
                assets.strings.getStr(0x119)?.to_owned(),
                Some(0xff9bc8e6u32.to_le_bytes()),
            );
            return Ok(None);
        }
        Ok(message.channel.creature_message(actor, &message.text).ok())
    }
}

#[cfg(test)]
#[path = "shout_test.rs"]
mod tests;
