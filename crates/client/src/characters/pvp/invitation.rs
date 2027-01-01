//! CNRDPVPWarRoomInviteWindow（窗口 59）。按角色编号保存邀请状态，滚动不改变接收人。
use super::*;
use std::collections::BTreeSet;

const ROWS: usize = 9;

#[derive(Default)]
pub(super) struct InviteWindow {
    actors: Vec<u16>,
    sent: BTreeSet<u16>,
    pub(super) first: usize,
}

impl Lobby {
    /// 从当前频道的完整席位快照提取占用名单，观察者也已入房。
    fn seated(rooms: &[PvpRoomInfo]) -> BTreeSet<u16> {
        rooms
            .iter()
            .flat_map(|room| room.seats.changes.iter().map(|s| s.actor))
            .collect()
    }

    /// A23C71 从邀请人所在席位反查房间，拒绝已开战或本人已入房的请求。
    pub(in crate::characters) fn inviting_room(&self, actor: u16) -> Option<&PvpRoomInfo> {
        if !self.showing_panel() || self.room.is_some() {
            return None;
        }
        self.rooms
            .iter()
            .find(|r| r.state.state == 1 && r.seat(actor).is_some())
    }
}

impl CharacterFlow {
    /// 房间名册更新后剔除已入座的角色，避免每次绘制都遍历所有房间。
    pub(in crate::characters) fn prune_pvp_candidates(&mut self) {
        if let Some(window) = &mut self.pvp.invite {
            let seated = Lobby::seated(&self.pvp.rooms);
            window
                .actors
                .retain(|id| self.party.characters.contains_key(id) && !seated.contains(id));
            window.first = window.first.min(window.actors.len().saturating_sub(ROWS));
        }
    }

    /// A9BAAB、A9BB2E 检查准备和空位，A2E31B 按与本人段位的差距排列候选者。
    pub(super) fn open_pvp_invites(&mut self, assets: &Assets) -> Result<()> {
        let Some(room) = self.pvp.current() else {
            return Ok(());
        };
        let local = self.active.as_ref().context("missing actor")?.actor_id;
        let index = room.seat(local).context("missing PVP seat")?;
        let message = if !room.seats.changes.iter().any(|s| s.team == OPEN) {
            Some(25033)
        } else if index != room.state.host as usize && self.pvp.ready[index] {
            Some(3526)
        } else {
            let seated = Lobby::seated(&self.pvp.rooms);
            let mut actors: Vec<_> = self
                .party
                .characters
                .keys()
                .copied()
                .filter(|id| !seated.contains(id) && !self.party.busy.contains(id))
                .collect();
            if actors.is_empty() {
                Some(448)
            } else {
                let rank = self
                    .party
                    .characters
                    .get(&local)
                    .context("missing local character")?
                    .pvp_grade;
                actors.sort_by_key(|id| self.party.characters[id].pvp_grade.abs_diff(rank));
                self.pvp.invite = Some(InviteWindow {
                    actors,
                    ..Default::default()
                });
                None
            }
        };
        if let Some(key) = message {
            self.game_ui
                .chatting
                .system_notice(23, assets.strings.getStr(key)?.into());
        }
        self.dirty = true;
        Ok(())
    }

    /// A2DBE7 在当前窗口标记已发送行，A2DC0C 用实际角色编号发送类型 2。
    pub(super) fn pvp_invite_action(&mut self, name: &str) -> Result<()> {
        if name == "close" {
            self.pvp.invite = None;
        } else if let Some(id) = name.strip_prefix("invite-player:") {
            let id = id.parse::<u16>()?;
            if let Some(window) = &mut self.pvp.invite
                && window.actors.contains(&id)
                && self.party.characters.contains_key(&id)
                && !self.pvp.rooms.iter().any(|room| room.seat(id).is_some())
                && window.sent.insert(id)
            {
                self.send(Request::Party(dnf_protocol::party::Command::InvitePvp(id)))?;
            }
        }
        self.dirty = true;
        Ok(())
    }

    /// A2D730、A2DE50、A2E180 使用 139 号底图，绘制九行头像、段位、角色名、职业和邀请按钮。
    pub(super) fn draw_pvp_invites(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &InviteWindow,
    ) -> Result<()> {
        draw_invites(
            scene,
            assets,
            font,
            &self.party.characters,
            &window.actors,
            &window.sent,
            window.first,
            "pvp",
        )
    }
}

/// 窗口 59 在模块 4 和 6 共享九行显示及滚动位置，按钮所属模块决定请求种类。
pub(in crate::characters) fn draw_invites(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    characters: &BTreeMap<u16, Character>,
    actors: &[u16],
    sent: &BTreeSet<u16>,
    first: usize,
    prefix: &str,
) -> Result<()> {
    // A2DEAD、A2DF25 的关闭和邀请按钮共用 PVP.img。
    let add_button = |scene: &mut Scene, assets: &mut Assets, name: &str, frames, pos| {
        scene.add_control(
            Control::new(
                format!("{prefix}:{name}"),
                pos,
                P::Button(Button {
                    path: IMG.into(),
                    frames,
                }),
            )?,
            assets,
        )
    };
    let [x, y] = [80, 80];
    scene.begin_modal();
    layout::image(scene, assets, "pvp-invitation", IMG, 139, [x, y])?;
    add_button(scene, assets, "close", [52, 53, 54, 52], [x + 128, y + 218])?;

    let maximum = actors.len().saturating_sub(ROWS);
    let first = first.min(maximum);
    if maximum > 0 {
        layout::vertical_scroll(
            scene,
            assets,
            &format!("{prefix}:invite-scroll"),
            [x + 6, y + 37, 296, 180],
            maximum.try_into()?,
            first,
        )?;
    }
    for (row, &id) in actors.iter().skip(first).take(ROWS).enumerate() {
        let Some(who) = characters.get(&id) else {
            continue;
        };
        let top = y + 35 + row as i32 * 20;
        party::PartyUi::face(
            scene,
            assets,
            who,
            &format!("pvp-invite-face-{id}"),
            [x + 9, top + 1, 16, 16],
            true,
        )?;
        let grade = i32::from(who.pvp_grade);
        layout::additive_image(
            scene,
            assets,
            &format!("pvp-invite-glow-{id}"),
            "interface/pvp_ranksmallglow.img",
            grade,
            [x + 28, top],
        )?;
        layout::image(
            scene,
            assets,
            &format!("pvp-invite-rank-{id}"),
            "interface/pvp_ranksmall.img",
            grade,
            [x + 28, top],
        )?;
        let rank = assets.sprite("interface/pvp_ranksmall.img", grade)?;
        let name_x = 61.max(28 + rank.trim[0] + rank.width as i32 + 3);
        layout::text(
            scene,
            assets,
            font,
            &format!("pvp-invite-name-{id}"),
            &who.name,
            [x + name_x, top + 4, (166 - name_x).max(0), 13],
            [255; 4],
        )?;
        let job = assets.job_title(who)?;
        layout::text(
            scene,
            assets,
            font,
            &format!("pvp-invite-job-{id}"),
            &job,
            [x + 166, top + 4, 83, 13],
            [133, 214, 202, 255],
        )?;
        let pos = [x + 249, top];
        if sent.contains(&id) {
            layout::image(scene, assets, &format!("pvp-invited-{id}"), IMG, 143, pos)?;
        } else {
            add_button(
                scene,
                assets,
                &format!("invite-player:{id}"),
                [140, 141, 142, 143],
                pos,
            )?;
        }
    }
    Ok(())
}
