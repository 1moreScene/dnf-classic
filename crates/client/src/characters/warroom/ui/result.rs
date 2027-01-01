//! CNRDWarRoomResult 与战斗中的 KC、KP 共用 IMG 数字组和按席号保存的成绩。
use super::*;
use dnf_protocol::warroom::WarRoomResult;

pub(super) const RESULT: &str = "interface/battledungeon/battledungeon_result.img";
const BACK: &str = "interface/battledungeon/battledungeon_resultbg.img";
pub(super) const LANKING: &str = "interface/battledungeon/battledungeon_lankinglist.img";
const PVP_RESULT: &str = "interface/pvp_result.img";
pub(super) const NEW_RESULT: &str = "interface/newresult/result.img";

/// RESULT 77 由两段白字和中间的透明数字区组成。保留 A49A6B…A49ABA 的数字组、末位锚点及淡入淡出。
fn remaining(scene: &mut Scene, assets: &mut Assets, count: u32, alpha: u8) -> Result<()> {
    let text = war_text(assets, "result", 77)?;
    let (prefix, unit) = text
        .split_once("%d")
        .context("missing war remaining count")?;
    let id = layout::image(scene, assets, "war-kill-banner", RESULT, 77, [220, 99])?;
    // 帧 78…87 最大原宽 18，字距 -2。按两位预留稳定宽度，三、四位时只收窄左文。
    let digits = (count.checked_ilog10().unwrap_or(0) as i32 + 1).clamp(2, 4);
    let width = (372 - 220) - (18 - 2) * digits - 2;
    picture_text(
        scene,
        assets,
        id,
        Erase::All,
        &[
            Label::new(prefix, [0, 0, width, 21], [255; 3])
                .outline(2)
                .right(),
            Label::new(unit, [164, 0, 37, 21], [255; 3])
                .outline(2)
                .left(),
        ],
    )?;
    scene.set_alpha(id, alpha)?;
    Digits::Remaining.draw(scene, assets, "war-kill-remaining", count, [372, 99], alpha)?;
    Ok(())
}

/// A498B0 从本机席位读取两项计数，A4CAD4…A4CB83 分开设置数字组。
pub(super) fn scores(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    view: &View<'_>,
    room: &WarRoomInfo,
    rules: &Rules,
    slide: i32,
) -> Result<()> {
    let dx = scene.right_offset();
    heading(scene, assets, font, view, room, rules, dx)?;
    kill_notice(scene, assets, view)?;
    live_list(scene, assets, font, view, room, 446 + dx + slide)
}

/// 移动端沿用原“信息”页签。展开时用当前按键投影选空位，不把活动中的技能环推走。
pub(super) fn touch_scores(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    view: &View<'_>,
    room: &WarRoomInfo,
    rules: &Rules,
    folded: bool,
) -> Result<()> {
    kill_notice(scene, assets, view)?;
    let screen = scene.screen_view();
    let right = screen.left + screen.width;
    if folded {
        // 收起后末 22 列为原画页签。触区向左扩大一倍，高度沿用个人成绩条。
        let tab = 640 - 618;
        let height = assets.sprite(RESULT, 88)?.canvas[1];
        scene.touch_button(
            assets,
            "war:score-toggle",
            [right - 2 * tab, 61, 2 * tab, height],
        )?;
        return live_list(scene, assets, font, view, room, right - tab);
    }

    let width = 640 - 438;
    let height = 65 + assets.sprite(RESULT, 60)?.canvas[1];
    // 收到击杀时的剩余数图高 21，怪物条另占 45。面板下沿留在快捷物品格上方。
    let bottom = scene
        .touch_war
        .as_ref()
        .and_then(|war| war.item_top)
        .unwrap_or(403);
    let top = (99 + 21)
        .max(scene.touch_chat_top - 19)
        .min(bottom - height)
        .max(79);
    let center = screen.left + (screen.width - width) / 2;
    let left = (0..=screen.width / 2)
        .flat_map(|d| [center - d, center + d])
        .find(|&x| {
            x >= screen.left
                && x + width <= right
                && scene.touch_clear_of_controls([x, top, width, height])
        })
        .unwrap_or(center);
    // 自定义布局没有完整空位时由手柄临时收起按键，点整块成绩面板即可恢复。
    let panel = [left, top, width, height];
    scene.touch_button(assets, "war:score-toggle", panel)?;
    if let Some(war) = &mut scene.touch_war {
        war.scores = Some(panel);
    }
    let first = scene.states.len();
    let dx = left - 438;
    heading(scene, assets, font, view, room, rules, dx)?;
    live_list(scene, assets, font, view, room, 446 + dx)?;
    for state in &mut scene.states[first..] {
        state.position[1] += top;
    }
    Ok(())
}

/// 个人两项分数与房名沿用同一组数字、贴图和字距，按面板原点整体平移。
fn heading(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    view: &View<'_>,
    room: &WarRoomInfo,
    rules: &Rules,
    dx: i32,
) -> Result<()> {
    let Some(slot) = room.seat(view.local).map(usize::from) else {
        return Ok(());
    };
    // A49908…A49944 截取 440676 登记的 MiniMap 第 2 帧顶部 24 像素。
    let title = layout::image(
        scene,
        assets,
        "war-score-title",
        "interface/minimap.img",
        2,
        [438 + dx, 0],
    )?;
    scene.set_image_clip(title, Some([0, 0, 640 - 438, 24]))?;
    // MiniMap 第 2 帧的金色角饰在第 18 行从 178 开始，标题和描边不盖住角饰。
    layout::fitted_text(
        scene,
        assets,
        font,
        "war-score-room",
        &room_title(assets, rules, room)?,
        [450 + dx, 6],
        caption(200, 1, true, [167, 193, 204, 255]),
        [450 + dx, 438 + 178 - 1 + dx],
    )?;
    layout::image(scene, assets, "war-score-board", RESULT, 88, [456 + dx, 24])?;
    Digits::Kc.draw(
        scene,
        assets,
        "war-score-kc",
        view.kc[slot],
        [597 + dx, 44],
        255,
    )?;
    Digits::Kp.draw(
        scene,
        assets,
        "war-score-kp",
        view.kp[slot],
        [597 + dx, 25],
        255,
    )?;
    Ok(())
}

/// A428A0 在通知 38 重启 2600 毫秒计时器。收起成绩栏仍按同一时间显示剩余数。
pub(super) fn kill_notice(scene: &mut Scene, assets: &mut Assets, view: &View<'_>) -> Result<()> {
    if let Some((killed, count, Some(age))) = view.kills
        && age < 2600
    {
        use dnf_game::random::interpolate_range;
        let alpha = match age {
            0..=200 => interpolate_range(0., 255., age as i32, 200) as u8,
            2200.. => interpolate_range(255., 0., age as i32, 2600) as u8,
            _ => 255,
        };
        remaining(scene, assets, count.saturating_sub(killed), alpha)?;
    }
    Ok(())
}

/// A42800、A44280、A445F0。右侧榜单按计数 +60 降序，固定八个位置与最终 FP 顺序独立。
fn live_list(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    view: &View<'_>,
    room: &WarRoomInfo,
    x: i32,
) -> Result<()> {
    if !scene.touch_controls {
        let tab = button(
            scene,
            assets,
            "score-toggle",
            layout::COMMON,
            [-1; 4],
            [x, 61],
        )?;
        scene.set_size(tab, [24, 34])?;
    }
    let id = layout::image(scene, assets, "war-progress", RESULT, 60, [x, 65])?;
    // 原信息页签的两字和黑边只占 x=9…19、y=5…27。折叠时仍能看到这一部分。
    let title = war_text(assets, "result", 60)?;
    picture_text(
        scene,
        assets,
        id,
        Erase::Solid([9, 5, 11, 23], [0, 0, 0, 153]),
        &[Label::new(&title, [8, 5, 13, 23], [204, 170, 136])
            .outline(1)
            .vertical()],
    )?;
    if x == 618 + scene.right_offset() {
        return Ok(());
    }
    let mut rows: Vec<_> = room
        .members()
        .into_iter()
        .enumerate()
        .filter_map(|(i, id)| id.map(|actor| (i, actor)))
        .collect();
    rows.sort_by_key(|&(slot, _)| std::cmp::Reverse(view.kc[slot]));
    let left = x + 36;
    for (i, (slot, actor)) in rows.into_iter().enumerate() {
        let Some(who) = view.characters.get(&actor) else {
            continue;
        };
        let y = 78 + i as i32 * 19;
        let mark = format!("war-progress-{i}");
        PartyUi::face(
            scene,
            assets,
            who,
            &format!("{mark}-face"),
            [left, y - 2, 15, 14],
            true,
        )?;
        if matches!(room.seats[slot].state, 1 | 2) {
            layout::additive_image(
                scene,
                assets,
                &format!("{mark}-team"),
                RESULT,
                61,
                [left + 15, y - 3],
            )?;
            layout::image(
                scene,
                assets,
                &format!("{mark}-side"),
                RESULT,
                74,
                [left - 1, y - 3],
            )?;
        }
        let name = format!("{mark}-name");
        let style = caption(u16::MAX, 0, true, [255; 4]);
        if scene.touch_controls {
            layout::fitted_text(
                scene,
                assets,
                font,
                &name,
                &who.name,
                [left + 22, y],
                style,
                [left + 22, left + 87 - 1],
            )?;
        } else {
            layout::styled_text(scene, assets, font, &name, &who.name, [left + 22, y], style)?;
        }
        // EBA680 是 A444C2 使用的原字符串。
        for (key, text, offset, color) in [
            ("kp", view.kp[slot].to_string(), 87, [0, 177, 255, 255]),
            ("kc", view.kc[slot].to_string(), 111, [30, 255, 150, 255]),
            ("unit", "Fp".to_owned(), 130, [0, 177, 255, 255]),
        ] {
            layout::styled_text(
                scene,
                assets,
                font,
                &format!("{mark}-{key}"),
                &text,
                [left + offset, y],
                caption(24, 2, true, color),
            )?;
        }
    }
    if let Some((current, maximum)) = view.progress {
        // 42EF7D → B27A70 保存本波总数并清零击杀，A428CD 为两条怪物死亡路径共用的加一操作。
        if let Some((killed, count, _)) = view.kills {
            let status = assets
                .strings
                .getStr(1902)?
                .replacen("%d", &current.to_string(), 1)
                .replacen("%d", &killed.to_string(), 1)
                .replacen("%d", &count.to_string(), 1);
            // A44523…A44576 以面板 +33 起笔。第十波双位数会越界，按随面板滑动的正文测宽。
            // RESULT[60] 的左金边在 +26，展开时屏幕右边在 +194，两端各保留一像素描边。
            layout::fitted_text(
                scene,
                assets,
                font,
                "war-progress-kills",
                &status,
                [x + 33, 241],
                caption(u16::MAX, 0, true, [0, 177, 255, 255]),
                [x + 26 + 2, x + (640 - 446) - 1],
            )?;
        }
        // A44582 从战场模块的 +70、+74 读取当前阶段和 DGN 上限。
        let status = assets
            .strings
            .getStr(1903)?
            .replacen("%d", &current.to_string(), 1)
            .replacen("%d", &maximum.to_string(), 1);
        layout::styled_text(
            scene,
            assets,
            font,
            "war-progress-step",
            &status,
            [x + 33, 257],
            caption(u16::MAX, 0, true, [0, 177, 255, 255]),
        )?;
    }
    Ok(())
}

/// 原图按控件保存透明度，不能改变全局混合状态影响下一帧城镇控件。
fn sprite(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    path: &str,
    frame: i32,
    pos: [i32; 2],
    alpha: u8,
    add: bool,
) -> Result<()> {
    let draw = if add {
        layout::additive_image
    } else {
        layout::image
    };
    let id = draw(scene, assets, name, path, frame, pos)?;
    scene.set_alpha(id, alpha)
}

/// A803F0…A80C94 按人数垂直居中。第一行和后续行共用席位索引，名次取通知 96 的原顺序。
fn standings(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    view: &View<'_>,
    room: &WarRoomInfo,
    rows: &[(u8, u32)],
    alpha: u8,
) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut y = [0, 187, 165, 143, 121, 110, 99, 77, 55][rows.len()];
    sprite(
        scene,
        assets,
        "war-rank-title",
        LANKING,
        0,
        [127, y],
        alpha.min(150),
        false,
    )?;
    y += 32;
    for (i, &(slot, fp)) in rows.iter().enumerate() {
        let slot = usize::from(slot);
        let actor = room.seats[slot].actor;
        let first = i == 0;
        let j = i32::from(!first);
        let mark = format!("war-rank-{i}");
        sprite(
            scene,
            assets,
            &mark,
            LANKING,
            1 + j,
            [127, y],
            alpha.min(150),
            false,
        )?;
        sprite(
            scene,
            assets,
            &format!("{mark}-light"),
            LANKING,
            4 + j,
            [141, y + 4],
            alpha.min(if first { 70 } else { 200 }),
            true,
        )?;
        sprite(
            scene,
            assets,
            &format!("{mark}-place"),
            PVP_RESULT,
            51 + i as i32,
            [147 + 3 * j, y + 17 - 4 * j],
            alpha,
            false,
        )?;
        sprite(
            scene,
            assets,
            &format!("{mark}-frame"),
            PVP_RESULT,
            59 + j,
            [200 + 7 * j, y + 10],
            alpha,
            false,
        )?;
        if let Some(who) = view.characters.get(&actor) {
            PartyUi::face(
                scene,
                assets,
                who,
                &format!("{mark}-face"),
                [209, y + 21 - 8 * j, 24, 24],
                true,
            )?;
            layout::styled_text(
                scene,
                assets,
                font,
                &format!("{mark}-name"),
                &who.name,
                [250, y + 36 - 9 * j],
                caption(60, 1, false, [255, 255, 255, alpha]),
            )?;
        }
        let baseline = y + 24 - 9 * j;
        Digits::RankFp.draw(
            scene,
            assets,
            &format!("{mark}-fp"),
            fp,
            [389, baseline],
            alpha,
        )?;
        Digits::RankKc.draw(
            scene,
            assets,
            &format!("{mark}-kc"),
            view.kc[slot],
            [444, baseline],
            alpha,
        )?;
        if i >= 4 {
            sprite(
                scene,
                assets,
                &format!("{mark}-out"),
                LANKING,
                6,
                [448, y],
                alpha,
                false,
            )?;
        }
        y += if first { 60 } else { 43 };
    }
    sprite(
        scene,
        assets,
        "war-rank-end",
        LANKING,
        3,
        [127, y],
        alpha.min(150),
        false,
    )
}

/// 43F720 线性插值。用宽中间值防止大额结算在过渡帧溢出。
fn portion(value: u32, elapsed: u32, duration: u32) -> u32 {
    (u64::from(value) * u64::from(elapsed.min(duration)) / u64::from(duration)) as u32
}

/// RESULT 6…10 的字和黑边独占各自图片。第 7 帧按“黑钻/网吧”扩宽，右侧加号仍从 x=279 起画。
fn reward_label(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    frame: i32,
    position: [i32; 2],
    alpha: u8,
) -> Result<()> {
    let text = war_text(assets, "result", frame)?;
    let id = layout::image(scene, assets, name, RESULT, frame, position)?;
    let label = if frame == 10 {
        Label::new(&text, [0, 0, 76, 30], [255; 3]).outline(3)
    } else {
        // 取各帧原始 4444 字身第 3、8、14 行最亮实色，保留原行高 18 和左端对齐。
        let (width, top, middle, bottom) = match frame {
            6 => (47, [102, 187, 17], [153, 255, 17], [136, 255, 17]),
            7 => (76, [102, 170, 17], [136, 221, 17], [136, 255, 17]),
            8 => (32, [102, 170, 17], [136, 221, 17], [136, 255, 17]),
            9 => (45, [102, 187, 17], [153, 255, 17], [102, 255, 17]),
            _ => anyhow::bail!("unexpected war result frame {frame}"),
        };
        Label::new(&text, [0, 0, width, 18], top)
            .highlight(middle)
            .gradient(bottom)
            .outline(2)
            .left()
    };
    picture_text(scene, assets, id, Erase::All, &[label])?;
    scene.set_alpha(id, alpha)
}

/// A80010、A801B0、A80250 分成底图、兑换数字和按通知顺序出现的四行加成。
fn personal(
    scene: &mut Scene,
    assets: &mut Assets,
    reward: WarRoomResult,
    t: u32,
    alpha: u8,
) -> Result<()> {
    sprite(
        scene,
        assets,
        "war-personal-panel",
        BACK,
        0,
        [0, 0],
        alpha.min(220),
        false,
    )?;
    let bonuses = [reward.avatar, reward.premium, reward.channel, reward.member];
    for (i, amount) in bonuses.into_iter().enumerate() {
        let y = 160 + 46 * i as i32;
        sprite(
            scene,
            assets,
            &format!("war-bonus-light-{i}"),
            RESULT,
            4,
            [166, y],
            alpha.min(150),
            true,
        )?;
        reward_label(
            scene,
            assets,
            &format!("war-bonus-label-{i}"),
            6 + i as i32,
            [180, y + 6],
            alpha,
        )?;
        if t >= 13200 + i as u32 * 1000 {
            sprite(
                scene,
                assets,
                &format!("war-bonus-unit-{i}"),
                NEW_RESULT,
                172,
                [279, y + 4],
                alpha,
                false,
            )?;
            Digits::Bonus.draw(
                scene,
                assets,
                &format!("war-bonus-{i}"),
                amount,
                [301, y + 1],
                alpha,
            )?;
        }
    }
    sprite(
        scene,
        assets,
        "war-total-light",
        RESULT,
        5,
        [113, 349],
        alpha.min(150),
        true,
    )?;
    reward_label(scene, assets, "war-total-label", 10, [180, 354], alpha)?;
    if t < 11100 {
        return Ok(());
    }
    // A81439…A814CF，左侧读数递减，右侧原始奖励递增。SP 不再参与总额相加。
    let elapsed = t.saturating_sub(12100);
    Digits::Sp.draw(
        scene,
        assets,
        "war-sp",
        portion(reward.sp, 1000u32.saturating_sub(elapsed), 1000),
        [284, 102],
        alpha,
    )?;
    let phase = i32::from(elapsed < 1100 && elapsed % 160 >= 80);
    for (i, frame) in [13 + phase, 14 - phase].into_iter().enumerate() {
        sprite(
            scene,
            assets,
            &format!("war-convert-{i}"),
            RESULT,
            frame,
            [304 + i as i32 * 11, 108],
            alpha,
            false,
        )?;
    }
    sprite(
        scene,
        assets,
        "war-original-unit",
        NEW_RESULT,
        172,
        [339, 103],
        alpha,
        false,
    )?;
    Digits::Bonus.draw(
        scene,
        assets,
        "war-original",
        portion(reward.original, elapsed, 1000),
        [359, 99],
        alpha,
    )?;
    // A7FE30 每 80ms 一帧，第一帧锁定本次显示值。实际发放只经服务器回包。
    let total = if t >= 18200 {
        bonuses
            .into_iter()
            .fold(reward.original, u32::saturating_add)
    } else {
        0
    };
    Digits::Total.draw(scene, assets, "war-total", total, [273, 352], alpha)?;
    if (18200..18760).contains(&t) {
        sprite(
            scene,
            assets,
            "war-total-flare",
            RESULT,
            15 + ((t - 18200) / 80) as i32,
            [43, 328],
            alpha,
            true,
        )?;
    }
    Ok(())
}

/// A810F0…A81620 从 92 设置的时钟重建显示阶段。跨帧和暂停恢复不重复追加奖励。
pub(super) fn build(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    view: &View<'_>,
    room: &WarRoomInfo,
    reward: WarRoomResult,
) -> Result<()> {
    scene.begin_modal();
    let t = view.elapsed_ms;
    if !(4000..22760).contains(&t) {
        return Ok(());
    }
    let alpha = portion(255, t - 4000, 800).min(portion(255, 22760 - t, 1000)) as u8;
    let back = layout::page_background(scene, assets, "war-result-dark", RESULT, 0, [0, 0])?;
    scene.set_alpha(back, alpha.min(220))?;
    // A81187…A811F0 的角度随独立时钟变化，D34C14 为 1/30000，绕原图中心旋转。
    let light = layout::additive_image(scene, assets, "war-result-light", RESULT, 1, [111, 31])?;
    scene.set_image_scale(light, [210, 210], [1.; 2])?;
    let style = scene.sprite_styles.entry(light.index()).or_default();
    style.effect = 2;
    style.rotation = t as f32 / 30000.;
    style.rgba = [255, 255, 255, alpha.min(120)];
    sprite(
        scene,
        assets,
        "war-result-title",
        RESULT,
        3,
        [264, 12],
        alpha,
        false,
    )?;
    if (4800..11100).contains(&t) {
        let opacity = portion(255, t - 4800, 500).min(portion(255, 11100 - t, 500)) as u8;
        standings(scene, assets, font, view, room, view.fp, opacity)?;
    }
    if t >= 10600 {
        for name in assets.missing_manifests(&[&["dungeon-monsters-resources.json"]]) {
            assets.mount(name)?;
        }
        personal(
            scene,
            assets,
            reward,
            t,
            alpha.min(portion(255, t - 10600, 500) as u8),
        )?;
    }
    Ok(())
}
