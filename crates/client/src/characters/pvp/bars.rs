//! A54433 → A529B0。普通决斗频道的八席条位与角色头顶姓名各自绘制。
pub(super) mod tournament;
use super::*;
use crate::game_ui::PlayerStatus;
use party::{BASE, PlayerBar};

const TEAM: &str = "interface/pvp_ongamenet.img";

/// A52D4C 的八个位置。个人战连续使用，分队战的两行各自推进。
struct Positions {
    first_group: Option<u8>,
    used: [i32; 2],
}

impl Positions {
    const FIRST_Y: i32 = 4;
    const ROW: i32 = 35;
    const COLUMN: i32 = 160;
    /// A52E68 观察者和擂台待战者固定红队在上，参战者自己所在队在上。
    fn new(room: &PvpRoomInfo, local: u16, observer: bool) -> Result<Self> {
        let first_group = if room.team_battle() {
            Some(if observer {
                0
            } else {
                room.group(local).context("missing PVP viewer")?
            })
        } else {
            None
        };
        Ok(Self {
            first_group,
            used: [0; 2],
        })
    }

    /// A52E58 按实际绘制人数取格，空位、未到达的用户及观察席不占位置。
    fn take(&mut self, group: u8) -> [i32; 2] {
        let row = usize::from(self.first_group.is_some_and(|first| first != group));
        let index = self.used[row] + 4 * row as i32;
        self.used[row] += 1;
        [4 + Self::COLUMN * (index % 4), Self::FIRST_Y + Self::ROW * (index / 4)]
    }
}

impl DungeonScene {
    /// 按模式选取当轮出战者或全体队员，返回血条、计时器占用的额外行高供聊天栏避让。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_pvp_bars(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        local: &PlayerStatus<'_>,
        characters: &BTreeMap<u16, Character>,
        record: Option<&PvpRecord>,
        now: u64,
    ) -> Result<i32> {
        let room = self.pvp_room().context("missing PVP battle roster")?;
        if room.practice() || matches!(room.state.mode, 1 | 2) {
            return self.draw_tournament_bars(scene, assets, font, local, characters, record, now);
        }
        let [right_edge, extra_height] = self.draw_classic_bars(scene, assets, font, local, characters, record)?;
        // 时钟与团队余命共用一个位置。先登记占位，随后状态图标和聊天命中区都按实际下沿排列。
        if scene.touch_controls {
            let image = match room.state.mode {
                4 if self.pvp_started() => Some((DEATHMATCH, 0)),
                3 | 4 => None,
                _ if self.pvp_remaining().is_some() => Some((TIME, 12)),
                _ => None,
            };
            let counter = if let Some((path, frame)) = image {
                let sprite = assets.sprite(path, frame)?;
                Some([sprite.width as i32, sprite.height as i32])
            } else {
                None
            };
            let bottom = Positions::FIRST_Y + extra_height + Positions::ROW;
            scene.place_classic_duel_toolbar(right_edge, bottom, counter)?;
            if let Some((x, _)) = self.survival_panel() {
                // 沿用 A414C0 的滑动进度。收起只露 Info 页签，展开位于两手之间，复活数字暂时优先。
                let right = crate::town::VIEW_WIDTH + scene.right_offset();
                let width = assets.sprite(DEATHMATCH, 3)?.width as i32;
                let closed = right - crate::dungeon::pvp::SURVIVAL_TAB[0];
                let open = (crate::town::VIEW_WIDTH - width) / 2;
                let left = if self.pvp_revive_digit().is_some() {
                    closed
                } else {
                    closed - (614 - x) * (closed - open) / (614 - 444)
                };
                scene.touch_pvp_info = Some([left, scene.touch_pvp_bottom.max(111)]);
            }
            // A48E59 的复活数字与聊天同时出现，预留其左缘并避开团队余命。
            if self.pvp_revive_digit().is_some() {
                scene.touch_pvp_revival = Some([282, scene.touch_status_top.max(116)]);
            }
        }
        Ok(extra_height)
    }

    /// A529B0 的八席从可见画幅左上角排列，返回实际占用的列右缘和额外行高。
    fn draw_classic_bars(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        local: &PlayerStatus<'_>,
        characters: &BTreeMap<u16, Character>,
        record: Option<&PvpRecord>,
    ) -> Result<[i32; 2]> {
        let room = self.pvp_room().context("missing PVP battle roster")?;
        let observer = self.pvp_bar_observer(local.actor_id);
        let focus = self.pvp_camera_target().map(|target| target.actor_id);
        let mut positions = Positions::new(room, local.actor_id, observer)?;
        let mut extra_height = 0;
        let left = scene.screen_view().left;
        let mut right_edge = left;
        for &s in &room.seats.changes {
            if s.actor == EMPTY || s.observer() {
                continue;
            }
            let Some(who) = characters.get(&s.actor) else {
                continue;
            };
            let remote;
            let status = if s.actor == local.actor_id {
                local
            } else {
                let Some(member) = self.member_status(s.actor) else {
                    continue;
                };
                remote = member;
                &remote
            };
            let group = s.group().context("invalid PVP group")?;
            let [x, y] = positions.take(group);
            let x = left + x;
            right_edge = right_edge.max(x + Positions::COLUMN - 4);
            extra_height = extra_height.max(y - Positions::FIRST_Y);
            let bar = PlayerBar::new(usize::from(s.seat), [x, y], 121);
            let team = positions.first_group.is_some() && group < 2;
            let frame = 22 + 2 * i32::from(group);
            // A52F10 先画半透明外框，A5300D 再给头像套对应组号的小框。
            if team {
                let border = layout::image(
                    scene,
                    assets,
                    &format!("{}-team", bar.key),
                    TEAM,
                    frame,
                    [x - 3, y - 3],
                )?;
                scene.set_alpha(border, 150)?;
            }
            bar.background(scene, assets)?;
            if team {
                layout::image(
                    scene,
                    assets,
                    &format!("{}-portrait", bar.key),
                    BASE,
                    178 + i32::from(group),
                    [x + 1, y + 1],
                )?;
            }
            bar.face(scene, assets, who, s.actor, true)?;
            if observer && focus == Some(s.actor) {
                layout::additive_image(
                    scene,
                    assets,
                    &format!("{}-focus", bar.key),
                    BASE,
                    175,
                    [x + 1, y + 1],
                )?;
            }
            if status.hp.dead {
                layout::image(
                    scene,
                    assets,
                    &format!("{}-dead", bar.key),
                    BASE,
                    91,
                    [x + 2, y + 2],
                )?;
            }
            bar.gauges(scene, assets, status.gauges()?)?;
            // A533DF 观察时用真实席号图。普通视角由 56D680、56D6D0 分别按像素宽度居中。
            let dx = if observer {
                layout::image(
                    scene,
                    assets,
                    &format!("{}-seat", bar.key),
                    TEAM,
                    i32::from(s.seat),
                    [x + 26, y - 3],
                )?;
                26
            } else {
                let rank = record
                    .filter(|_| s.actor == local.actor_id)
                    .map_or(i32::from(who.pvp_grade), PvpRecord::sprite_index);
                draw_rank(scene, assets, &bar.key, rank, [x + 43, y - 2])?;
                49
            };
            bar.name(scene, assets, font, &who.name, s.actor, dx, 88, 1)?;
        }
        Ok([right_edge, extra_height])
    }
}

/// 56D680、56D6D0 分别依据段位图和外发光的像素宽度居中。
fn draw_rank(
    scene: &mut Scene,
    assets: &mut Assets,
    key: &str,
    rank: i32,
    [x, y]: [i32; 2],
) -> Result<()> {
    for (suffix, path) in [
        ("rank", "interface/pvp_ranksmall.img"),
        ("glow", "interface/pvp_ranksmallglow.img"),
    ] {
        let width = assets.sprite(path, rank)?.width as i32;
        layout::image(
            scene,
            assets,
            &format!("{key}-{suffix}"),
            path,
            rank,
            [x - width / 2, y],
        )?;
    }
    Ok(())
}
