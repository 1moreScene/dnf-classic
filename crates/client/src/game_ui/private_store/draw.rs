//! 店主和访客窗口共用 9844B0 的商品格、角色预览和标题。
use super::*;
const IMG: &str = "interface/privatestorewindow2.img";
const BOARD: &str = "character/common/privatestore/donkey/store.img";

impl Stores {
    /// 与角色、宠物、NPC 和地图层一起排序。同一只驴子在营业期间只绘制摊位。
    pub(crate) fn town_objects(&self, town: &TownScene) -> Vec<(u16, [i32; 2])> {
        if town.private {
            return Vec::new();
        }
        self.stalls
            .iter()
            .filter(|(_, s)| (s.town, s.area) == (town.entry.town, town.entry.area))
            .map(|(&id, s)| (id, s.position.map(i32::from)))
            .chain(
                self.followers
                    .iter()
                    .filter(|(id, _)| !self.stalls.contains_key(*id))
                    .map(|(&id, follower)| (id, follower.position())),
            )
            .collect()
    }

    /// 49FBF0 的两种状态由同一对象切换，图像走通常的场景动画时钟。
    pub(crate) fn draw_town_object(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        id: u16,
        [x, y]: [i32; 2],
    ) -> Result<()> {
        if !self.stalls.contains_key(&id) {
            return self.followers.get(&id).context("缺少跟随对象")?.draw(
                scene,
                assets,
                [x, y],
                id,
            );
        }
        // 49F100、49F111 用纹理 +1E、+1C 的裁剪高宽定位，B96F8C 另加裁剪原点。
        let rug = assets.sprite(BOARD, 3)?;
        let [width, height] = [rug.width as i32, rug.height as i32];
        layout::image(
            scene,
            assets,
            &format!("private:carpet:{id}"),
            BOARD,
            3,
            [x - width / 2, y - 3 * height / 2],
        )?;
        let store = scene.add_control(
            Control::new(
                format!("private:store:{id}"),
                [x, y],
                Parameters::Animation {
                    path: "character/common/privatestore/donkey/store.ani".into(),
                },
            )?,
            assets,
        )?;
        scene.use_game_animation(store, assets, false)
    }
}

/// 49FF36 与 98467A 都由等级和角色名组成店主行，D180D0 是单个空格。
fn seller_label(seller: &Character) -> String {
    format!("Lv.{} {}", seller.level, seller.name)
}

/// 49DFCF 的店铺从 ANI 读取画布与帧时长，标题按 Store.img 原画布居中。
fn booth(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    id: u16,
    stall: &Stall,
    seller: Option<&Character>,
    [x, y]: [i32; 2],
) -> Result<()> {
    let [w, h] = assets.sprite(BOARD, 0)?.canvas;
    let left = x - w / 2;
    let top = y - 3 * h;
    let key = format!("private:enter:{id}");
    let base = layout::image(scene, assets, &format!("{key}:base"), BOARD, 0, [left, top])?;
    scene.set_alpha(base, 0x78)?;
    window::hover_hit(scene, assets, font, &key, [left, top, w, h], BOARD, 1)?;
    // 49EFB1..49F031 的标题和摊位主体为两个命中区，中间空白不接收浏览。
    // 49EFF8..49F031 上下界都取整除后的半高，奇数高的最后一行不命中。
    // 49FDA6 检查的是同一对象，鼠标指向摊位本体时仍在标题位置绘制第 1 帧。
    let body = [left, y - h / 2, w, 2 * (h / 2)];
    let hit = window::hover_hit(
        scene,
        assets,
        font,
        &format!("private:body:{id}"),
        [left, top, w, h],
        BOARD,
        1,
    )?;
    scene.activation_rects.insert(hit.index(), body);
    let fallback;
    let title = match stall.title.as_deref() {
        Some(s) => s,
        None => {
            fallback = assets.strings.getStr(1335)?.to_owned();
            &fallback
        }
    };
    // 49FE5E..49FF1B 按宽字符串长度分行。985A70 接收的首行上限固定为 10。
    let lines = if title.encode_utf16().count() > 20 {
        let split = title
            .char_indices()
            .nth(10)
            .map(|(i, _)| i)
            .unwrap_or(title.len());
        vec![&title[..split], &title[split..]]
    } else {
        vec![title]
    };
    let start = top + if lines.len() > 1 { 10 } else { 18 };
    for (line, text) in lines.into_iter().take(2).enumerate() {
        let width = font.width(&text)?;
        layout::text(
            scene,
            assets,
            font,
            &format!("private:caption:{id}:{line}"),
            &text,
            [x - width / 2, start + 16 * line as i32, width, 16],
            [255, 177, 0, 255],
        )?;
    }
    // 49FE55 先加 10，4A0012 再加 32。姓名固定在标题下面，不随标题行数移动。
    if let Some(seller) = seller {
        let text = seller_label(seller);
        let width = font.width(&text)?;
        layout::text(
            scene,
            assets,
            font,
            &format!("private:owner:{id}"),
            &text,
            [x - width / 2, top + 42, width, font.height],
            [255; 4],
        )?;
    }
    Ok(())
}

impl GameUi {
    /// 跟随当前区域刷新角色预览，场景摊位在 HUD 下层，输入命中遵循现有控件遮挡次序。
    pub(crate) fn draw_private_stalls(
        &mut self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        town: &TownScene,
        character: &Character,
    ) -> Result<()> {
        let s = &mut self.private_store;
        s.stalls
            .retain(|_, v| (v.town, v.area) == (town.entry.town, town.entry.area));
        if let Some(w) = &mut s.window {
            w.seller = if w.visitor {
                town.players.get(&w.owner).map(|p| p.character.clone())
            } else {
                Some(character.clone())
            };
        }
        if town.private {
            return Ok(());
        }
        let screen = |[x, y]: [i32; 2]| {
            town.world
                .screen_position([x, y, 0], dnf_pvf::town::Layer::Normal)
        };
        for (&actor, stall) in &s.stalls {
            let seller = if actor == town.entry.actor_id {
                Some(character)
            } else {
                town.players.get(&actor).map(|player| &player.character)
            };
            booth(
                scene,
                assets,
                font,
                actor,
                stall,
                seller,
                screen(stall.position.map(i32::from)),
            )?;
        }
        let actor = town.entry.actor_id;
        if !s.stalls.contains_key(&actor)
            && let Some(follower) = s.followers.get(&actor)
        {
            follower.controls(scene, assets, font, screen(follower.position()))?;
        }
        Ok(())
    }

    /// 984D90 创建展示窗，9844B0 共用外观、十四格和单价。出售或浏览时屏蔽背包操作。
    pub(in crate::game_ui) fn draw_private_store(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        let Some(w) = &self.private_store.window else {
            return Ok(());
        };
        if w.visitor || w.selling {
            scene.begin_item_modal();
        }
        let handle = self.manager.find(STORE).context("缺少个人商店常驻窗口")?;
        let [x, y] = self.manager.window(handle)?.position;
        let title = assets.strings.getStr(19082)?.to_owned();
        let frame = window::frame_at(
            scene,
            assets,
            font,
            [x, y],
            true,
            window::FrameStyle {
                name: "private",
                cells: [20, 20],
                accessory: 0,
                title: &title,
            },
            w.dialog.is_none() && self.manager.focused(handle),
            None,
        )?;
        layout::image(scene, assets, "private:inside", IMG, 0, [x + 3, y + 19])?;
        layout::image(scene, assets, "private:portrait", IMG, 1, [x + 5, y + 21])?;
        if let Some(seller) = &w.seller {
            let [width, height] = assets.sprite(IMG, 1)?.canvas;
            AppearanceMotion::add_preview_rect(
                scene,
                assets,
                seller,
                "private:appearance",
                [x + 5, y + 21, width, height],
            )?;
            if w.selling || w.visitor {
                layout::text(
                    scene,
                    assets,
                    font,
                    "private:seller",
                    &seller_label(seller),
                    [x + 92, y + 31, 139, font.height],
                    [255; 4],
                )?;
            }
        }
        if !w.visitor && !w.selling {
            let key = "private:title-input";
            // 985320→BA2730 的双参数构造不装三段皮肤。982989 初次打开时焦点在标题栏。
            let id = scene.add_control(
                Control::new(
                    key,
                    [x + 87, y + 58],
                    Parameters::EditBox(dnf_pvf::ui::parameters::EditBox {
                        background: None,
                        size: [140, 14],
                        max_units: 39,
                        text_width_limit: 140,
                        string_id: 0,
                    }),
                )?,
                assets,
            )?;
            scene.set_edit_color(id, [255; 4])?;
            scene.set_text(id, &w.title, font)?;
            if w.title_focus && w.dialog.is_none() {
                scene.focus(Some(id))?;
            }
            let field = scene.states[id.index()]
                .editor
                .as_mut()
                .context("个人商店标题")?;
            field.gbk_limit = Some(40);
            field.placeholder = Some(assets.strings.getStr(1334)?.to_owned());
        } else {
            // 98479C..98484D 的标题取 (82,51) 区域内缩各 10，超过 24 字的尾部加省略号。
            let mut title = w.title.chars().take(24).collect::<String>();
            if title != w.title {
                title.push_str("...");
            }
            layout::text(
                scene,
                assets,
                font,
                "private:label:0",
                &title,
                [x + 92, y + 61, 139, font.height],
                [255; 4],
            )?;
        }
        for slot in 0..SLOTS {
            let at = [
                x + 9 + i32::from(slot % 7) * 32,
                y + 115 + i32::from(slot / 7) * 32,
            ];
            let item = w.lots.get(&slot).map(|l| &l.item);
            if let Some(i) = item {
                item_icon(scene, assets, &format!("private:item:{slot}"), i.id, at)?;
            }
            scene.private_store_slot(
                frame.first,
                at,
                slot,
                w.lots.get(&slot).map(|l| (&l.item, l.price)),
            );
        }
        scene.item_route(frame.first, SPACE, None, assets.equipped_catalog()?);
        let mut button = |key: &str, dx, dy, n| -> Result<()> {
            scene.add_control(
                Control::new(
                    format!("private:{key}"),
                    [x + dx, y + dy],
                    Parameters::Button(Button {
                        path: IMG.into(),
                        frames: [n, n + 1, n + 2, n + 3],
                    }),
                )?,
                assets,
            )?;
            Ok(())
        };
        if w.visitor {
            button("buy", 105, 184, 28)?;
        } else {
            if !w.selling {
                button("insert", 84, 184, 12)?;
                button("remove", 126, 184, 16)?;
            }
            button("open", 41, 222, 20)?;
            button("cancel", 127, 222, 24)?;
        }
        if w.selling {
            scene.set_disabled(scene.find("private:open")?, true)?;
        }
        frame.finish(scene, handle.generation, self.manager.focused(handle))?;
        match &w.dialog {
            Some(Dialog::Price { pointer, price, .. }) => {
                price_popup(scene, assets, font, *pointer, price)?
            }
            Some(Dialog::Buy { count, lot, .. }) => {
                let label = name(assets, &lot.item)?;
                // 9AFE3C 只判断件数，购买单件消耗品也直接使用名称。
                let mut msg = if *count == 1 {
                    label
                } else {
                    assets
                        .strings
                        .getStr(949)?
                        .replacen("%s", &label, 1)
                        .replacen("%d", &count.to_string(), 1)
                };
                msg.push_str(assets.strings.getStr(950)?);
                msg.push_str(&currency_number(lot.price.saturating_mul(*count)));
                msg.push_str(assets.strings.getStr(951)?);
                let rect = window::question_frame(scene, assets, font, &msg, "private:edit", 5)?;
                let [x, y, _, h] = rect;
                for (key, label, dx) in [("ok", 21600, 23), ("cancel", 21401, 92)] {
                    layout::numbered_button(
                        scene,
                        assets,
                        font,
                        &format!("private:edit:{key}"),
                        label,
                        [x + dx, y + h - 37],
                        12,
                    )?;
                }
                scene.register_window(scene.id(scene.modal_start)?, 0, rect, [0; 4], true)?;
            }
            None => {}
        }
        Ok(())
    }
}

/// A6D38F、A6D6D5 的标价框以指针为中心，沿用 Popup.img 的价格面板。
fn price_popup(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    pointer: [i32; 2],
    price: &str,
) -> Result<()> {
    let path = "interface/popup.img";
    let [w, h] = assets.sprite(path, 211)?.canvas;
    let x = (crate::global::window::GetMouseXPos(pointer) - w / 2).clamp(0, 640 - w);
    let y = (crate::global::window::GetMouseYPos(pointer) - h / 2).clamp(0, 480 - h);
    scene.begin_modal();
    layout::image(scene, assets, "private:edit:panel", path, 211, [x, y])?;
    let id = scene.add_control(
        Control::new(
            "private:price",
            [x + 38, y + 17],
            Parameters::EditBox(dnf_pvf::ui::parameters::EditBox {
                background: None,
                size: [70, font.height],
                max_units: 9,
                text_width_limit: 70,
                string_id: 0,
            }),
        )?,
        assets,
    )?;
    scene.set_edit_color(id, [255, 227, 171, 255])?;
    scene.set_text(id, price, font)?;
    scene.focus(Some(id))?;
    scene.states[id.index()]
        .editor
        .as_mut()
        .context("个人商店单价")?
        .digits_only = true;
    // A6D786、A6D7E0 保留原按钮位置。与数量框共用中文词条及四态底图，避免原图中的英文。
    for (key, dx, label) in [("ok", 25, 21400), ("cancel", 86, 21401)] {
        layout::numbered_button(
            scene,
            assets,
            font,
            &format!("private:edit:{key}"),
            label,
            [x + dx, y + 41],
            12,
        )?;
    }
    scene.register_window(scene.id(scene.modal_start)?, 0, [x, y, w, h], [0; 4], true)
}
