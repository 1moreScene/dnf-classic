//! CNUser 状态 5 跨越 143 → 144 → 258，只有城镇的本机虚拟角色管理 +228 计时器。
use super::*;
use dnf_protocol::guild::power::{
    ASSAULT_GHOST, REVIVAL_ASSAULT_PLAYER, REVIVAL_DELAY, RevivalAssaultReply,
};

/// 4B2ABF 与 4B74A6 的 0x7530 是未获应答时的重试间隔，复活期限由服务器决定。
const RETRY_MS: u64 = 0x7530;

#[derive(Default)]
pub(super) struct RevivalTimer {
    stage: u8,
    deadline: Option<u64>,
    shown: u64,
}

impl RevivalTimer {
    /// 首次进幽灵状态和超时都发空命令。倒计时到零不自行清除状态。
    fn advance(&mut self, now: u64) -> bool {
        if self.stage != 0 && self.deadline.is_none_or(|t| t > now) {
            return false;
        }
        self.stage = self.stage.saturating_add(1);
        self.deadline = Some(now.saturating_add(RETRY_MS));
        true
    }

    /// 40FC30 仅按拒绝码 22 重设秒数，成功与其他拒绝均不代替通知 145。
    fn reply(&mut self, now: u64, response: RevivalAssaultReply) {
        if self.stage != 0
            && let RevivalAssaultReply::Denied {
                code: REVIVAL_DELAY,
                seconds,
            } = response
        {
            self.deadline = (seconds != 0).then(|| now.saturating_add(u64::from(seconds) * 1000));
            self.stage = self.stage.saturating_add(1);
        }
    }

    /// A4D77D..A4D8AE 取整秒再加一。显示只在秒数或状态改变时更新。
    fn seconds(&self, now: u64) -> u64 {
        if self.stage == 2 {
            self.deadline.unwrap_or(now).saturating_sub(now) / 1000 + 1
        } else {
            0
        }
    }
}

impl PartyUi {
    /// 143 和 USER_STATE 的 5 共用状态；对方消失或复活时也要撤掉右键拦截。
    pub(super) fn set_ghost(&mut self, actor: u16, id: u16, state: u8) -> bool {
        if state == ASSAULT_GHOST {
            if id == actor || self.menu.is_some_and(|(target, _)| target == id) {
                self.menu = None;
            }
            self.invitations
                .retain(|(i, _)| id != actor && i.source != id);
            self.ghosts.insert(id)
        } else {
            if id == actor {
                self.revival = RevivalTimer::default();
            }
            self.ghosts.remove(&id)
        }
    }

    /// A72E93、A72EA7 双方均可阻止街上角色菜单。
    pub(super) fn ghost_interaction(&self, local: u16, target: u16) -> bool {
        self.ghosts.contains(&local) || self.ghosts.contains(&target)
    }
}

impl CharacterFlow {
    /// 使用与城镇相同的会话时钟；结束战斗换图的第一帧不能带上旧图的累计时间。
    fn revival_clock(&self, scene: &Scene) -> u64 {
        if self
            .town
            .as_ref()
            .is_some_and(|town| town.map_path == scene.path)
        {
            self.session_elapsed.wrapping_add(scene.elapsed_ms)
        } else {
            self.session_elapsed
        }
    }

    /// 158 可能在角色刚复活后到达，忽略失效应答，不能重新把活人设为幽灵。
    pub(super) fn receive_revival(&mut self, scene: &Scene, frame: &Frame) -> Result<bool> {
        if frame.kind != 1 || frame.opcode != REVIVAL_ASSAULT_PLAYER {
            return Ok(false);
        }
        let now = self.revival_clock(scene);
        self.party
            .revival
            .reply(now, RevivalAssaultReply::parse(&frame.body)?);
        self.dirty = true;
        Ok(true)
    }

    /// 4B2A10 和 4B743E 只在城镇实例就绪后启动轮询并取消键盘、鼠标和触屏位移。
    pub(in crate::characters) fn tick_revival(&mut self, scene: &Scene) -> Result<bool> {
        if self.state.page != Page::Town
            || !self
                .town
                .as_ref()
                .is_some_and(|t| self.party.ghosts.contains(&t.entry.actor_id))
        {
            return Ok(false);
        }
        let now = self.revival_clock(scene);
        let timer = &mut self.party.revival;
        if timer.advance(now) {
            if let Some(net) = &self.network {
                net.requests
                    .send(Request::Battle(REVIVAL_ASSAULT_PLAYER, Vec::new()))
                    .context("突袭复活请求队列已关闭")?;
            }
            self.dirty = true;
        }
        let shown = timer.seconds(now);
        if timer.shown != shown {
            timer.shown = shown;
            self.dirty = true;
        }
        Ok(true)
    }

    /// A4D77D 原界面在 320,380 居中；宽屏偏移由公共界面画布完成。
    pub(in crate::characters) fn draw_revival(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        if self.state.page != Page::Town
            || !self
                .town
                .as_ref()
                .is_some_and(|t| self.party.ghosts.contains(&t.entry.actor_id))
        {
            return Ok(());
        }
        scene.audio.select_bgm(4, Some("M_TOWN_GHOST"));
        let timer = &self.party.revival;
        let text = match timer.stage {
            0 | 1 => assets.strings.getStr(19048)?.to_owned(),
            2 => format!("{}{}", timer.shown, assets.strings.getStr(19049)?),
            _ => assets.strings.getStr(19050)?.to_owned(),
        };
        let width = font.width(&text)?;
        crate::layout::text(
            scene,
            assets,
            font,
            "assault-revival",
            &text,
            [320 - width / 2, 380, width, 0],
            [255; 4],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A4D77D 三段提示、原文取整、到时再问及迟到的应答均不替代 145。
    #[test]
    fn assault_ghost_timer() {
        let mut timer = RevivalTimer::default();
        let wait = RevivalAssaultReply::Denied {
            code: REVIVAL_DELAY,
            seconds: 7,
        };
        timer.reply(100, wait);
        assert_eq!(timer.stage, 0);
        assert!(timer.advance(100));
        assert_eq!(timer.stage, 1);
        assert!(!timer.advance(200));
        timer.reply(200, wait);
        assert_eq!(timer.seconds(200), 8);
        assert_eq!(timer.seconds(201), 7);
        assert_eq!(timer.seconds(7199), 1);
        assert!(timer.advance(7200));
        assert_eq!(timer.stage, 3);
        timer.reply(7201, RevivalAssaultReply::Ready);
        assert!(!timer.advance(7201));
        assert!(timer.advance(37200));
    }
}
