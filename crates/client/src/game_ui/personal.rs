//! 当前 M 键窗口 CNRDNewMyInfoPopUpWindow；保留旧 StatusWindow 与当前入口的区别。
use super::catalog::{
    PERSONAL_ATTRIBUTE_STRINGS, PERSONAL_ATTRIBUTE_X, PERSONAL_ATTRIBUTE_Y, PERSONAL_EQUIPMENT_X,
    PERSONAL_EQUIPMENT_Y,
};
use super::{IRDWindow, PlayerView, item_info, item_inventory, window};
use crate::{
    appearance::AppearanceMotion,
    assets::Assets,
    font::Font,
    layout,
    scene::{ControlId, Scene},
    tabs::Tab,
};
use anyhow::{Result, ensure};
use dnf_protocol::player::PlayerData;
use serde::Serialize;

mod power;

/// 9A1A90 的他人窗口只保留查询时的属性和穿戴，不能成为第二个可操作的角色。
#[derive(Clone, Debug)]
pub(super) struct CNRDAnotherUserPopUpWindow {
    pub panel: CNRDNewMyInfoPopUpWindow,
    character: dnf_protocol::Character,
    data: PlayerData,
    attributes: dnf_game::character::attributes::CharacterAttributes,
    hp: dnf_game::character::hp::HpState,
    mp: dnf_game::combat::mp::MpState,
    rules: dnf_game::combat::damage::DamageRules,
}

impl super::GameUi {
    /// 自动化按实际已显示的对象等待，不能把请求发出视为面板已到达。
    pub(crate) fn inspected_name(&self) -> Option<&str> {
        self.manager.find(super::WindowKind::Popup(26))?;
        Some(&self.another.as_ref()?.character.name)
    }

    /// 4244F7、9A1A90 用目标身份及子类型 3 的资料开窗，同时把自己的窗口放在左侧。
    pub(crate) fn show_inspection(
        &mut self,
        assets: &mut Assets,
        character: &dnf_protocol::Character,
        profile: dnf_protocol::player::PublicProfile,
        info: dnf_protocol::player::CharacterInspection,
    ) -> Result<()> {
        let actor = info.details.actor_id;
        let active = crate::active_character::ActiveCharacter::from_assets_with_creature(
            assets, character, &info.details, false, 0, profile.creature_alive,
        )?;
        let data = PlayerData {
            actor_id: Some(actor),
            details: vec![info.details],
            ..Default::default()
        };
        let mut character = character.clone();
        character.pvp_grade = info.grade.try_into()?;
        let other = CNRDAnotherUserPopUpWindow {
            panel: CNRDNewMyInfoPopUpWindow {
                profile,
                record: [info.wins, info.losses],
                ..Default::default()
            },
            character,
            data,
            attributes: active.player.runtime.attributes,
            hp: active.player.runtime.hp,
            mp: active.player.usage.mp,
            rules: active.rules,
        };
        self.manager.open(super::WindowKind::Popup(27), [42, 88])?;
        self.manager.open(super::WindowKind::Popup(26), [322, 88])?;
        self.another = Some(Box::new(other));
        Ok(())
    }

    /// 同房角色换装时沿用已打开的窗口和战绩，只替换同一 ActorId 的穿戴、外观和属性。
    pub(crate) fn refresh_inspected_equipment(
        &mut self,
        assets: &mut Assets,
        details: &dnf_protocol::player::CharacterDetails,
    ) -> Result<bool> {
        let Some(other) = &mut self.another else { return Ok(false) };
        let alive = assets.title_overrides.creature_alive(details);
        if Some(details.actor_id) != other.data.actor_id
            || (alive == other.panel.profile.creature_alive
                && other.data.local_details().is_some_and(|old| old.same_equipment(details)
                    && old.guild_skill_levels() == details.guild_skill_levels()))
        {
            return Ok(false);
        }
        crate::characters::apply_equipment(&mut other.character, details)?;
        let active = crate::active_character::ActiveCharacter::from_assets_with_creature(
            assets, &other.character, details, false, 0, alive,
        )?;
        other.panel.profile.creature_alive = alive;
        other.data.details = vec![details.clone()];
        other.attributes = active.player.runtime.attributes;
        other.hp = active.player.runtime.hp;
        other.mp = active.player.usage.mp;
        Ok(true)
    }

    /// 9A1960 在目标失效时关闭他人信息，保留本人窗口。
    pub(crate) fn close_inspection(&mut self, actor: Option<u16>) -> Result<bool> {
        if self.another.as_ref().is_none_or(|w| actor.is_some() && w.data.actor_id != actor) {
            return Ok(false);
        }
        self.manager.close_popup_type(26)?;
        self.manager.proc();
        self.another = None;
        Ok(true)
    }
}

impl CNRDAnotherUserPopUpWindow {
    /// 与 A0C670 相同，外观和数值均使用参数角色，窗口页码、滚动条各自保存。
    pub(super) fn build(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
        focused: bool,
        dungeon: Option<&crate::dungeon::DungeonScene>,
    ) -> Result<()> {
        let status = super::PlayerStatus {
            actor_id: self.data.actor_id.expect("inspection actor"),
            attributes: &self.attributes,
            hp: &self.hp,
            mp: &self.mp,
            poisoned: false,
            rules: &self.rules,
        };
        let live = dungeon.and_then(|room| room.member_status(status.actor_id));
        self.panel.build(scene, assets, font, window, focused, PlayerView {
            character: &self.character,
            data: &self.data,
            status: Some(live.as_ref().unwrap_or(&status)),
        })
    }
}

/// A05B60 的命中与两页绘制共用部位坐标。A07275 以 19 打开 42 号说明窗，不登记背包拖放。
fn worn_slots(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &Font,
    owner: ControlId,
    [x, y]: [i32; 2],
    data: &PlayerData,
    prefix: &str,
    group: &str,
    slots: std::ops::Range<u8>,
) -> Result<()> {
    for slot in slots {
        let index = usize::from(slot);
        let position = [
            x + PERSONAL_EQUIPMENT_X[index],
            y + PERSONAL_EQUIPMENT_Y[index],
        ];
        let item = item_info::worn(data, slot);
        if slot < 9 {
            // Profile 第 5 帧中的 30×30 格框相对穿戴命中区左移一像素、上移两像素。
            super::avatar_inventory::worn_slot(
                scene, assets, font, prefix, slot,
                [position[0] - 1, position[1] - 2], item.is_none(),
            )?;
        }
        if let Some(item) = &item {
            item_inventory::item_icon(
                scene,
                assets,
                &format!("{prefix}:{group}:{slot}"),
                item.id,
                position,
            )?;
        }
        scene.item_slot(
            owner,
            position,
            item_info::PERSONAL_INFO,
            3,
            slot.into(),
            item.as_ref(),
        );
    }
    Ok(())
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct CNRDNewMyInfoPopUpWindow {
    #[serde(skip)]
    pub(crate) profile: dnf_protocol::player::PublicProfile,
    #[serde(skip)]
    record: [u32; 2],
    #[serde(skip)]
    pub(crate) power_open: bool,
    pub page: usize,
    pub attribute_scroll: usize,
    pub favor_scroll: usize,
}
impl CNRDNewMyInfoPopUpWindow {
    /// A0AACE..A0AE4C 的固定三行不随上方属性滚动。决斗记录为零时 A06780 直接返回。
    fn profile_rows(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        prefix: &str,
        [x, y]: [i32; 2],
        player: PlayerView<'_>,
    ) -> Result<()> {
        let (job, exp) = player.data.current.as_ref().map_or(
            (self.profile.expert_job, self.profile.expert_experience),
            |c| (c.expert_job, c.expert_experience),
        );
        let expert = super::expert::expert_title(assets, job, exp)?;
        let blacklist_label = assets.strings.getStr(42023)?.to_owned();
        // 中文词条宽于原坐标间距时把数字右移，保留一个字体空格。
        let gap = font.width(" ")?;
        let blacklist_x = 182.max(147 + font.width(&blacklist_label)? + gap);
        for (key, left, top, value) in [
            ("expert-label", 4, 285, assets.strings.getStr(42020)?.to_owned()),
            ("duel-label", 4, 303, assets.strings.getStr(42021)?.to_owned()),
            ("blacklist-label", 147, 321, blacklist_label),
            ("expert", 45, 285, expert),
            ("blacklist", blacklist_x, 321, self.profile.blacklist_points.to_string()),
        ] {
            layout::text(scene, assets, font, &format!("{prefix}:{key}"), &value,
                [x + left, y + top, 262 - left, 13], [255; 4])?;
        }
        // A0AD79、A0AD9A 共用锚点。两帧裁剪偏移可能不同，文字须让开实际最右边缘。
        let grade = player.data.pvp_record.map_or(i32::from(player.character.pvp_grade), |r| r.sprite_index());
        let mut rank_end = 45;
        for (key, path) in [
            ("rank", "interface/pvp_ranksmall.img"),
            ("rank-glow", "interface/pvp_ranksmallglow.img"),
        ] {
            let sprite = assets.sprite(path, grade)?;
            rank_end = rank_end.max(45 + sprite.trim[0] + sprite.width as i32);
            layout::image(scene, assets, &format!("{prefix}:{key}"), path,
                grade, [x + 45, y + 300])?;
        }
        // 本人直接消费通知 48。他人窗口只使用 USERINFO3 随目标下发的战绩。
        let [wins, losses] = player.data.pvp_record.map_or(self.record, |r| [r.wins, r.losses]);
        let total = u64::from(wins) + u64::from(losses);
        if total != 0 {
            // A0679B..A067D2 在乘完 100 后才写回单精度，不能先把商舍入到 f32。
            let percent = (f64::from(wins) / total as f64 * 100.0) as f32;
            // 401CD0 的旧 CRT 在半分位向上舍入，例如 3.125% 显示为 3.13%。
            let rounded = (f64::from(percent) * 100.0).round() / 100.0;
            let rate = format!("({rounded:.2}%)");
            let counts = assets.strings.getStr(499)?
                .replacen("%d", &wins.to_string(), 1).replacen("%d", &losses.to_string(), 1);
            // 原 A06845 按百分比宽度回退会压住等级。中文排版依次给战绩、胜率留出间距。
            let left = 78.max(rank_end + gap);
            let rate_width = font.width(&rate)?;
            let rate_x = (left + font.width(&counts)? + gap).max(88).min(262 - rate_width);
            layout::text(scene, assets, font, &format!("{prefix}:duel-counts"), &counts,
                [x + left, y + 303, rate_x - left - gap, 13], [255; 4])?;
            layout::text(scene, assets, font, &format!("{prefix}:duel-rate"), &rate,
                [x + rate_x, y + 303, rate_width, 13], [255; 4])?;
        }
        Ok(())
    }

    /// 原个人信息四个页面保留各自选择，不用页签名判断玩家职业或背包类型。
    pub fn select(&mut self, page: usize) -> Result<()> {
        ensure!(page < 4, "personal page outside fixed version");
        self.page = page;
        Ok(())
    }
    /// 原 A0B380 的二十二乘二十六窗口单元、CNRadioButton 头部和 Profile 图片。
    pub fn build(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
        focused: bool,
        player: PlayerView<'_>,
    ) -> Result<()> {
        let PlayerView {
            character,
            data,
            status,
        } = player;
        let [x, y] = window.position;
        let other = window.kind == super::WindowKind::Popup(26);
        let prefix = if other { "another" } else { "personal" };
        let title = if other {
            assets.strings.getStr(42001)?.to_owned()
        } else {
            window::title(assets, 42000, assets.key_name(9)?)?
        };
        const IMAGE: &str = "interface/newwindowui/profile.img";
        let frame = window::frame(
            scene,
            assets,
            font,
            window,
            window::FrameStyle {
                name: &format!("game-window:{prefix}"),
                cells: [22, 26],
                accessory: 9,
                title: &title,
            },
            focused,
        )?;
        if other {
            scene.items.bind_another(frame.first, character, data, status);
        }
        let mut tabs = Vec::new();
        for (page, offset, width, string, first) in [
            (0, 0, 60, 0xa412, 29),
            (1, 60, 70, 0xb3b5, 86),
            (2, 130, 60, 0xb3b4, 29),
            (3, 190, 60, 0x5438, 29),
        ] {
            if other && page >= 2 {
                break;
            }
            let id = layout::numbered_button(
                scene,
                assets,
                font,
                &format!("{prefix}:page:{page}"),
                string,
                [x + offset, y + 17],
                first,
            )?;
            let _ = width;
            tabs.push(Tab {
                button: id,
                controls: Vec::new(),
            });
        }
        let group = scene.add_tab_group(tabs)?;
        scene.select_tab(group, self.page)?;
        if self.page == 0 {
            layout::image(
                scene,
                assets,
                &format!("{prefix}:character-background"),
                IMAGE,
                0,
                [x - 1, y + 41],
            )?;
            AppearanceMotion::add_preview_rect(
                scene,
                assets,
                character,
                &format!("{prefix}:appearance"),
                [x + 87, y + 41, 100, 81],
            )?;
            layout::image(
                scene,
                assets,
                &format!("{prefix}:character-foreground"),
                IMAGE,
                14,
                [x + 1, y + 43],
            )?;
            // A0A964 在头像前景之后、属性底图之前绘制十个穿戴部位。
            worn_slots(scene, assets, font, frame.first, [x, y], data, prefix, "equipment", 9..19)?;
            layout::image(
                scene,
                assets,
                &format!("{prefix}:attributes"),
                IMAGE,
                1,
                [x + 1, y + 105],
            )?;
            layout::text(
                scene,
                assets,
                font,
                &format!("{prefix}:name"),
                &format!("Lv.{:2} {}", character.level, character.name),
                [x + 6, y + 109, 244, 13],
                [255; 4],
            )?;
            let name = assets.job_title(character)?;
            layout::styled_text(
                scene,
                assets,
                font,
                &format!("{prefix}:job"),
                &format!("[{name}]"),
                [x + 173, y + 109],
                dnf_pvf::ui::TextStyle {
                    string_id: 0,
                    width: 89,
                    alignment: 2,
                    bold: false,
                    outline: false,
                    line_limit: 1,
                    rgba: [255; 4],
                },
            )?;
            self.profile_rows(scene, assets, font, prefix, [x, y], player)?;
            for (row, &row_y) in PERSONAL_ATTRIBUTE_Y.iter().enumerate() {
                for (column, &column_x) in PERSONAL_ATTRIBUTE_X.iter().enumerate() {
                    let index = (row + self.attribute_scroll) * 2 + column;
                    if index >= 30 {
                        continue;
                    }
                    let icon = layout::image(
                        scene,
                        assets,
                        &format!("{prefix}:attribute-icon:{index}"),
                        "interface/newwindowui/profile_icon.img",
                        index as i32,
                        [x + 3 + column_x, y + row_y - 2],
                    )?;
                    if let Some(status) = status {
                        scene.register_help_text(
                            icon,
                            [-3, 2, 114, 16],
                            [57, 2],
                            status.personal_description(index, assets)?,
                        )?;
                    }
                    let label = assets
                        .strings
                        .getStr(PERSONAL_ATTRIBUTE_STRINGS[index])?
                        .to_owned();
                    layout::text(
                        scene,
                        assets,
                        font,
                        &format!("{prefix}:attribute-label:{index}"),
                        &label,
                        [x + 21 + column_x, y + row_y, 96, 13],
                        [255; 4],
                    )?;
                    // A07430 消费角色最终 getter；原始网络属性段不能直接冒充最终属性或当前 HP/MP。
                    if let Some(status) = status
                        && let Some(value) = status.personal_value(index)?
                    {
                        layout::styled_text(
                            scene,
                            assets,
                            font,
                            &format!("{prefix}:attribute-value:{index}"),
                            &value,
                            [x + 47 + column_x, y + row_y],
                            dnf_pvf::ui::TextStyle {
                                string_id: 0,
                                width: 78,
                                alignment: 2,
                                bold: false,
                                outline: false,
                                line_limit: 1,
                                rgba: [255; 4],
                            },
                        )?;
                    }
                }
            }
            let scroll = scene.add_control(
                dnf_pvf::ui::Control::new(
                    &format!("{prefix}:attribute-scroll"),
                    [x + 254, y + 129],
                    dnf_pvf::ui::Parameters::VScroll(dnf_pvf::ui::parameters::Scroll {
                        up: dnf_pvf::ui::parameters::Button {
                            path: layout::COMMON.into(),
                            frames: [16, 17, 18, 19],
                        },
                        down: dnf_pvf::ui::parameters::Button {
                            path: layout::COMMON.into(),
                            frames: [22, 23, 24, 25],
                        },
                        track: dnf_pvf::ui::parameters::SpriteRef {
                            path: layout::COMMON.into(),
                            frame: 28,
                        },
                        thumb_frame: 20,
                        range_max: 7,
                    }),
                )?,
                assets,
            )?;
            scene.set_size(scroll, [9, 144])?;
            scene.set_value(scroll, self.attribute_scroll.try_into()?)?;
            scene.set_scroll_thumb_hover(scroll, 21, assets)?;
            scene.register_scroll_region(scroll, [-254, 0, 263, 144])?;
        } else if self.page == 1 {
            // Profile 第 5 帧中九个 30×30 格框的外接矩形。
            super::avatar_inventory::background(
                scene,
                assets,
                &format!("{prefix}:avatar-background"),
                IMAGE,
                5,
                [x - 1, y + 41],
                [158, 27, 30],
            )?;
            // A0C1D7..A0C237 以加法混合绘制脚下光环，再从 +1A0 取休息动作。
            layout::additive_image(scene, assets, &format!("{prefix}:circle"), IMAGE, 12, [x, y + 149])?;
            AppearanceMotion::add_rest_preview(
                scene,
                assets,
                character,
                &format!("{prefix}:preview"),
                [x + 60, y + 180],
            )?;
            worn_slots(scene, assets, font, frame.first, [x, y], data, prefix, "avatar", 0..9)?;
            // A0C280 先取宠物本体，存在时才由 A0AE80 绘制本体和三件宠物装备。
            if item_info::worn(data, 19).is_some() {
                super::creature_inventory::panel(scene, assets, font, data, prefix, window)?;
                worn_slots(scene, assets, font, frame.first, [x, y], data, prefix, "creature", 19..23)?;
            }
        } else if self.page == 2 {
            self.favor_list(scene, assets, font, window.position, data)?;
        } else if self.page == 3 && !other {
            power::draw(scene, assets, font, window.position, data)?;
        }
        frame.finish(scene, window.handle.generation, focused)?;
        Ok(())
    }

    /// A0B010 先展示首名 NPC，再按滚动值输出其余八行。只读取角色已同步的好感度。
    fn favor_list(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        [x, y]: [i32; 2],
        data: &PlayerData,
    ) -> Result<()> {
        const PROFILE: &str = "interface/newwindowui/profile.img";
        layout::image(
            scene,
            assets,
            "personal:favor-background",
            PROFILE,
            16,
            [x - 1, y + 41],
        )?;
        let settings = dnf_pvf::npc::favor::FavorSettings::load(&assets.pvf)?;
        let mut rows: Vec<_> = data
            .npc_favor
            .iter()
            .filter(|(id, _)| settings.ids.contains(id))
            .collect();
        rows.sort_by_key(|(_, value)| std::cmp::Reverse(**value));
        let max = rows.len().saturating_sub(9);
        let start = self.favor_scroll.min(max);
        if max > 0 {
            layout::vertical_scroll(
                scene,
                assets,
                "personal:favor-scroll",
                [x, y + 146, 262, 187],
                max.try_into()?,
                start,
            )?;
        }
        for (i, &(&id, &value)) in rows
            .iter()
            .take(1)
            .chain(rows.iter().skip(start + 1).take(8))
            .enumerate()
        {
            let npc = dnf_pvf::npc::Npc::load(&assets.pvf, u32::from(id))?;
            let Some(name) = npc.name.as_ref() else {
                continue;
            };
            let name = assets.script_text(name)?;
            let key = format!("personal:favor:{id}");
            if i == 0 {
                layout::image(
                    scene,
                    assets,
                    &format!("{key}:portrait"),
                    "interface/newwindowui/favornpcface.img",
                    i32::from(id) - 1,
                    [x + 2, y + 44],
                )?;
            }
            let top = y + 125 + 24 * i as i32;
            let level = usize::from(settings.level(value)) - 1;
            let lower = level.checked_sub(1).map_or(0, |n| settings.thresholds[n]);
            let length = assets.sprite(PROFILE, 17)?.canvas;
            let width = length[0] * i32::from(value.saturating_sub(lower))
                / i32::from(settings.thresholds[level] - lower);
            let pos = [x + 189, top + 2];
            layout::image(scene, assets, &format!("{key}:track"), PROFILE, 18, pos)?;
            let fill = layout::image(scene, assets, &format!("{key}:fill"), PROFILE, 17, pos)?;
            scene.set_image_clip(fill, Some([0, 0, width.min(length[0]), length[1]]))?;
            let text = assets.strings.getStr(46006 + level as i32)?.to_owned();
            let color = [0xffedd568u32, 0xff1eff96, 0xff0092ff, 0xff00f2ff][level].to_le_bytes();
            layout::text(
                scene,
                assets,
                font,
                &key,
                &name,
                [x + 33, top, 120, 14],
                [221, 197, 147, 255],
            )?;
            layout::text(
                scene,
                assets,
                font,
                &format!("{key}:level"),
                &text,
                [x + 155, top, 34, 14],
                color,
            )?;
        }
        Ok(())
    }
}
