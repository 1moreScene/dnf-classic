//! 90cn 对战框使用 800 × 43 的原画布。保留原席号，只有显示位置随换人、观察和画幅变化。
use super::*;
use crate::{dungeon::pvp::REVISION, game_ui::GaugeValue, scene::ControlId};

const ROSTER: &str = "interface2/pvp/pvp_tournament02/pvp_tournament02.img";
// 精简包第 9、10、11 帧是原图 17、18、19。左右 HP 槽各有阶梯形外沿，MP 共用一帧。
const MAIN_HP: [i32; 2] = [9, 10];
const MAIN_MP: i32 = 11;

/// 原图 14“申请出战”。通知 125 翻转后沿用同一张图片和原有闪动节奏。
fn request_label(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    [cx, y]: [i32; 2],
    registered_at: Option<u64>,
) -> Result<()> {
    let width = assets.sprite(ROSTER, 8)?.width as i32;
    let id = layout::image(scene, assets, name, ROSTER, 8, [cx - width / 2, y])?;
    if let Some(now) = registered_at {
        let phase = crate::animation::triangle_phase(now, 400)?;
        scene.set_alpha(id, (150 + 105 * phase / 400) as u8)?;
    }
    Ok(())
}

/// 仅改变槽体横向尺寸，左右两侧分别读取原图。
fn scaled(
    scene: &mut Scene,
    assets: &mut Assets,
    key: &str,
    frame: i32,
    at: [i32; 2],
    scale: f32,
) -> Result<ControlId> {
    let image = layout::image(scene, assets, key, ROSTER, frame, at)?;
    if scale != 1. {
        scene.set_image_scale(image, [0; 2], [scale, 1.])?;
    }
    Ok(image)
}

struct Fighter<'a> {
    seat: PvpSeatInfo,
    who: &'a Character,
    gauges: [GaugeValue; 2],
    dead: bool,
    rank: Option<i32>,
    focus: bool,
}

/// 对应一张头像与同一席的血蓝槽。相对血槽左上角排版昵称、段位、预约与保护位置。
struct Slot {
    face: [i32; 4],
    hp: [i32; 4],
    right: bool,
    main: bool,
}

impl Slot {
    /// 原框第 0 帧裁剪偏移 (6,2)。两侧头像孔各 43 × 33，血槽与蓝槽同宽，中隔四行框线。
    fn main(
        scene: &mut Scene,
        assets: &mut Assets,
        key: &str,
        origin: [i32; 2],
        half: i32,
        right: bool,
        group: u8,
    ) -> Result<Self> {
        let [x, y] = origin;
        let side = i32::from(right);
        let scale = half as f32 / 400.;
        let project = |v: i32| (v * half + 200) / 400;
        // 原图 10、11 的竖边在最左，12、13 的竖边在最右，始终朝向对应头像外缘。
        let banner = 5 - i32::from(group) + side * 2;
        let bw = project(assets.sprite(ROSTER, banner)?.width as i32);
        let bx = if right { 2 * half - bw } else { 0 };
        scaled(
            scene,
            assets,
            &format!("{key}-team"),
            banner,
            [x + bx, y],
            scale,
        )?;
        let frame = scaled(
            scene,
            assets,
            &format!("{key}-background"),
            0,
            origin,
            scale,
        )?;
        scene.set_image_clip(frame, Some([side * half, 0, half, 43]))?;
        let span = |a, b| {
            if right {
                [x + half * 2 - project(b), project(b) - project(a)]
            } else {
                [x + project(a), project(b) - project(a)]
            }
        };
        let [fx, fw] = span(10, 53);
        let [hx, hw] = span(57, 349);
        Ok(Self {
            face: [fx, y + 6, fw, 33],
            hp: [hx, y + 11, hw, 17],
            right,
            main: true,
        })
    }

    /// 原图 44、51 分别带左、右头像框，139 像素的槽朝向画面中心。按实际人数等宽收窄。
    fn member(
        scene: &mut Scene,
        assets: &mut Assets,
        key: &str,
        [x, y]: [i32; 2],
        width: i32,
        right: bool,
    ) -> Result<Self> {
        let frame = if right { 23 } else { 16 };
        let source = assets.sprite(ROSTER, frame)?.width as i32;
        scaled(
            scene,
            assets,
            &format!("{key}-background"),
            frame,
            [x, y],
            width as f32 / source as f32,
        )?;
        let span = |a, b| {
            let start = (a * width + source / 2) / source;
            let end = (b * width + source / 2) / source;
            [if right { x + width - end } else { x + start }, end - start]
        };
        let [fx, fw] = span(2, 41);
        let [hx, hw] = span(42, 181);
        Ok(Self {
            face: [fx, y + 2, fw, 30],
            hp: [hx, y + 16, hw, 9],
            right,
            main: false,
        })
    }

    /// 在实色层上按角色当前数值相向裁剪，阶梯形 HP 和下方独立的 MP 分别按各自上限计算。
    fn gauge(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        key: &str,
        value: GaugeValue,
        mp: bool,
    ) -> Result<()> {
        let [x, y, w, h] = self.hp;
        let frame = if self.main {
            if mp {
                MAIN_MP
            } else {
                MAIN_HP[usize::from(self.right)]
            }
        } else {
            19 + 2 * i32::from(self.right) + i32::from(mp)
        };
        let sprite = assets.sprite(ROSTER, frame)?;
        let scale = w as f32 / sprite.width as f32;
        let height = sprite.height as i32;
        let field = if mp { "mp" } else { "hp" };
        let top = if mp {
            y + h + if self.main { 4 } else { 0 }
        } else {
            y
        };
        let id = scaled(
            scene,
            assets,
            &format!("{key}-{field}"),
            frame,
            [x, top],
            scale,
        )?;
        let extent = value.extent(w);
        let left = if self.right { w - extent } else { 0 };
        scene.set_image_clip(id, Some([left, 0, extent, height]))
    }

    /// 按各保护点的血槽比例定位。倒地固定在下沿，单独重置浮空时也不换边。
    fn markers(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        key: &str,
        actor: u16,
    ) -> Result<()> {
        let Some(&markers) = scene.pvp_protection.get(&actor) else {
            return Ok(());
        };
        let [x, y, width, height] = self.hp;
        let fill = assets.sprite(ROSTER, MAIN_HP[usize::from(self.right)])?;
        for ((name, frame), point) in [("air", 9), ("down", 8), ("standing", 7)]
            .into_iter()
            .zip(markers)
        {
            let Some(point) = point else { continue };
            // 与血槽使用同一个像素截断入口，避免由比例倒算和二次取整带来的偏移。
            let extent = point.extent(width);
            let tip = if self.right { width - extent } else { extent };
            let sprite = assets.sprite(REVISION, frame)?;
            // 沿实际血槽轮廓找上沿，跨过阶梯时三角尖端仍对齐同一列。
            let col = tip.min(width - 1) as usize * fill.width / width as usize;
            let top = if frame == 8 {
                y + height
            } else {
                y + fill
                    .pixels
                    .chunks_exact(fill.width)
                    .position(|line| line[col][3] != 0)
                    .unwrap_or(0) as i32
            };
            let at = [
                x + tip - sprite.width as i32 / 2,
                top - sprite.height as i32,
            ];
            layout::image(
                scene,
                assets,
                &format!("{key}-protection-{name}"),
                REVISION,
                frame,
                at,
            )?;
        }
        Ok(())
    }

    /// 两种槽复用真实装备头像和姓名绘制。观察席号、死亡标记和跟随框只随所属角色移动。
    fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        bar: &PlayerBar,
        f: &Fighter<'_>,
        show_title: bool,
    ) -> Result<()> {
        let key = &bar.key;
        let [fx, fy, fw, fh] = self.face;
        let [x, y, w, _] = self.hp;
        let group = f.seat.group().context("missing PVP group")?;
        let portrait = if self.main { 3 } else { 18 } - i32::from(group);
        let source = assets.sprite(ROSTER, portrait)?.width as f32;
        scaled(
            scene,
            assets,
            &format!("{key}-portrait"),
            portrait,
            [fx, fy],
            fw as f32 / source,
        )?;
        party::PartyUi::character_face(
            scene,
            assets,
            f.who,
            &format!("{key}-face"),
            self.face,
            self.main && self.right,
        )?;
        if f.focus {
            let id = layout::additive_image(
                scene,
                assets,
                &format!("{key}-focus"),
                ROSTER,
                25,
                [fx, fy],
            )?;
            scene.set_image_scale(id, [0; 2], [fw as f32 / 39., fh as f32 / 30.])?;
        }
        if f.dead {
            let frame = if self.main {
                13
            } else if fw < 37 {
                12
            } else {
                24
            };
            let sprite = assets.sprite(ROSTER, frame)?;
            let pos = [
                fx + (fw - sprite.width as i32) / 2,
                fy + (fh - sprite.height as i32) / 2,
            ];
            layout::image(scene, assets, &format!("{key}-dead"), ROSTER, frame, pos)?;
        }
        self.gauge(scene, assets, key, f.gauges[0], false)?;
        self.gauge(scene, assets, key, f.gauges[1], true)?;
        if self.main {
            // 粗血条的高边靠头像，只在这里轮换姓名和实际转职名，不显示段位、光效或席号。
            let title;
            let text = if show_title {
                title = assets.job_title(f.who)?;
                &title
            } else {
                &f.who.name
            };
            // 文字左右沿用头像孔与框线之间的四像素边距。
            let inset = 4;
            bar.name(
                scene,
                assets,
                font,
                text,
                f.seat.actor,
                inset,
                (w - 2 * inset) as u16,
                if self.right { 2 } else { 0 },
            )?;
            return self.markers(scene, assets, key, f.seat.actor);
        }
        let name_y = y - 16;
        let badge = if let Some(rank) = f.rank {
            let width = assets.sprite("interface/pvp_ranksmall.img", rank)?.width as i32;
            draw_rank(scene, assets, key, rank, [x + width / 2, name_y - 2])?;
            width
        } else {
            let frame = i32::from(f.seat.seat);
            let sprite = assets.sprite(TEAM, frame)?;
            let width = sprite.width as i32;
            let [tx, ty] = sprite.trim;
            layout::image(
                scene,
                assets,
                &format!("{key}-seat"),
                TEAM,
                frame,
                [x - tx, name_y - ty],
            )?;
            width
        };
        bar.name(
            scene,
            assets,
            font,
            &f.who.name,
            f.seat.actor,
            badge,
            (w - badge).max(0) as u16,
            1,
        )?;
        Ok(())
    }
}

impl DungeonScene {
    /// 两人组队和擂台出战席使用主槽，多人组队只绘制各自的小槽。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_tournament_bars(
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
        let observer = self.pvp_bar_observer(local.actor_id);
        let focus = self.pvp_camera_target().map(|target| target.actor_id);
        // 待战、阵亡仍有本队。只有真正的观察席没有所属队，固定按红左蓝右排。
        let first = room.group(local.actor_id).filter(|&g| g < 2).unwrap_or(0);
        let mut sides = [Vec::new(), Vec::new()];
        // 擂台所有视角只画当轮出战席。多人组队按入场名册判断，死亡和观察者都不改变布局。
        let relay = room.state.mode == 2;
        let main_pair = room.practice() || relay
            || room
                .seats
                .changes
                .iter()
                .filter(|s| s.actor != EMPTY && !s.observer())
                .count()
                == 2;
        for &seat in &room.seats.changes {
            if seat.actor == EMPTY || seat.observer() || (relay && !self.pvp_turn_mark(seat.seat)) {
                continue;
            }
            let Some(who) = characters.get(&seat.actor) else {
                continue;
            };
            let member;
            let status = if seat.actor == local.actor_id {
                local
            } else {
                let Some(remote) = self.member_status(seat.actor) else {
                    continue;
                };
                member = remote;
                &member
            };
            let group = seat
                .group()
                .filter(|n| *n < 2)
                .context("invalid PVP side")?;
            let rank = (!main_pair && !observer).then(|| {
                record
                    .filter(|_| seat.actor == local.actor_id)
                    .map_or(i32::from(who.pvp_grade), PvpRecord::sprite_index)
            });
            sides[usize::from(group != first)].push(Fighter {
                seat,
                who,
                gauges: status.gauges()?,
                dead: status.hp.dead,
                rank,
                focus: focus == Some(seat.actor),
            });
        }
        // B1D5EE 的一号席为本地虚拟用户，不加入频道用户表，头像和槽值直接读该 APC。
        if let Some((apc, view)) = self.practice_fighter() {
            let r = &apc.player.runtime;
            sides[1].push(Fighter {
                seat: PvpSeatInfo { seat: 1, team: 2, actor: apc.identity()[1] },
                who: &view.character,
                gauges: [
                    GaugeValue { current: r.hp.value, maximum: r.attributes.integer("[hp max]")? },
                    GaugeValue { current: apc.player.usage.mp.value, maximum: r.attributes.integer("[mp max]")? },
                ],
                dead: r.hp.dead,
                rank: None,
                focus: false,
            });
        }
        let view = scene.screen_view();
        let main = assets.sprite(ROSTER, 0)?;
        // 练习场右边保留原训练菜单的点击区。按 VS 中线收拢，避免遮挡陪练的头像与血槽。
        let margin = if room.practice() { practice::TAB_WIDTH } else { 0 };
        let half = (view.width / 2 - margin).min(main.canvas[0] / 2);
        // 触屏的三个入口随比赛时钟下移后，顶部与桌面同样从第一排血条开始。
        let top = Positions::FIRST_Y;
        let inset = (main.trim[0] * half + 200) / 400;
        let small = assets.sprite(ROSTER, 16)?;
        // 每侧原宽 400 可放两列 184 像素的队员槽，窄画幅只压缩槽宽，左右共用列数。
        let columns = (main.canvas[0] / 2 - main.trim[0]) / small.width as i32;
        let width = (small.width as i32).min((half - inset) / columns);
        let mut bottom = top
            + if main_pair {
                main.canvas[1]
            } else {
                small.height as i32
            };
        let center = if scene.touch_controls {
            crate::town::VIEW_WIDTH / 2
        } else {
            view.left + view.width / 2
        };
        // 原图 1 的闪电边缘采用线性减淡，保留原始宽高比，在两边框之间居中。
        if main_pair && sides.iter().all(|s| !s.is_empty()) {
            let vs = assets.sprite(ROSTER, 1)?;
            let scale = half as f32 / 400.;
            let w = (vs.width as f32 * scale).round() as i32;
            let h = (vs.height as f32 * scale).round() as i32;
            let vs_top = (top + (main.canvas[1] - h) / 2).max(0);
            bottom = bottom.max(vs_top + h);
            let id = layout::additive_image(
                scene,
                assets,
                "pvp-vs",
                ROSTER,
                1,
                [center - w / 2, vs_top],
            )?;
            if scale != 1. {
                scene.set_image_scale(id, [0; 2], [scale; 2])?;
            }
        }
        for (side, members) in sides.into_iter().enumerate() {
            let right = side != 0;
            let left = if scene.touch_controls || room.practice() {
                center - half
            } else if right {
                view.left + view.width - 2 * half
            } else {
                view.left
            };
            for (i, f) in members.into_iter().enumerate() {
                let seat = f.seat.seat;
                let group = f.seat.group().context("missing PVP group")?;
                let key = format!("party-bar-{seat}");
                let slot = if main_pair {
                    let slot = Slot::main(scene, assets, &key, [left, top], half, right, group)?;
                    if scene.pvp_protection.contains_key(&f.seat.actor) {
                        // 原图 30、31 帧包含外发光，按完整画布边缘定位以保留两侧不同裁边。
                        let glow = 14 + side as i32;
                        let dx = if right {
                            main.canvas[0] - assets.sprite(ROSTER, glow)?.canvas[0]
                        } else {
                            0
                        };
                        scaled(
                            scene,
                            assets,
                            &format!("{key}-damage"),
                            glow,
                            [left + (dx * half + 200) / 400, top],
                            half as f32 / 400.,
                        )?;
                    }
                    slot
                } else {
                    let gap = inset + (i as i32 % columns) * width;
                    let row = top + (i as i32 / columns) * small.height as i32;
                    let x = if right {
                        left + 2 * half - gap - width
                    } else {
                        left + gap
                    };
                    bottom = bottom.max(row + small.height as i32);
                    Slot::member(scene, assets, &key, [x, row], width, right)?
                };
                let [x, y, w, _] = slot.hp;
                let name_y = if slot.main { y } else { y - 16 };
                let bar = PlayerBar::new(usize::from(seat), [x, name_y], w);
                slot.draw(scene, assets, font, &bar, &f, self.pvp_show_job_title())?;
            }
        }
        if self.pvp_waiting() {
            let seat = room.seat(local.actor_id).context("missing PVP reserve")? as u8;
            let registered = self.pvp_registered(seat);
            let name = if registered {
                format!("pvp-candidate-{seat}")
            } else {
                "pvp-request".to_owned()
            };
            request_label(
                scene,
                assets,
                &name,
                [320, 355 - 16],
                registered.then_some(now),
            )?;
        }
        // 比赛时钟的可见框与 VS 共用中线，贴在最后一排血条或 VS 的下沿。
        let clock = assets.sprite(TIME, 12)?;
        let (w, h) = (clock.width as i32, clock.height as i32);
        let clock_top = if scene.touch_controls {
            scene.place_duel_toolbar(bottom, h)?
        } else {
            bottom
        };
        scene.touch_pvp_counter = Some([center - (w + 1) / 2, clock_top, w, h]);
        // 聊天的第一行原本预留 35 像素，另为实际排出的行数及倒计时留出空间。
        Ok(clock_top + h - top - 35)
    }
}
