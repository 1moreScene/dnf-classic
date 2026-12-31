//! 953C80、955EEF、A33F90。制作表以已学习的配方为准，不再要求持有图纸。
use crate::global::window::{OpenPopupWindow, SetEnableControl};
use super::{GameUi, IRDWindow, WindowKind, item_inventory::item_icon, window};
use crate::{
    assets::Assets,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};

const ENCHANTER: WindowKind = WindowKind::Resident(23);
const WINDOW: WindowKind = WindowKind::Resident(20);

/// A0AC26 和制作窗口同用 EXJ 的当前级上限、称号和词条 44046。
pub(super) fn expert_title(assets: &Assets, job: u8, exp: u32) -> Result<String> {
    if job == 0 {
        return Ok(assets.strings.getStr(19017)?.to_owned());
    }
    let table = assets.equipped_catalog()?.1.expert_job(job).context("missing EXJ")?;
    let rank = table.rank(exp);
    let upper = table.experience.get(rank.saturating_sub(1)).context("missing EXJ rank")?;
    Ok(format!(
        "{}{} ({} / {}) | {}",
        assets.strings.getStr(44046)?,
        rank,
        exp,
        upper.0,
        assets.script_text(&upper.2)?
    ))
}

impl GameUi {
    /// 953CAC 仅炼金和控偶使用二十号常驻窗。
    pub(super) fn expert_open(&self) -> bool {
        self.manager.find(WINDOW).is_some() || self.manager.find(ENCHANTER).is_some()
    }

    /// 场景切换或主动关闭时释放左侧常驻位。
    pub(super) fn close_expert(&mut self) -> Result<()> {
        if let Some(h) = self.manager.find(ENCHANTER) {
            self.close_enchant()?;
            self.manager.close(h)?;
            self.manager.proc();
        }
        if let Some(h) = self.manager.find(WINDOW) {
            self.manager.close(h)?;
            self.manager.proc();
        }
        self.npc.expert_scroll = 0;
        Ok(())
    }

    /// A49F10 从键位映射的第 64 项读取副职业键，A341D7 设置左侧位置。
    pub(crate) fn expert_key(&mut self, key: &str) -> Result<bool> {
        if self.options.modal()
            || self.options.captures_keys()
            || self.npc_modal()
            || self.npc_dialog.is_some()
        {
            return Ok(false);
        }
        if self.expert_open() && key == "Escape" {
            self.close_expert()?;
            return Ok(true);
        }
        if super::options::index(key).and_then(|k| self.options.current.keys.action(k)) != Some(64)
        {
            return Ok(false);
        }
        self.toggle_expert()
    }

    /// 导航与动作 64 共用职业条件和开店分支。
    pub(super) fn toggle_expert(&mut self) -> Result<bool> {
        if !self
            .data
            .current
            .as_ref()
            .is_some_and(|c| matches!(c.expert_job, 1..=4))
        {
            return Ok(false);
        }
        if let Some(c) = &self.data.current
            && c.expert_job == 3
        {
            self.toggle_store(c.actor_id)?;
            return Ok(true);
        }
        if self.expert_open() {
            self.close_expert()?;
        } else {
            self.close_npc()?;
            self.close_storage()?;
            // 953CB9 的附魔列表与普通背包配对。选卡后复用个人附魔的 141、142 号窗口。
            if self.data.current.as_ref().is_some_and(|c| c.expert_job == 1) {
                self.close_emblem()?;
                self.close_enchant()?;
                self.manager.open(ENCHANTER, [78, 153])?;
                if self.manager.find(WindowKind::Resident(0)).is_none() {
                    self.manager.open(WindowKind::Resident(0), [334, 40])?;
                }
                OpenPopupWindow(&mut self.manager, 141, [78, 21])?;
            } else {
                self.manager.open(WINDOW, [78, 153])?;
            }
        }
        Ok(true)
    }

    /// A3405D 根据 EXJ 的序号整理已学配方，过滤其他职业和失效登记。
    fn expert_rows(&self, assets: &Assets) -> Result<Vec<(u32, u32, u32)>> {
        let job = self
            .data
            .current
            .as_ref()
            .context("missing character")?
            .expert_job;
        let catalog = assets.equipped_catalog()?;
        let table = catalog.1.expert_job(job).context("missing EXJ")?;
        let mut rows = self
            .data
            .expert_recipes
            .iter()
            .filter_map(|&recipe| {
                let &[index, product, _] = table.items.get(&recipe)?;
                Some((index, recipe, product))
            })
            .collect::<Vec<_>>();
        rows.sort_unstable();
        Ok(rows)
    }

    /// 确认框使用原生产路径。旧代窗口的选中事件不能引用当前配方。
    pub(super) fn expert_event(
        &mut self,
        assets: &Assets,
        e: &UiEvent,
    ) -> Result<Option<Option<u32>>> {
        if !self
            .manager
            .find(WINDOW)
            .or_else(|| self.manager.find(ENCHANTER))
            .is_some_and(|h| Some(h.generation) == e.window_generation)
        {
            return Ok(None);
        }
        match (&*e.name, &e.kind) {
            ("game-window:expert:close", EventKind::Clicked) => self.close_expert()?,
            ("expert:scroll", EventKind::ValueChanged(n)) => {
                self.npc.expert_scroll = usize::try_from(*n)?
            }
            (key, EventKind::Clicked) => {
                if let Some(id) = key
                    .strip_prefix("expert:recipe:")
                    .and_then(|s| s.parse().ok())
                    && self.expert_rows(assets)?.iter().any(|v| v.1 == id)
                {
                    if self.manager.find(ENCHANTER).is_some() {
                        if self.has_enchant_card(assets, id)? {
                            self.select_enchant_card(id)?;
                        }
                        return Ok(Some(None));
                    }
                    return Ok(Some(Some(id)));
                }
                return Ok(None);
            }
            _ => return Ok(None),
        }
        Ok(Some(None))
    }

    /// A34179、A34199 按职业选标题，产品图标和名称直接来自 STK。列表复用现有常驻栏控件。
    pub(super) fn expert_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        w: &IRDWindow,
    ) -> Result<()> {
        let job = self
            .data
            .current
            .as_ref()
            .context("missing character")?
            .expert_job;
        let title = assets
            .strings
            .getStr(match job {
                1 => 44045,
                2 => 44043,
                4 => 44044,
                _ => return Ok(()),
            })?
            .to_owned();
        let [x, y] = w.position;
        let focused = self.manager.focused(w.handle);
        let frame = window::frame(
            scene,
            assets,
            font,
            w,
            window::FrameStyle {
                name: "game-window:expert",
                cells: [19, 20],
                accessory: 0,
                title: &title,
            },
            focused,
        )?;
        let rows = self.expert_rows(assets)?;
        const HEADER: &str = "interface/expertjob/expertproducewindow.img";
        let actor = self.data.current.as_ref().context("missing character")?;
        let exp = actor.expert_experience;
        let table = assets
            .equipped_catalog()?
            .1
            .expert_job(job)
            .context("missing EXJ")?;
        let rank = table.rank(exp);
        let upper = table
            .experience
            .get(rank.saturating_sub(1))
            .context("missing EXJ rank")?;
        let low = rank.checked_sub(2).map_or(0, |i| table.experience[i].0);
        let high = upper.0;
        let title = expert_title(assets, job, exp)?;
        let skill = table.skills.first().context("missing EXJ skill")?.0;
        let icons = dnf_game::skill::learning::load(&assets.pvf, actor.job, skill.try_into()?)?
            .icons
            .context("missing EXJ icon")?;
        layout::image(scene, assets, "expert:header", HEADER, 0, [x - 1, y + 18])?;
        layout::image(
            scene,
            assets,
            "expert:skill",
            &icons[0].0,
            icons[0].1,
            [x + 8, y + 29],
        )?;
        layout::text(
            scene,
            assets,
            font,
            "expert:rank",
            &title,
            [x + 43, y + 32, 179, 14],
            [255; 4],
        )?;
        let gauge = [x + 42, y + 48];
        layout::image(scene, assets, "expert:gauge", HEADER, 2, gauge)?;
        let [width, height] = assets.sprite(HEADER, 2)?.canvas;
        let filled = i32::try_from(
            u64::from(exp.min(high).saturating_sub(low)) * u64::try_from(width)?
                / u64::from(high.saturating_sub(low).max(1)),
        )?;
        if filled > 0 {
            let fill = layout::image(scene, assets, "expert:fill", HEADER, 1, gauge)?;
            scene.set_image_clip(fill, Some([0, 0, filled, height]))?;
        }
        let max = rows.len().saturating_sub(8);
        let start = self.npc.expert_scroll.min(max);
        for (i, &(_, id, item)) in rows.iter().skip(start).take(8).enumerate() {
            let key = format!("expert:recipe:{id}");
            let [left, top] = window::list_row(scene, assets, font, &key, [x + 1, y + 70], i)?;
            let catalog = assets.equipment()?;
            let icon = catalog.icon(item)?;
            let [width, height] = assets.sprite(&icon.path, icon.frame)?.canvas;
            let anchor = [(width - 17) / 2, (height - 17) / 2];
            let sprite = layout::image(
                scene,
                assets,
                &format!("{key}:icon"),
                &icon.path,
                icon.frame,
                [left + 3 - anchor[0], top + 2 - anchor[1]],
            )?;
            scene.set_image_scale(sprite, [width / 2, height / 2], [17. / height as f32; 2])?;
            let catalog = assets.equipped_catalog()?;
            let level = catalog.1.expert_job(job).context("missing EXJ")?.items[&id][2];
            let color = match i64::from(level) - rank as i64 {
                2.. => 0xff3232ffu32.to_le_bytes(),
                1 => 0xff03d5ffu32.to_le_bytes(),
                0 => 0xff02b53eu32.to_le_bytes(),
                _ => [170, 170, 170, 255],
            };
            let fields = catalog.item_info(&assets.pvf, item)?;
            let name = assets.script_text(
                fields
                    .field("[name]")
                    .and_then(|f| f.text.as_ref())
                    .context("missing product name")?,
            )?;
            let label = if job == 1 {
                SetEnableControl(
                    scene,
                    scene.find(&key)?,
                    !(!self.has_enchant_card(assets, id)?),
                )?;
                name
            } else {
                format!("{} ({})", name, self.expert_max(assets, id)?)
            };
            layout::text(
                scene,
                assets,
                font,
                &format!("{key}:name"),
                &label,
                [left + 26, top + 6, 190, 14],
                color,
            )?;
        }
        if max > 0 {
            layout::vertical_scroll(
                scene,
                assets,
                "expert:scroll",
                [x, y + 70, 228, 189],
                max.try_into()?,
                start,
            )?;
        }
        frame.finish(scene, w.handle.generation, focused)
    }
}

/// 用两个职业的已学通知和真实图标检验生产入口，不向背包添加第二份设计图。
#[test]
fn common_skill_production_window() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    assets.equipment()?;
    let mut font = Font::new(assets.font()?)?;
    for (job, recipe) in [(2, 2600149u32), (4, 2600083)] {
        let mut ui = GameUi::default();
        ui.data.current = Some(dnf_protocol::player::CurrentCharacterInfo {
            actor_id: 1,
            job: 0,
            growth: 0,
            level: 60,
            expert_job: job,
            expert_experience: 0,
        });
        let mut body = vec![0, job, 1];
        body.extend(recipe.to_le_bytes());
        ui.data
            .receive(dnf_protocol::enchant::EXPERT_JOB_INFO, &body)?;
        ui.options
            .current
            .keys
            .bind(64, super::options::index("KeyP").unwrap());
        assert!(ui.expert_key("KeyP")?);
        let handle = ui.manager.find(WINDOW).context("missing expert window")?;
        let mut scene = Scene::from_document(
            "expert",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        ui.expert_window(
            &mut scene,
            &mut assets,
            &mut font,
            ui.manager.window(handle)?,
        )?;
        let name = format!("expert:recipe:{recipe}");
        let control = scene.find(&name)?;
        assert_eq!(scene.activation_rects[&control.index()], [79, 223, 216, 21]);
        let idle = window::snapshot(&mut scene, &mut assets, &mut font, &format!("expert-{job}"))?;
        scene.pointer_move(Some([80, 225]), &mut font)?;
        let hover = window::snapshot(
            &mut scene,
            &mut assets,
            &mut font,
            &format!("expert-hover-{job}"),
        )?;
        assert_ne!(idle, hover);
        assert_eq!(scene.hit(), Some((control.index(), 0)));
        scene.pointer_move(Some([80, 245]), &mut font)?;
        assert_ne!(scene.hit(), Some((control.index(), 0)));
        let e = UiEvent {
            control,
            name,
            kind: EventKind::Clicked,
            window_generation: Some(handle.generation),
        };
        assert_eq!(ui.expert_event(&assets, &e)?, Some(Some(recipe)));
        let catalog = assets.equipped_catalog()?;
        let plan =
            dnf_pvf::recipe::CompoundRecipe::expert(&catalog.item_info(&assets.pvf, recipe)?)?;
        let bag = ui.data.inventory.spaces.entry(0).or_default();
        for (id, n) in plan.materials {
            let route = dnf_game::inventory::destination(catalog, &assets.pvf, id)?;
            let slot = (1..=u16::MAX)
                .find(|&v| route.accepts(0, v) && !bag.contains_key(&v))
                .context("missing slot")?;
            bag.insert(
                slot,
                dnf_protocol::inventory::Item {
                    slot,
                    id,
                    additional: 3 * n,
                    ..Default::default()
                },
            );
        }
        bag.insert(
            0,
            dnf_protocol::inventory::Item {
                additional: plan.gold * 3,
                ..Default::default()
            },
        );
        assert_eq!(ui.expert_max(&assets, recipe)?, 3);
        ui.production_events(&assets, &mut scene, &[e.clone()])?;
        let h = ui
            .manager
            .find(WindowKind::Popup(49))
            .context("missing popup")?;
        let mut panel = Scene::from_document(
            "expert",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        ui.inventory_confirmation(&mut panel, &mut assets, &mut font, ui.manager.window(h)?)?;
        panel.find("production:accept")?;
        window::snapshot(
            &mut panel,
            &mut assets,
            &mut font,
            &format!("compound-{job}"),
        )?;
        let click = |name: &str| UiEvent {
            control,
            name: name.into(),
            kind: EventKind::Clicked,
            window_generation: Some(h.generation),
        };
        ui.production_events(&assets, &mut panel, &[click("production:accept")])?;
        let mut panel = Scene::from_document(
            "amount",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        ui.inventory_confirmation(&mut panel, &mut assets, &mut font, ui.manager.window(h)?)?;
        panel.find("stack-number:input")?;
        ui.production_events(
            &assets,
            &mut panel,
            &[click("stack-number:plus-ten"), click("stack-number:ok")],
        )?;
        assert!(matches!(
            ui.npc.recipe,
            Some((
                dnf_protocol::production::Production::Expert { count: 3, .. },
                _
            ))
        ));
        let h = ui
            .manager
            .find(WindowKind::Popup(188))
            .context("missing progress")?;
        assert!(ui.manager.find(WindowKind::Popup(49)).is_none());
        assert!(ui.tick_expert(3999, &mut false)?.is_none());
        let mut panel = Scene::from_document(
            "expert",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        ui.inventory_confirmation(&mut panel, &mut assets, &mut font, ui.manager.window(h)?)?;
        panel.find("expert:bar")?;
        let icon = panel.find("expert:product")?;
        assert!(panel.jitter_images.contains(&icon.index()));
        let origin = panel.states[icon.index()].position;
        assets.particle_random.clock = || 0;
        let mut expected = *assets.particle_random.state.borrow();
        expected.next_value();
        expected.next_value();
        window::snapshot(
            &mut panel,
            &mut assets,
            &mut font,
            &format!("progress-{job}"),
        )?;
        assert_eq!(assets.particle_random.state.borrow().seed, expected.seed);
        assert_eq!(panel.states[icon.index()].position, origin);
        assert!(ui.tick_expert(4000, &mut false)?.is_some());
        assert!(ui.tick_expert(4001, &mut false)?.is_none());
        assert!(ui.expert_key("Escape")?);
        assert!(ui.expert_event(&assets, &e)?.is_none());
    }
    Ok(())
}

impl GameUi {
    /// 252 只写一字节次数。相同材料先求和再按可用背包槽计算，装备一次一件。
    pub(super) fn expert_max(&self, assets: &Assets, id: u32) -> Result<u8> {
        let catalog = assets.equipped_catalog()?;
        let recipe = dnf_pvf::recipe::CompoundRecipe::expert(&catalog.item_info(&assets.pvf, id)?)?;
        let mut max = if recipe
            .products
            .iter()
            .any(|(k, _)| catalog.0.contains_key(k))
        {
            1
        } else {
            u32::from(u8::MAX)
        };
        if recipe.gold > 0 {
            max = max.min(self.data.inventory.currency(0).unwrap_or(0) / recipe.gold)
        }
        let mut needs = std::collections::BTreeMap::<u32, u32>::new();
        for (key, n) in recipe.materials {
            let total = needs.entry(key).or_default();
            *total = total.checked_add(n).context("material overflow")?;
        }
        for (key, n) in needs {
            let held = self.material_count(assets, key)?;
            if n > 0 {
                max = max.min(held / n)
            }
        }
        Ok(max as u8)
    }
    /// 只统计可作为材料消耗的背包槽，数量框和材料预览共用同一口径。
    pub(super) fn material_count(&self, assets: &Assets, key: u32) -> Result<u32> {
        let route = dnf_game::inventory::destination(assets.equipped_catalog()?, &assets.pvf, key)?;
        Ok(self
            .data
            .inventory
            .spaces
            .get(&0)
            .into_iter()
            .flat_map(|bag| bag.values())
            .filter(|m| {
                m.id == key
                    && route.accepts(0, m.slot)
                    && !self
                        .data
                        .item_locks
                        .iter()
                        .any(|l| l.space == 0 && l.slot == m.slot && l.state != 0)
            })
            .fold(0u32, |sum, m| sum.saturating_add(m.additional)))
    }

    /// 9BC060、9BB050 共用合成确认窗。技能两列排版、材料单列滚动，框高只计可见行。
    pub(super) fn compound_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        w: &IRDWindow,
    ) -> Result<()> {
        use dnf_protocol::production::Production;
        use dnf_pvf::recipe::CompoundRecipe;
        let (request, item) = self
            .npc
            .recipe
            .as_ref()
            .context("missing compound target")?;
        let expert = matches!(request, Production::Expert { .. });
        let fields = assets.equipped_catalog()?.item_info(&assets.pvf, item.id)?;
        let plan = if expert {
            CompoundRecipe::expert(&fields)?
        } else {
            CompoundRecipe::parse(&fields)?
        };
        let product = plan.products[0].0;
        let name = |assets: &Assets, id: u32| -> Result<String> {
            let fields = assets.equipped_catalog()?.item_info(&assets.pvf, id)?;
            assets.script_text(
                fields
                    .field("[name]")
                    .and_then(|v| v.text.as_ref())
                    .context("missing compound name")?,
            )
        };
        let product_name = name(assets, product)?;
        let skill_rows = plan.skills.len().div_ceil(2) as i32;
        let mut materials = plan.materials;
        if plan.gold != 0 {
            materials.push((0, plan.gold))
        }
        let count = materials.len().min(6) as i32;
        let rows = 12 + 3 * (skill_rows + count);
        let y = (480 - 13 * rows) / 2;
        let [x, y] = if self.expert_open() {
            [334, y.min(153)]
        } else if self.shop_open() {
            [334, 40]
        } else {
            [206, y]
        };
        let title = assets.strings.getStr(21270)?.to_owned();
        const IMG: &str = "interface/compound.img";
        scene.begin_modal();
        let rect = crate::dialog::popup_frame(
            scene,
            assets,
            font,
            &title,
            [19, rows],
            [x, y],
            "production:close",
            "production",
            true,
        )?;
        layout::image(scene, assets, "production:head", IMG, 8, [x + 7, y + 6])?;
        item_icon(
            scene,
            assets,
            "production:product",
            product,
            [x + 34, y + 18],
        )?;
        let lines = layout::lines(font, &product_name, 126)?;
        for (i, line) in lines.iter().take(2).enumerate() {
            layout::text(
                scene,
                assets,
                font,
                &format!("production:name:{i}"),
                line,
                [
                    x + 69,
                    y + if lines.len() > 1 { 20 } else { 27 } + i as i32 * 14,
                    126,
                    14,
                ],
                [255; 4],
            )?;
        }
        for i in 0..skill_rows + count + 2 {
            let (part, dy) = if i == 0 {
                (5, 67)
            } else if i == skill_rows + count + 1 {
                (7, 97 + (i - 1) * 39)
            } else {
                (6, 97 + (i - 1) * 39)
            };
            let background = layout::image(
                scene,
                assets,
                &format!("production:section:{i}"),
                IMG,
                part,
                [x + 7, y + dy],
            )?;
            scene.set_alpha(background, 0x64)?;
        }
        let sy = y + 71;
        let my = sy + 26 + skill_rows * 39;
        for (key, top) in [(926, sy), (927, my)] {
            let bar = layout::image(
                scene,
                assets,
                &format!("production:bar:{key}"),
                IMG,
                4,
                [x + 10, top],
            )?;
            scene.set_alpha(bar, 0x23)?;
            let label = assets.strings.getStr(key)?.to_owned();
            layout::text(
                scene,
                assets,
                font,
                &format!("production:heading:{key}"),
                &label,
                [x + 19, top + 3, 190, 13],
                [255; 4],
            )?;
        }
        let actor = self.data.current.as_ref().context("missing character")?;
        for (i, &(skill, level)) in plan.skills.iter().enumerate() {
            let table = dnf_game::skill::learning::load(&assets.pvf, actor.job, skill.try_into()?)?;
            let label = assets.script_text(
                table
                    .description
                    .name
                    .as_ref()
                    .context("missing skill name")?,
            )?;
            let left = x + 18 + 101 * (i % 2) as i32;
            let top = sy + 26 + 39 * (i / 2) as i32;
            if let Some(icons) = table.icons {
                layout::image(
                    scene,
                    assets,
                    &format!("production:skill:{i}"),
                    &icons[0].0,
                    icons[0].1,
                    [left, top],
                )?;
            }
            for (j, line) in [label, format!("Lv.{level}")].iter().enumerate() {
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("production:skill:{i}:{j}"),
                    line,
                    [left + 36, top + 4 + 14 * j as i32, 65, 14],
                    [255; 4],
                )?;
            }
        }
        let max = materials.len().saturating_sub(6);
        let start = self.npc.material_scroll.min(max);
        for (i, &(key, need)) in materials.iter().skip(start).take(6).enumerate() {
            let top = my + 26 + i as i32 * 39;
            let (label, held) = if key == 0 {
                (
                    assets.strings.getStr(424)?.to_owned(),
                    self.data.inventory.currency(0).unwrap_or(0),
                )
            } else {
                item_icon(
                    scene,
                    assets,
                    &format!("production:material:{i}"),
                    key,
                    [x + 18, top],
                )?;
                (name(assets, key)?, self.material_count(assets, key)?)
            };
            let color = if held < need {
                0xff1919d1u32.to_le_bytes()
            } else {
                [255; 4]
            };
            for (j, line) in [label, format!("({}/{})", held.min(need), need)]
                .iter()
                .enumerate()
            {
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("production:material:{i}:{j}"),
                    line,
                    [x + 54, top + 4 + 14 * j as i32, 151, 14],
                    color,
                )?;
            }
        }
        if max > 0 {
            layout::vertical_scroll(
                scene,
                assets,
                "production:scroll",
                [x + 7, my + 27, 207, 234],
                max.try_into()?,
                start,
            )?;
        }
        window::popup_buttons(
            scene,
            assets,
            font,
            rect,
            &[("production:accept", 21270), ("production:cancel", 0x5399)],
        )?;
        if expert && self.expert_max(assets, item.id)? == 0 {
            SetEnableControl(scene, scene.find("production:accept")?, false)?;
        }
        scene.register_window(
            scene.id(scene.modal_start)?,
            w.handle.generation,
            rect,
            [0; 4],
            true,
        )
    }

    /// 重新读背包，输入法提交与确定按钮共用上限。
    pub(super) fn expert_amount_event(&mut self, assets: &Assets, e: &UiEvent) -> Result<()> {
        use dnf_protocol::production::Production;
        let Some((Production::Expert { recipe, .. }, _)) = &self.npc.recipe else {
            return Ok(());
        };
        let max = self.expert_max(assets, *recipe)?;
        let Some(name) = e.name.strip_prefix("stack-number:") else {
            return Ok(());
        };
        let text = self.npc.amount.as_mut().context("missing amount")?;
        match &e.kind {
            EventKind::TextChanged(v) => {
                *text = if v.is_empty() {
                    String::new()
                } else {
                    v.parse::<u64>()
                        .unwrap_or_default()
                        .min(max.into())
                        .to_string()
                };
                return Ok(());
            }
            EventKind::Submitted(v) => text.clone_from(v),
            EventKind::Clicked if name == "ok" => {}
            EventKind::Clicked if name == "cancel" => {
                self.npc.amount = None;
                return Ok(());
            }
            EventKind::Clicked if max > 0 => {
                let step = match name {
                    "plus" => 1,
                    "minus" => -1,
                    "plus-ten" => 10,
                    "minus-ten" => -10,
                    _ => return Ok(()),
                };
                *text = (text.parse::<i32>().unwrap_or_default() + step)
                    .clamp(1, i32::from(max))
                    .to_string();
                return Ok(());
            }
            _ => return Ok(()),
        }
        if let Ok(n) = text.parse::<u8>()
            && n > 0
            && n <= max
            && let Some((Production::Expert { count, .. }, _)) = &mut self.npc.recipe
        {
            *count = n;
            self.npc.amount = None;
        }
        Ok(())
    }
    /// A75867 经 9BB910 关闭 49 号窗，另建 188 号进度窗，旧确认事件不能穿透。
    pub(super) fn begin_production(&mut self, scene: &mut Scene) -> Result<()> {
        self.manager.close_popup_type(49)?;
        self.manager.proc();
        OpenPopupWindow(&mut self.manager, 188, [206, 181])?;
        self.npc.making = Some((scene.elapsed_ms, 0));
        if let Some(c) = &self.data.current {
            scene.audio.play(if c.expert_job == 2 {
                "POTION_PRODUCTION"
            } else {
                "DOLL_PRODUCTION"
            });
        }
        Ok(())
    }

    /// 9F8452 将 4000 毫秒交给计时器，9F81A7 到时才发送一次命令。
    pub(crate) fn tick_expert(
        &mut self,
        now: u64,
        dirty: &mut bool,
    ) -> Result<Option<dnf_protocol::production::Production>> {
        let Some((start, ms)) = &mut self.npc.making else {
            return Ok(None);
        };
        let elapsed = now.saturating_sub(*start);
        if elapsed >= 4000 {
            let order = self.npc.recipe.take().map(|p| p.0);
            self.close_repair()?;
            *dirty = true;
            return Ok(order);
        }
        if elapsed * 161 / 4000 != *ms * 161 / 4000 {
            *dirty = true;
            *ms = elapsed
        }
        Ok(None)
    }
    /// 9F80EE 的底图及 9F8154 的进度前景，后者按计时裁剪 161 像素。
    pub(super) fn expert_progress(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        w: &IRDWindow,
        ms: u64,
    ) -> Result<()> {
        let Some((dnf_protocol::production::Production::Expert { recipe, .. }, _)) =
            &self.npc.recipe
        else {
            return Ok(());
        };
        let product = self
            .expert_rows(assets)?
            .into_iter()
            .find(|r| r.1 == *recipe)
            .context("missing recipe")?
            .2;
        let f = assets.equipped_catalog()?.item_info(&assets.pvf, product)?;
        let name = assets.script_text(
            f.field("[name]")
                .and_then(|f| f.text.as_ref())
                .context("missing product")?,
        )?;
        scene.begin_modal();
        let message = assets.strings.getStr(44113)?.replace("%s", &name);
        let title = assets
            .strings
            .getStr(
                if self
                    .data
                    .current
                    .as_ref()
                    .is_some_and(|c| c.expert_job == 2)
                {
                    44043
                } else {
                    44044
                },
            )?
            .to_owned();
        let [x, y, width, height] =
            crate::dialog::frame(scene, assets, font, &title, [19, 9], "production:close")?;
        let path = "interface/popup.img";
        layout::text(
            scene,
            assets,
            font,
            "expert:status",
            &message,
            [x + 6, y + 20, width - 12, 14],
            [255; 4],
        )?;
        let background = layout::image(scene, assets, "expert:shade", path, 90, [x + 18, y + 49])?;
        scene.set_alpha(background, 0x33)?;
        layout::image(scene, assets, "expert:track", path, 104, [x + 53, y + 59])?;
        let bar = layout::image(scene, assets, "expert:bar", path, 105, [x + 54, y + 60])?;
        scene.set_image_clip(bar, Some([0, 0, (161 * ms / 4000) as i32, 8]))?;
        item_icon(scene, assets, "expert:product", product, [x + 18, y + 49])?;
        if let Ok(icon) = scene.find("expert:product") {
            scene.jitter_images.insert(icon.index());
        }
        layout::numbered_button(
            scene,
            assets,
            font,
            "production:cancel",
            0x5399,
            [x + 82, y + 82],
            12,
        )?;
        scene.register_window(
            scene.id(scene.modal_start)?,
            w.handle.generation,
            [x, y, width, height],
            [0; 4],
            true,
        )
    }
}
