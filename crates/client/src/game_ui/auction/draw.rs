//! 961220 和 A3D578 的控件坐标均相对于窗口。宽屏平移由 Scene 统一完成。
use super::*;
use crate::{scene::ControlId, tabs::Tab};
use dnf_pvf::ui::{
    Control, Parameters, TextStyle,
    parameters::{Button, ComboBox, ListBox},
};

const IMG: &str = "interface/auctionwindow.img";
const PREFIX: &str = "game-window:auction";
const LABEL: [u8; 4] = 0xff93c5ddu32.to_le_bytes();

struct View<'a> {
    scene: &'a mut Scene,
    assets: &'a mut Assets,
    font: &'a mut Font,
    x: i32,
    y: i32,
}

impl View<'_> {
    /// 依据父窗口原点创建控件，避免把居中界面坐标写成屏幕坐标。
    fn at(&self, x: i32, y: i32) -> [i32; 2] {
        [self.x + x, self.y + y]
    }
    /// 物品行和背景沿用原 IMG 画布与修剪偏移。
    fn image(&mut self, key: &str, index: i32, x: i32, y: i32) -> Result<ControlId> {
        layout::image(
            self.scene,
            self.assets,
            &format!("{PREFIX}:{key}"),
            IMG,
            index,
            self.at(x, y),
        )
    }
    /// 按原级别和价格颜色绘制一行。
    fn text(
        &mut self,
        key: &str,
        value: &str,
        x: i32,
        y: i32,
        width: i32,
        color: [u8; 4],
    ) -> Result<ControlId> {
        layout::text(
            self.scene,
            self.assets,
            self.font,
            &format!("{PREFIX}:{key}"),
            value,
            [self.x + x, self.y + y, width, 14],
            color,
        )
    }
    /// 标题和分类只读当前安装的编号词条。
    fn label(&mut self, key: &str, id: i32, x: i32, y: i32, w: u16) -> Result<()> {
        let text = self.assets.strings.label(id)?.to_owned();
        self.auction_text(key, &text, [x, y], w, 0, LABEL)?;
        Ok(())
    }
    /// 961880 和 A3CC37 都将字体参数的对齐方式置为 2，金额向右靠齐，左端留给金币图标或标签。
    fn money(
        &mut self,
        key: &str,
        text: &str,
        [x, y]: [i32; 2],
        width: u16,
        rgba: [u8; 4],
    ) -> Result<()> {
        layout::styled_text(
            self.scene,
            self.assets,
            self.font,
            &format!("{PREFIX}:{key}"),
            text,
            [self.x + x, self.y + y],
            TextStyle {
                string_id: 0,
                width,
                alignment: 2,
                bold: false,
                outline: false,
                line_limit: 1,
                rgba,
            },
        )?;
        Ok(())
    }
    /// 通用按钮保留禁用帧和实际命中状态。
    fn button(
        &mut self,
        key: &str,
        id: i32,
        x: i32,
        y: i32,
        first: i32,
        enabled: bool,
    ) -> Result<ControlId> {
        let ctl = layout::numbered_button(
            self.scene,
            self.assets,
            self.font,
            &format!("{PREFIX}:{key}"),
            id,
            self.at(x, y),
            first,
        )?;
        SetEnableControl(self.scene, ctl, enabled)?;
        Ok(ctl)
    }
    /// 组合框切换父项后重建选项及当前选择。
    fn combo(
        &mut self,
        key: &str,
        options: &[(u16, i32)],
        choice: Option<u16>,
        placeholder: Option<i32>,
        x: i32,
        y: i32,
        width: i32,
    ) -> Result<()> {
        let items = std::iter::once(Ok(crate::scene::Item {
            text: self.assets.strings.getStr(60064)?.to_owned(),
            value: -1,
            enabled: true,
        }))
        .chain(options.iter().map(|&(v, id)| {
            Ok(crate::scene::Item {
                text: self.assets.strings.getStr(id)?.trim().to_owned(),
                value: v.into(),
                enabled: true,
            })
        }))
        .collect::<Result<Vec<_>>>()?;
        let selection = choice
            .and_then(|k| options.iter().position(|o| o.0 == k))
            .map_or(0, |i| i + 1);
        let ctl = self.scene.add_control(
            Control::new(
                format!("{PREFIX}:{key}"),
                self.at(x, y),
                Parameters::BasicComboBox(ComboBox {
                    list: ListBox {
                        width,
                        rows: items.len() as i32,
                        alignment: 0,
                        scroll_bar: false,
                        selection: selection as i32,
                    },
                    editable: false,
                    max_units: width,
                }),
            )?,
            self.assets,
        )?;
        self.scene.set_items(ctl, items)?;
        if let Some(title) = placeholder {
            // 9607A3、96086E 重置收起时的标题；主动选择“全部”时才显示第零项。
            let state = &mut self.scene.states[ctl.index()];
            state.selection = -1;
            state.text = Some(self.assets.strings.getStr(title)?.to_owned());
        }
        self.scene.states[ctl.index()].grey_disabled_combo = true;
        SetEnableControl(self.scene, ctl, !options.is_empty())
    }
    /// 9672A0 编辑框使用三段原图；金额、等级和强化只收数字。
    fn edit(
        &mut self,
        key: &str,
        text: &str,
        x: i32,
        y: i32,
        width: i32,
        max: u32,
    ) -> Result<ControlId> {
        let name = format!("{PREFIX}:{key}");
        mail::editor(
            self.scene,
            self.assets,
            self.font,
            &name,
            text,
            [self.x + x, self.y + y, width],
            max,
        )?;
        let id = self.scene.find(&name)?;
        let editor = self.scene.states[id.index()]
            .editor
            .as_mut()
            .context("auction editor")?;
        editor.digits_only = key != "name";
        if key == "name" {
            editor.placeholder = Some(self.assets.strings.getStr(60104)?.to_owned());
        }
        Ok(id)
    }
    /// 两组页签都用原组控件的选中逻辑，个人页第二组使用 AuctionWindow 31～34。
    fn tabs(&mut self, personal: bool, selected: usize) -> Result<()> {
        let mut tabs = Vec::new();
        for i in 0..2 {
            let button = if personal {
                self.scene.add_control(
                    Control::new(
                        format!("{PREFIX}:{}", ["bids", "mine"][i]),
                        self.at(99 + 104 * i as i32, 41),
                        Parameters::TextButton {
                            button: Button {
                                path: IMG.into(),
                                frames: [31, 32, 33, 34],
                            },
                            string_id: 60067 + i as i32,
                        },
                    )?,
                    self.assets,
                )?
            } else {
                self.button(
                    &format!("tab:{i}"),
                    60061 + i as i32,
                    2 + 59 * i as i32,
                    15,
                    29,
                    true,
                )?
            };
            tabs.push(Tab {
                button,
                controls: vec![],
            });
        }
        let group = self.scene.add_tab_group(tabs)?;
        self.scene.select_tab(group, selected)
    }
    /// 搜索页与个人记录页共享同一列表控件，历史累计值只在有服务端来源时显示。
    fn main(&mut self, a: &CNRDAuctionWindow, balance: u32, coupon: bool) -> Result<()> {
        let search = a.page == Page::Search;
        let mine = a.page == Page::Mine;
        self.image(
            "background",
            i32::from(!search),
            -1,
            if search { 63 } else { 40 },
        )?;
        self.image("line", 29, -2, 33)?;
        self.tabs(false, usize::from(!search))?;
        let ready = a.enabled && a.pending.is_none();
        if search {
            let f = &a.conditions;
            self.image("lens", 30, 2, 44)?;
            self.edit("name", &f.name, 22, 46, 130, 50)?;
            self.label("level", 60072, 163, 47, 28)?;
            self.label("upgrade", 60073, 325, 47, 31)?;
            // 197 的字节字段需要三位数字。公共 draw_editor 为光标预留两像素，固定右沿向 Lv 一侧扩展。
            let digits = u8::MAX.ilog10() + 1;
            let width = (self.font.width("0")? * digits as i32 + 2).max(15);
            let extra = width - 15;
            self.edit("min", &f.level[0], 192 - 2 * extra, 46, width, digits)?;
            self.edit("max", &f.level[1], 225 - extra, 46, width, digits)?;
            for (key, x, text) in [
                ("reinforce", 356, &f.enhance[0]),
                ("reinforce-max", 389, &f.enhance[1]),
            ] {
                self.edit(key, text, x, 46, 15, 2)?;
            }
            self.auction_text("level-separator", "~", [212 - extra, 47], 12, 0, LABEL)?;
            self.auction_text("enhance-separator", "~", [376, 47], 12, 0, LABEL)?;
            // 964920..964958 跳过 4 和 5，尽管 9600E0 具有对应词条。
            self.combo(
                "rarity",
                &[(0, 60093), (1, 60094), (2, 60095), (3, 60096)],
                f.rarity.map(u16::from),
                (!f.rarity_chosen).then_some(60063),
                250,
                42,
                67,
            )?;
            self.button("search", 60065, 413, 40, 12, ready)?;
            self.button("reset", 60066, 480, 40, 66, ready)?;
            for i in 0..3 {
                let y = i as i32 * 37;
                self.label(&format!("filter:{i}"), 60069 + i as i32, 4, 71 + y, 88)?;
                // 9619B9、961B5E、95FFF9 只隐藏没有下级的选择框，分类标题仍由 961220 绘制。
                let options = f.options(i);
                if options.is_empty() {
                    continue;
                }
                self.combo(
                    &format!("category:{i}"),
                    &options,
                    f.group[i],
                    (i == 0 && !f.category_chosen).then_some(60092),
                    2,
                    83 + y,
                    86,
                )?;
            }
        } else {
            for (i, y) in [46, 66, 96, 126, 156, 186, 216, 246]
                .into_iter()
                .enumerate()
            {
                let text = self.assets.strings.getStr(60074 + i as i32)?.to_owned();
                self.auction_text(&format!("record:{i}"), &text, [4, y], 84, 0, LABEL)?;
            }
            let r = &a.record;
            for (i, value) in [r.listings, r.cancellations, r.bids]
                .into_iter()
                .enumerate()
            {
                let text = self
                    .assets
                    .strings
                    .getStr(60082)?
                    .replace("%d", &value.to_string());
                // 9615F7 保持标题的 84 像素宽度，次数和金额共用右边界。
                self.auction_text(
                    &format!("times:{i}"),
                    &text,
                    [4, 81 + i as i32 * 30],
                    84,
                    2,
                    LABEL,
                )?;
            }
            for (i, value) in [
                r.income,
                r.expense,
                r.income.wrapping_sub(r.expense),
                r.reputation().into(),
            ]
            .into_iter()
            .enumerate()
            {
                self.auction_text(
                    &format!("amount:{i}"),
                    &(value as i32).to_string(),
                    [4, 171 + i as i32 * 30],
                    84,
                    2,
                    LABEL,
                )?;
            }
            self.tabs(true, usize::from(mine))?;
        }
        self.list(a, coupon, balance)?;
        self.button("action:0", 60056, 0, 276, 66, ready)?;
        // 966478..9664D6 先点底栏切换指针，然后取目标行，按钮无需预先选中挂单。
        if mine {
            self.button("withdraw", 60060, 203, 276, 12, ready)?;
        } else if a.page == Page::Search {
            self.button("action:1", 60057, 203, 276, 12, ready)?;
        }
        self.button("action:2", 60058, 262, 276, 12, ready && !mine)?;
        self.button("exit", 60059, 321, 276, 12, true)?;
        self.money("balance", &currency_number(balance), [442, 283], 120, LABEL)?;
        Ok(())
    }
    /// 961258 和 A3CA9B 对个人记录及拍卖行文字打开样式 +1 描边，页脚 A3BC01 单独关闭。
    fn auction_text(
        &mut self,
        key: &str,
        text: &str,
        [x, y]: [i32; 2],
        width: u16,
        alignment: u8,
        rgba: [u8; 4],
    ) -> Result<ControlId> {
        layout::styled_text(
            self.scene,
            self.assets,
            self.font,
            &format!("{PREFIX}:{key}"),
            text,
            [self.x + x, self.y + y],
            TextStyle {
                string_id: 0,
                width,
                alignment,
                bold: false,
                outline: true,
                line_limit: 1,
                rgba,
            },
        )
    }
    /// A3DFD4..A3E022、BB4790 三个菜单项按原图高度排列，隐藏项也占高度。
    fn row_menu(&mut self, a: &CNRDAuctionWindow) -> Result<()> {
        let Some(p) = a.selected() else {
            return Ok(());
        };
        let Some([left, top]) = a.menu_origin else {
            return Ok(());
        };
        let path = "interface/popup02.img";
        let [w, h] = self.assets.sprite(path, 106)?.canvas;
        let [x, y] = self.at(left, top);
        let mut rect = [x, y, w, 0];
        self.scene.begin_modal();
        // BB4330 的列表容器独立于三个按钮。窗口本体命中不得占用第一条命令的编号。
        self.text("menu", "", left, top, w, [255; 4])?;
        for (i, (mode, name, first)) in [
            (RowMode::Bid, "bid", 109),
            (RowMode::Buy, "buy", 106),
            (RowMode::Withdraw, "withdraw", 116),
        ]
        .into_iter()
        .enumerate()
        {
            let visible = match a.page {
                Page::Search => mode != RowMode::Withdraw,
                Page::Bids => mode == RowMode::Buy,
                Page::Mine => mode == RowMode::Withdraw,
            };
            if !visible {
                continue;
            }
            let row_y = y + h * i as i32;
            if rect[3] == 0 {
                rect[1] = row_y;
            }
            rect[3] += h;
            let button = self.scene.add_control(
                Control::new(
                    format!("{PREFIX}:menu:{name}"),
                    [x, row_y],
                    Parameters::Button(Button {
                        path: path.into(),
                        frames: [first, first + 1, first + 2, first],
                    }),
                )?,
                self.assets,
            )?;
            SetEnableControl(self.scene, button, mode.enabled(a.page, &p.row))?;
        }
        self.scene.register_popup_menu(
            crate::control_windows::CNRDPopupMenu::Auction(p.row.id),
            rect,
        )
    }
    /// A3D5E6 起的六组列头使用原图 normal、hover、pressed 三个状态。
    fn list(&mut self, a: &CNRDAuctionWindow, coupon: bool, balance: u32) -> Result<()> {
        let x = 95;
        let y = 68;
        for (i, left) in [0, 57, 195, 219, 255, 330].into_iter().enumerate() {
            let first = 3 + i as i32 * 4;
            let label = if i == 4 && a.page == Page::Mine {
                60158
            } else {
                60152 + i as i32
            };
            // A3C00D..A3C042 先叠加悬停光，前面的文字按钮负责排序和按下帧。
            let [w, h] = self.assets.sprite(IMG, first)?.canvas;
            window::hover_hit(
                self.scene,
                self.assets,
                self.font,
                &format!("{PREFIX}:column-light:{i}"),
                [self.x + x + left, self.y + y, w, h],
                IMG,
                first + 1,
            )?;
            let ctl = self.scene.add_control(
                Control::new(
                    format!("{PREFIX}:column:{i}"),
                    self.at(x + left, y),
                    Parameters::TextButton {
                        button: Button {
                            path: IMG.into(),
                            frames: [first, first, first + 2, first + 2],
                        },
                        string_id: label,
                    },
                )?,
                self.assets,
            )?;
            if let Some(&(_, descending)) = a.order.iter().find(|&&(column, _)| column == i) {
                // A3D1E2、A3D1FC 追加 EB9C44 或 EB9C40 的单个方向字形。
                let arrow = if descending { '▼' } else { '▲' };
                let title = self.assets.strings.getStr(label)?;
                self.scene
                    .set_text(ctl, &format!("{title}{arrow}"), self.font)?;
            }
            self.scene.register_help_text(
                ctl,
                [0, 0, w, h],
                [60, 40],
                self.assets.strings.getStr(60163)?.to_owned(),
            )?;
        }
        // A3B330 先排满本页控件，空行仍绘制底图。最后一档把第五行留给页脚。
        let max = a.scroll_max();
        let scroll = (a.start - a.page_begin()).min(max);
        for i in 0..VISIBLE.min(ROWS_PER_PAGE - scroll) {
            let top = y + 18 + 37 * i as i32;
            if let Some(p) = a.rows.get(a.start + i) {
                self.row(p, x, top, balance)?;
            } else {
                self.image(&format!("empty:{i}"), 27, x, top)?;
            }
        }
        let key = format!("{PREFIX}:scroll");
        // BC5700 将上下箭头高度加到 150 像素轨道上，滚轮额外覆盖第五行下缘。
        layout::vertical_scroll(
            self.scene,
            self.assets,
            &key,
            [self.x + x, self.y + y + 18, 480, 176],
            max.try_into()?,
            scroll,
        )?;
        let bar = self.scene.find(&key)?;
        SetEnableControl(self.scene, bar, a.row_mode != RowMode::Menu)?;
        self.scene
            .register_scroll_region(bar, [-471, 0, 484, 185])?;
        if scroll != max {
            return Ok(());
        }
        self.image("footer", 2, x, y + 166)?;
        layout::image(
            self.scene,
            self.assets,
            &format!("{PREFIX}:page-base"),
            layout::COMMON,
            33,
            self.at(x + 193, y + 178),
        )?;
        let offset = if a.page == Page::Search {
            a.search.as_ref().map_or(0, |s| s.offset)
        } else {
            0
        };
        let start = offset + a.page_begin() as u32;
        for (key, dx, first, enabled) in [
            ("prev", 198, 34, start > 0),
            ("next", 258, 38, start + (ROWS_PER_PAGE as u32) < a.total),
        ] {
            let ctl = self.scene.add_control(
                Control::new(
                    format!("{PREFIX}:{key}"),
                    self.at(x + dx, y + 181),
                    Parameters::Button(Button {
                        path: layout::COMMON.into(),
                        frames: [first, first + 1, first + 2, first + 3],
                    }),
                )?,
                self.assets,
            )?;
            SetEnableControl(self.scene, ctl, enabled)?;
        }
        let page = start / ROWS_PER_PAGE as u32 + 1;
        let pages = a.total.div_ceil(ROWS_PER_PAGE as u32).max(1);
        layout::styled_text(
            self.scene,
            self.assets,
            self.font,
            &format!("{PREFIX}:page"),
            &format!("{page}/{pages}"),
            self.at(x + 220, y + 183),
            TextStyle {
                string_id: 0,
                width: 35,
                alignment: 1,
                bold: false,
                outline: false,
                line_limit: 1,
                rgba: [255; 4],
            },
        )?;
        for (i, n) in [a.total, a.rows.len() as u32].into_iter().enumerate() {
            let text = self
                .assets
                .strings
                .getStr(60164 + i as i32)?
                .replace("%d", &n.to_string());
            self.money(
                &format!("count:{i}"),
                &text,
                [x + 324, y + 171 + 16 * i as i32],
                135,
                LABEL,
            )?;
        }
        if a.page == Page::Mine {
            let text = self
                .assets
                .strings
                .getStr(60166)?
                .replacen("%d", &a.rows.len().to_string(), 1)
                .replacen("%d", if coupon { "30" } else { "10" }, 1);
            self.text("capacity", &text, x + 9, y + 179, 135, LABEL)?;
        }
        Ok(())
    }
    /// A3CA53..A3CF94 物品说明上下文 22，外框与行点击命中同一挂单。
    fn row(&mut self, p: &Preview, x: i32, y: i32, balance: u32) -> Result<()> {
        let r = &p.row;
        let k = format!("row:{}", r.id);
        self.image(&format!("{k}:bg"), 27, x, y)?;
        let ctl = window::hover_hit(
            self.scene,
            self.assets,
            self.font,
            &format!("{PREFIX}:{k}"),
            [self.x + x, self.y + y, 468, 36],
            IMG,
            28,
        )?;
        // A3CA4E 直接叠画 28，不用表头的相加模式，也不随选中行持久保留。
        if let Some(frame) = self.scene.activation_hover.get_mut(&ctl.index()) {
            frame.effect = 0;
        }
        let pos = self.at(x + 5, y + 5);
        item_icon(
            self.scene,
            self.assets,
            &format!("{PREFIX}:icon:{}", r.id),
            r.item.id,
            pos,
        )?;
        self.scene.item_slot(
            ctl,
            pos,
            item_info::AUCTION_ITEM,
            super::super::emblem::TEMP_SPACE,
            0,
            Some(&r.item),
        );
        let cat = self.assets.equipped_catalog()?;
        let enhance = if cat.0.get(&r.item.id).is_some_and(|e| e.slot <= 8) {
            0
        } else {
            r.item.attribute & 31
        };
        // A3CE7E 使用 +%d 格式，即使没有强化也保留 +0。
        let enhance = format!("+{enhance}");
        // 484990 的参数为 26 字节，截短时保留 11 个 UTF-16 单元和 D20844 的三个点。
        let short;
        let name = if p.name.encode_utf16().count() > 13 {
            short = String::from_utf16_lossy(&p.name.encode_utf16().take(11).collect::<Vec<_>>())
                + "...";
            &short
        } else {
            &p.name
        };
        let level = p.level.to_string();
        let time = self
            .assets
            .strings
            .getStr(60159)?
            .replace("%d", &r.hours.to_string());
        for (key, value, dx, color) in [
            ("enhance", &enhance, 37, p.color),
            ("name", name, 61, p.color),
            ("level", &level, 200, LABEL),
            ("time", &time, 223, LABEL),
            ("seller", &r.name, 260, LABEL),
        ] {
            let text_key = format!("{k}:{key}");
            self.auction_text(&text_key, value, [x + dx, y + 13], 270, 0, color)?;
        }
        for (i, (id, value)) in [(60058, r.buyout), (60161, r.price)]
            .into_iter()
            .enumerate()
        {
            if value == u32::MAX {
                continue;
            }
            let top = y + 5 + i as i32 * 16;
            // A3CBAC 和 A3CD01 使用无符号 jae，余额刚好相等时也显示红色。
            let color = if value >= balance {
                0xff3232ffu32.to_le_bytes()
            } else if i == 0 {
                0xff00b1ffu32.to_le_bytes()
            } else {
                LABEL
            };
            let label = self.assets.strings.getStr(id)?.to_owned();
            let label_key = format!("{k}:label:{i}");
            self.auction_text(&label_key, &label, [x + 335, top], 270, 0, color)?;
            let text = self
                .assets
                .strings
                .getStr(60160)?
                .replace("%s", &currency_number(value));
            let price_key = format!("{k}:price:{i}");
            self.auction_text(&price_key, &text, [x + 382, top], 81, 2, color)?;
        }
        if r.average != u32::MAX {
            self.scene.register_help_text(
                ctl,
                [330, 0, 121, 37],
                [280, 30],
                self.assets
                    .strings
                    .getStr(60162)?
                    .replace("%s", &currency_number(r.average)),
            )?;
        }
        Ok(())
    }
    /// 963245..963345 只为正数绘制两个独立的金额提示。962A00 按亿、万、余数拼接原词条。
    fn price_popup(&mut self, key: &str, digits: &str, y: i32) -> Result<()> {
        let Some(amount) = digits.parse::<u32>().ok().filter(|&n| n > 0) else {
            return Ok(());
        };
        let mut value = String::new();
        for (part, unit) in [
            (amount / 100_000_000, 6379),
            (amount / 10_000 % 10_000, 6378),
        ] {
            if part != 0 {
                value.push_str(&part.to_string());
                value.push_str(self.assets.strings.getStr(unit)?);
            }
        }
        if amount % 10_000 != 0 {
            value.push_str(&(amount % 10_000).to_string());
        }
        value.push_str(self.assets.strings.getStr(5486)?);
        // EAE080+24 → A3E820 → A3E4C0 的锚点 2 对应上方居中、Popup 63..71。
        let id = self.text(key, &value, 205, y, u16::MAX.into(), [255; 4])?;
        self.scene
            .set_text_layout(id, crate::scene::TextLayout::Popup { selected: false })
    }
    /// 962E10 先画固定标题和行标签，再画当前物品。单价格式由 48BE60 的类型位决定。
    fn registry(&mut self, draft: &Registry, ready: bool) -> Result<()> {
        let panel = self.image("registry-base", 35, -1, 18)?;
        self.label("place-item", 60133, 40, 30, 186)?;
        let pos = self.at(2, 21);
        let slot = self.text("remove", "", 2, 21, 28, LABEL)?;
        self.scene
            .activation_rects
            .insert(slot.index(), [pos[0], pos[1], 29, 29]);
        let mut item = draft.item.clone();
        let mut stackable = false;
        if let Some(item) = item.as_mut() {
            let cat = self.assets.equipped_catalog()?;
            stackable = cat.1.stackables.contains_key(&item.id);
            if stackable {
                item.additional = draft.count;
            }
            item_icon(
                self.scene,
                self.assets,
                &format!("{PREFIX}:item"),
                item.id,
                pos,
            )?;
        }
        self.scene.item_slot(
            slot,
            pos,
            item_info::AUCTION_ITEM,
            super::super::emblem::TEMP_SPACE,
            0,
            item.as_ref(),
        );
        // 963182..9631A8 对两个端点均作包含比较，图标自身仍为 28×28。
        self.scene.touch_cell_size(29, 29);
        self.scene.item_route(
            slot,
            super::super::emblem::TEMP_SPACE,
            None,
            self.assets.equipped_catalog()?,
        );
        for (i, top) in [60, 87, 112, 136].into_iter().enumerate() {
            self.label(&format!("registry-label:{i}"), 60134 + i as i32, 4, top, 78)?;
        }
        let text = self
            .assets
            .strings
            .getStr(if stackable { 60138 } else { 60139 })?
            .replace("%d", &draft.average.unwrap_or_default().to_string());
        self.auction_text("average", &text, [81, 60], 270, 0, LABEL)?;
        let editable = ready && draft.item.is_some() && draft.average.is_some();
        for (i, key) in ["opening", "instant"].into_iter().enumerate() {
            let ctl = self.edit(key, &draft.prices[i], 81, 87 + 24 * i as i32, 143, 9)?;
            SetEnableControl(self.scene, ctl, editable)?;
            if editable && draft.focused_price == Some(i) {
                self.scene.focus(Some(ctl))?;
            }
        }
        let deposit = self
            .assets
            .strings
            .getStr(60139)?
            .replace("%d", &DEPOSIT.to_string());
        // 9630EE 固定传入 5。成交费率单独由服务器按登记时权益结算。
        let fee = self
            .assets
            .strings
            .getStr(60140)?
            .replace("%d", "5")
            .replace("%%", "%");
        self.auction_text("deposit", &deposit, [50, 136], 270, 0, LABEL)?;
        self.auction_text("fee", &fee, [135, 136], 270, 0, LABEL)?;
        // 962711 和 96276B 按窗口坐标检测整条押金行和左侧报价标签。底图起点为 (-1,18)。
        for (id, area, anchor) in [
            (60126, [5, 118, 225, 17], [101, 138]),
            (60127, [5, 69, 71, 49], [101, 69]),
        ] {
            self.scene.register_help_text(
                panel,
                area,
                anchor,
                self.assets.strings.getStr(id)?.to_owned(),
            )?;
        }
        let submit = editable && draft.prices.iter().any(|text| !text.is_empty());
        self.button("ok", 60125, 56, 159, 12, submit)?;
        self.button("cancel", 60059, 114, 159, 12, true)?;
        self.price_popup("opening-text", &draft.prices[0], 98)?;
        self.price_popup("instant-text", &draft.prices[1], 122)?;
        Ok(())
    }
    /// 74 号窗口的竞拍输入仅在提交时解释数字。
    fn bid(&mut self, amount: &str) -> Result<()> {
        // 961E68 与 96342F..96346B 保留金额标签和输入框的原位置与宽度。
        self.label("bid-label", 60147, 1, 25, 270)?;
        let left = 38;
        let edit = self.edit("amount", amount, left, 24, 136, 18)?;
        self.scene.focus(Some(edit))?;
        // 960F78..960FB0 的帮助区是窗口左侧从 0 到 25 的窄条。
        self.scene.register_help_text(
            edit,
            [-left, -24, 26, 6 * 13 + 1],
            [5 - left, 10 - 24],
            self.assets.strings.getStr(60146)?.replace("%d", "5"),
        )?;
        self.button("ok", 60144, 34, 52, 12, true)?;
        self.button("cancel", 60145, 91, 52, 12, true)?;
        Ok(())
    }
}

/// 76 和 77 共用 144 像素的按字形折行和动态行高。
fn question(assets: &Assets, action: &Confirmation, warning: bool) -> Result<String> {
    Ok(match action {
        Confirmation::Cancel(_) => assets.strings.getStr(60149)?.to_owned(),
        Confirmation::Buy(_, _, name) if !warning => {
            assets.strings.getStr(60148)?.replace("%s", name)
        }
        Confirmation::Buy(..) => assets.strings.getStr(60151)?.replace("%d", "10"),
        Confirmation::Bid(..) => assets.strings.getStr(60150)?.replace("%d", "10"),
    })
}

impl GameUi {
    /// 只在当前窗口范围登记控件。登记窗下层物品栏可操作，问答框禁止命中下层。
    pub(in crate::game_ui) fn draw_auction(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        win: &IRDWindow,
    ) -> Result<()> {
        let a = &self.auction;
        let [x, y] = win.position;
        let focused = self.manager.focused(win.handle);
        let coupon = self.data.premium_seconds(29) > 0;
        if win.kind == MAIN {
            let title = window::title(assets, 21228, assets.key_name(58)?)?;
            let frame = window::frame(
                scene,
                assets,
                font,
                win,
                window::FrameStyle {
                    name: PREFIX,
                    cells: [48, 23],
                    accessory: 13,
                    title: &title,
                },
                focused,
            )?;
            View {
                scene,
                assets,
                font,
                x,
                y,
            }
            .main(
                a,
                self.data.inventory.currency(0).unwrap_or_default(),
                coupon,
            )?;
            frame.finish(scene, win.handle.generation, focused)?;
            if a.row_mode == RowMode::Menu {
                View {
                    scene,
                    assets,
                    font,
                    x,
                    y,
                }
                .row_menu(a)?;
            }
            return Ok(());
        }
        if win.kind != REGISTER {
            scene.begin_modal();
        }
        let first = ControlId(scene.document().controls.len());
        let mut lines = vec![];
        let (title, cells, point) = match win.kind {
            REGISTER => (60056, [19, 14], [x, y]),
            BID => (60143, [15, 6], [x, y]),
            BUY | WARNING => {
                let text = question(
                    assets,
                    a.confirm.as_ref().context("auction confirmation")?,
                    win.kind == WARNING,
                )?;
                lines = layout::lines(font, &text, 144)?;
                let rows = lines.len() as i32 + 5;
                (
                    21080,
                    [14, rows],
                    // A3A02E、A3A193 按触发时的鼠标位置钳制，重绘时不再跟随鼠标。
                    [
                        (crate::global::window::GetMouseXPos([x, y]) - 125).clamp(0, 640 - 14 * 12),
                        (crate::global::window::GetMouseYPos([x, y]) + 31 - rows * 13)
                            .clamp(0, 480 - rows * 13),
                    ],
                )
            }
            _ => unreachable!(),
        };
        let rect = crate::dialog::popup_frame(
            scene,
            assets,
            font,
            &assets.strings.getStr(title)?.to_owned(),
            cells,
            point,
            &format!("{PREFIX}:dismiss"),
            "game-window:auction:popup",
            focused,
        )?;
        let [x, y, w, h] = rect;
        let mut view = View {
            scene,
            assets,
            font,
            x,
            y,
        };
        match win.kind {
            REGISTER => view.registry(&a.registry, a.pending.is_none())?,
            BID => view.bid(&a.bid)?,
            _ => {
                for (i, text) in lines.iter().enumerate() {
                    view.text(
                        &format!("message:{i}"),
                        text,
                        12,
                        18 + i as i32 * 13,
                        144,
                        [255; 4],
                    )?;
                }
                view.button("ok", 21400, 23, h - 37, 12, true)?;
                view.button("cancel", 21401, 92, h - 37, 12, true)?;
            }
        }
        let drag = if matches!(win.kind, REGISTER | BID) {
            [x - 12, y - 25, w, 36]
        } else {
            [0; 4]
        };
        // 96272D 包含登记窗 x+228，960F93 包含竞拍窗 y+高度。Scene 的矩形右界、下界不包含在内。
        // 保留拖动原点，只把对应边缘交给本窗口，避免悬停时被下层列表拦走。
        let hit = [
            x,
            y,
            w + i32::from(win.kind == REGISTER),
            h + i32::from(win.kind == BID),
        ];
        scene.register_window(first, win.handle.generation, hit, drag, focused)
    }
}
