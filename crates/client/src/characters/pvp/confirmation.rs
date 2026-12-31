//! 房间列表的参战人员窗口与房主请出玩家确认。
use crate::global::window::SetEnableControl;
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Confirmation {
    Join { room: u16, host: u16 },
    Kick { room: u16, actor: u16 },
}

impl Lobby {
    /// 只在确认窗口中将回车交给主按钮。
    pub(in crate::characters) fn confirming(&self) -> bool {
        self.confirmation.is_some()
    }

    /// 房号与房主同时匹配才可继续使用打开时的选择。
    fn preview(&self, id: u16, host: u16) -> Option<&PvpRoomInfo> {
        self.rooms.iter().find(|r| {
            r.state.room == id
                && r.seats
                    .changes
                    .get(usize::from(r.state.host))
                    .is_some_and(|s| s.actor == host)
        })
    }

    /// A2F0FC…A2F133 每帧检查比赛状态和空位，满员时仍允许查看名单。
    fn joinable(room: &PvpRoomInfo) -> bool {
        room.state.state == 1
            && room.state.mode != 5
            && room
                .seats
                .changes
                .iter()
                .any(|s| s.actor == EMPTY && s.team == OPEN)
    }
}

impl CharacterFlow {
    /// 9B448D…9B44BE 重新按角色编号查找席位，禁止按旧席号移走后来者。
    fn kick_seat(&self, id: u16, actor: u16) -> Option<u8> {
        let local = self.active.as_ref()?.actor_id;
        let room = self.pvp.current()?;
        if local == actor
            || room.state.room != id
            || room.state.state != 1
            || room.seat(local)? != usize::from(room.state.host)
        {
            return None;
        }
        Some(room.seat(actor)? as u8)
    }

    /// 列表刷新、退席和房主变化都可使旧确认失效。
    pub(super) fn validate_confirmation(&mut self) {
        let valid = match self.pvp.confirmation {
            Some(Confirmation::Join { room, host }) => {
                self.pvp.room.is_none() && self.pvp.preview(room, host).is_some()
            }
            Some(Confirmation::Kick { room, actor }) => self.kick_seat(room, actor).is_some(),
            None => true,
        };
        if !valid {
            self.pvp.confirmation = None;
        }
    }

    /// A2F157 口令入口只在点击参加后打开；9B44B8 确认请出时使用 FE。
    pub(super) fn pvp_confirm_action(&mut self, name: &str) -> Result<()> {
        if matches!(name, "close" | "cancel" | "prompt-close") {
            self.pvp.confirmation = None;
        } else if name == "accept" {
            match self.pvp.confirmation {
                Some(Confirmation::Join { room, host }) => {
                    let Some(info) = self.pvp.preview(room, host).filter(|r| Lobby::joinable(r))
                    else {
                        return Ok(());
                    };
                    if info.password {
                        self.pvp.form = Some(Form {
                            join: Some(room),
                            ..Default::default()
                        });
                    } else {
                        self.send_pvp(Command::Join {
                            room,
                            password: String::new(),
                        })?;
                    }
                }
                Some(Confirmation::Kick { room, actor }) => {
                    if let Some(seat) = self.kick_seat(room, actor) {
                        self.send_pvp(Command::Seat(seat, CLOSED))?;
                    }
                }
                None => {}
            }
            self.pvp.confirmation = None;
        }
        Ok(())
    }

    /// A2F030、A2F340 和 9B44E0。复用公共窗口、头像、字体及确认按钮。
    pub(super) fn draw_confirmation(
        &self,
        prompt: Confirmation,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        let (generation, rect) = match prompt {
            Confirmation::Join { room, host } => {
                let info = self
                    .pvp
                    .preview(room, host)
                    .context("missing room preview")?;
                let title = assets.strings.getStr(21531)?.to_owned();
                let rect = crate::dialog::frame(
                    scene,
                    assets,
                    font,
                    &title,
                    [21, 13],
                    "pvp:prompt-close",
                )?;
                let [x, y, w, h] = rect;
                for seat in &info.seats.changes {
                    let i = seat.seat;
                    let left = x + 9;
                    let top = y + 8 + 17 * i32::from(i);
                    layout::image(
                        scene,
                        assets,
                        &format!("pvp-slot-{i}"),
                        COMMUNITY,
                        45,
                        [left, top],
                    )?;
                    if seat.team == CLOSED {
                        layout::image(
                            scene,
                            assets,
                            &format!("pvp-closed-{i}"),
                            COMMUNITY,
                            48,
                            [left, top],
                        )?;
                    } else if let Some(who) = self.party.characters.get(&seat.actor) {
                        party::PartyUi::face(
                            scene,
                            assets,
                            who,
                            &format!("pvp-face-{i}"),
                            [left, top, 16, 16],
                            true,
                        )?;
                        if matches!(seat.team, 1 | 2) {
                            let team = i32::from(seat.team - 1);
                            layout::image(
                                scene,
                                assets,
                                &format!("pvp-team-{i}"),
                                COMMUNITY,
                                89 + team,
                                [left, top],
                            )?;
                            layout::image(
                                scene,
                                assets,
                                &format!("pvp-side-{i}"),
                                COMMUNITY,
                                389 + team,
                                [left + 17, top],
                            )?;
                        }
                        // A2F4B1…A2F4FB。普通决斗频道单独绘制段位、姓名和职业。
                        let grade = i32::from(who.pvp_grade);
                        let rank = "interface/pvp_ranksmall.img";
                        let sprite = assets.sprite(rank, grade)?;
                        let name_x = 36.max(42 + sprite.trim[0] + sprite.width as i32 + 3);
                        layout::additive_image(
                            scene,
                            assets,
                            &format!("pvp-preview-glow-{i}"),
                            "interface/pvp_ranksmallglow.img",
                            grade,
                            [left + 42, top],
                        )?;
                        layout::image(
                            scene,
                            assets,
                            &format!("pvp-preview-rank-{i}"),
                            rank,
                            grade,
                            [left + 42, top],
                        )?;
                        layout::text(
                            scene,
                            assets,
                            font,
                            &format!("pvp-member-{i}"),
                            &who.name,
                            [left + name_x, top + 3, (161 - name_x).max(0), 13],
                            [255; 4],
                        )?;
                        let job = assets.job_title(who)?;
                        layout::text(
                            scene,
                            assets,
                            font,
                            &format!("pvp-preview-job-{i}"),
                            &job,
                            [left + 161, top + 3, w - 170, 13],
                            [133, 214, 202, 255],
                        )?;
                    }
                }
                let button = layout::numbered_button(
                    scene,
                    assets,
                    font,
                    "pvp:accept",
                    21530,
                    [x + (w - 56) / 2, y + h - 23],
                    12,
                )?;
                SetEnableControl(scene, button, !(!Lobby::joinable(info)))?;
                ((u64::from(room) << 16) | u64::from(host), rect)
            }
            Confirmation::Kick { actor, .. } => {
                let who = self
                    .party
                    .characters
                    .get(&actor)
                    .context("missing kick target")?;
                let msg = assets.strings.getStr(1175)?.replacen("%s", &who.name, 1);
                let lines = layout::lines(font, &msg, 144)?;
                let title = assets.strings.getStr(21080)?.to_owned();
                let rect = crate::dialog::frame(
                    scene,
                    assets,
                    font,
                    &title,
                    [14, lines.len() as i32 + 5],
                    "pvp:prompt-close",
                )?;
                let [x, y, _, h] = rect;
                for (i, line) in lines.iter().enumerate() {
                    layout::text(
                        scene,
                        assets,
                        font,
                        &format!("pvp-question-{i}"),
                        line,
                        [x + 10, y + 18 + 13 * i as i32, 144, 13],
                        [255; 4],
                    )?;
                }
                layout::numbered_button(
                    scene,
                    assets,
                    font,
                    "pvp:accept",
                    21400,
                    [x + 29, y + h - 23],
                    12,
                )?;
                layout::numbered_button(
                    scene,
                    assets,
                    font,
                    "pvp:cancel",
                    21401,
                    [x + 98, y + h - 23],
                    12,
                )?;
                (u64::from(actor), rect)
            }
        };
        scene.register_window(scene.id(scene.modal_start)?, generation, rect, [0; 4], true)
    }
}
