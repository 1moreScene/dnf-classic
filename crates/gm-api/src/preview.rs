//! 游戏管理 API 的 PVF 目录、图标和原客户端说明窗离屏输出。
use super::model::{PAGE_SIZE, Page, Preview, Search};
use anyhow::{Context, Result, ensure};
use dnf_client::{
    assets::Assets,
    canvas::Canvas,
    font::Font,
    game_ui::{GameUi, render_item_info},
};
use dnf_protocol::{Character, inventory::Item};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Serialize)]
struct Row {
    id: u32,
    name: String,
    path: String,
    kind: String,
    level: Option<i32>,
    rarity: Option<i32>,
    selections: usize,
    grantable: bool,
}

pub(super) struct Catalog {
    assets: Assets,
    font: Font,
    rows: Vec<Row>,
    icons: BTreeMap<u32, Vec<u8>>,
}

impl Catalog {
    /// 只挂载 dnf-client 已打包素材；不读外部 NPK 或导出 PVF 文件。
    pub fn open(root: &Path) -> Result<Self> {
        let mut assets = Assets::open(root)?;
        assets.load_chinese_numbered_strings()?;
        GameUi::mount(&mut assets)?;
        let font = Font::new(assets.font()?)?;
        let catalog = assets.equipment()?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs();
        let mut rows = Vec::new();
        for &id in catalog.0.keys().chain(catalog.1.stackables.keys()) {
            let fields = catalog.item_info(&assets.pvf, id)?;
            let name = fields
                .field("[name]")
                .and_then(|f| f.text.as_ref())
                .map(|v| assets.optional_script_text(v))
                .transpose()?
                .flatten()
                .unwrap_or_default();
            let equ = catalog.0.get(&id);
            rows.push(Row {
                id,
                name,
                path: equ
                    .map(|e| e.path.clone())
                    .or_else(|| catalog.1.stackables.get(&id).map(|s| s.path.clone()))
                    .context("missing item path")?,
                kind: equ.map_or_else(
                    || fields.value("[stackable type]").to_owned(),
                    |e| dnf_pvf::equipment::TYPES[usize::from(e.slot)].to_owned(),
                ),
                level: fields.number("[minimum level]"),
                rarity: fields.number("[rarity]"),
                selections: equ
                    .and_then(|e| e.avatar.as_ref())
                    .map_or(0, |a| a.select_ability.len()),
                grantable: dnf_game::inventory::destination(&catalog, &assets.pvf, id).is_ok()
                    && catalog
                        .1
                        .stackables
                        .get(&id)
                        .filter(|s| s.material.is_some())
                        .and_then(|s| s.expiration_date)
                        .is_none_or(|end| end <= 0 || end as u64 > now),
            });
        }
        rows.sort_by_key(|r| r.id);
        Ok(Self {
            assets,
            font,
            rows,
            icons: Default::default(),
        })
    }

    /// 类型精确筛选与关键词共同作用于完整目录，类型选项不受搜索或分页限制。
    pub fn search(&self, search: &Search) -> Result<serde_json::Value> {
        let query = search.q.trim().to_lowercase();
        let matching: Vec<_> = self
            .rows
            .iter()
            .filter(|row| {
                search
                    .kind
                    .as_ref()
                    .is_none_or(|kind| kind.is_empty() || row.kind == *kind)
            })
            .filter(|row| {
                query.is_empty()
                    || row.id.to_string().contains(&query)
                    || row.name.to_lowercase().contains(&query)
                    || row.path.contains(&query)
                    || row.kind.contains(&query)
            })
            .collect();
        let start = search.page.checked_mul(PAGE_SIZE).context("分页溢出")?;
        let mut result = serde_json::to_value(Page::new(
            matching
                .iter()
                .skip(start)
                .take(PAGE_SIZE)
                .copied()
                .collect(),
            matching.len(),
            search.page,
        ))?;
        result["kinds"] = serde_json::to_value(
            self.rows
                .iter()
                .map(|row| &row.kind)
                .collect::<BTreeSet<_>>(),
        )?;
        Ok(result)
    }

    /// 完整的实例、职业、等级和穿戴都交给客户端现有说明消费者。
    pub fn preview(
        &mut self,
        request: &Preview,
        viewer: Option<(Character, Vec<Item>)>,
    ) -> Result<Vec<u8>> {
        let catalog = self.assets.equipment()?;
        let (space, item) = dnf_game::inventory::template(
            &catalog,
            &self.assets.pvf,
            request.id,
            request.seed,
            request.selection,
        )?;
        let borrowed = viewer
            .as_ref()
            .map(|(character, items)| (character, items.as_slice()));
        let canvas = render_item_info(
            &mut self.assets,
            &mut self.font,
            &item,
            space,
            borrowed,
            request.detailed,
        )?;
        png(&canvas)
    }

    /// 复用原 IMG 帧与 Canvas 的混色规则，内存缓存不会跨 PVF 启动版本。
    pub fn icon(&mut self, id: u32) -> Result<Vec<u8>> {
        if let Some(bytes) = self.icons.get(&id) {
            return Ok(bytes.clone());
        }
        let catalog = self.assets.equipment()?;
        let icon = catalog.icon(id)?;
        let sprite = self.assets.sprite(&icon.path, icon.frame)?;
        let mut canvas = Canvas::new(sprite.canvas[0].try_into()?, sprite.canvas[1].try_into()?)?;
        canvas.sprite(&sprite, 0, 0);
        let bytes = png(&canvas)?;
        self.icons.insert(id, bytes.clone());
        Ok(bytes)
    }
}

/// PNG 使用客户端 Canvas 的原 RGB 像素，不在 Web 端重画文字和属性。
fn png(canvas: &Canvas) -> Result<Vec<u8>> {
    ensure!(canvas.width > 0 && canvas.height > 0, "empty image");
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(
            &mut bytes,
            canvas.width.try_into()?,
            canvas.height.try_into()?,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let pixels: Vec<_> = canvas
            .pixels
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
            .collect();
        encoder.write_header()?.write_image_data(&pixels)?;
    }
    Ok(bytes)
}
