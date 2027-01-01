//! CNRDSkillInfoWindow，快捷栏上下文 0。预览对象不进入战斗技能集合。
use crate::global::draw::releaseClip;
use dnf_game::global::object::getJob;
use dnf_game::global::skill::GetCastTime;
use super::{
    info::{InfoPage, decimal},
    quickslot::SkillIcon,
};
use crate::{assets::Assets, canvas::Canvas, font::Font, scene::Scene};
use anyhow::{Context, Result};
use dnf_game::{
    character::player_skill_environment::PlayerSkillEnvironment,
    skill::{CNRDSkill, SkillCollection, SkillDataTables, SkillDocuments, SkillModifierChain, SkillMpRates, SkillOwner, SkillType},
};
use dnf_pvf::{
    skill::{MODE_TAGS, SkillDocument, SkillProperty},
};
use serde::Serialize;

#[cfg(test)]
#[path = "skill_info/tower_material_test.rs"]
mod tower_material;

const WHITE: u32 = 0xffffffff;
const HINT: u32 = 0xfffab65e;
const RED: u32 = 0xff3232ff;
const BONUS: u32 = 0xffffcd53;
const GRAY: u32 = 0xffdcdcdc;

/// 104B940 区分技能栏和两种学习窗口。同一技能的下一级与当前等级不能共用详情缓存。
#[derive(Clone, Copy)]
pub(crate) struct Preview {
    pub id: i32,
    pub levels: dnf_game::skill::SkillLevels,
    pub command_blocked: bool,
    pub has_command: bool,
    pub context: u8,
}

impl From<&SkillIcon> for Preview {
    /// 已拥有技能预览实际生效等级。
    fn from(icon: &SkillIcon) -> Self {
        Self {
            id: icon.id,
            levels: icon.levels,
            command_blocked: icon.command_blocked,
            has_command: icon.has_command,
            context: 0,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct SkillInfoReport {
    #[serde(skip)]
    context: u8,
    skill: i32,
    #[serde(flatten)]
    levels: dnf_game::skill::SkillLevels,
    has_command: bool,
    mode: usize,
    detailed: bool,
    blocked: bool,
    #[serde(flatten)]
    page: InfoPage,
}

impl SkillInfoReport {
    /// 9D9430 根据所属窗口决定等级和指令，重新构造所查看类别的数值表。
    fn populate(
        &mut self,
        assets: &Assets,
        font: &mut Font,
        doc: &SkillDocument,
        owner: &mut PreviewOwner,
        counts: &std::collections::BTreeMap<i32, i32>,
        materials: &[(u32, u32)],
        gold: u32,
    ) -> Result<()> {
        let data = SkillDataTables::from_document(doc, owner.modifier.job as usize, self.mode)?;
        let mut skill = CNRDSkill::new(self.skill, data);
        skill.level = self.levels.level;
        owner.rates.apply(&mut skill);
        let maximum = skill.data.maximum_level;
        let description = &skill.data.description;
        let text = |value: &Option<dnf_pvf::character::TextValue>| -> Result<String> {
            Ok(value
                .as_ref()
                .map(|v| assets.script_text(v))
                .transpose()?
                .unwrap_or_default())
        };
        let strings = &assets.strings;
        let category = strings.getStr(match self.mode {
            4 => 0x1db6,
            6 | 7 => 0x1db7,
            10 => 0x1db8,
            _ => 0x1db5,
        })?;
        let title = if self.context == 0 && self.levels.boosted() {
            BONUS
        } else {
            0xffc8c8c8
        };
        self.page.line(
            &format!(
                "{} Lv {}{category}",
                text(&description.name)?,
                self.levels.level
            ),
            title,
        );
        self.page.line(&text(&description.name2)?, title);
        if matches!(self.context, 2 | 3)
            && let Some(need) = dnf_game::skill::learning::required_level(
                &skill.data,
                self.levels.learned_level.try_into()?,
            )
        {
            self.page.line(
                &strings
                    .getStr(if self.context == 2 { 1144 } else { 1145 })?
                    .replace("%d", &need.to_string()),
                WHITE,
            );
        }
        self.page.rows += 1;
        let cast = GetCastTime(&skill, &mut owner.modifier);
        let casting = if cast > 0 {
            seconds(strings.getStr(0x47a)?, cast)
        } else {
            strings
                .getStr(if skill.data.skill_type == SkillType::Active {
                    0x47b
                } else {
                    0x47c
                })?
                .to_owned()
        };
        self.page.add(&casting, WHITE, 0);
        let mp = skill.mp_cost(self.levels.level, Some(&mut owner.owner()))?;
        if mp > 0 {
            // 9D999B..9D9A12 只有首次扣蓝为正时才追加每秒持续消耗。
            let per_second = skill.maintain_mp(self.levels.level, Some(&mut owner.owner()))?;
            let cost = if per_second == 0.0 {
                format!("MP {mp}")
            } else {
                strings
                    .getStr(0xe06)?
                    .replacen("%d", &mp.to_string(), 1)
                    .replace("%.*f", &decimal(per_second, 1))
            };
            self.page.add(
                &cost,
                cost_color(mp, skill.mp_cost(self.levels.level, None)?),
                2,
            );
        }
        self.page.rows += 1;
        let cooldown = skill.cool_time(self.levels.level, Some(&mut owner.owner()))?;
        if cooldown > 0 {
            self.page.line(
                &seconds(strings.getStr(0x47d)?, cooldown),
                cost_color(cooldown, skill.cool_time(self.levels.level, None)?),
            );
        }
        let ms = skill.start_cool_time_ms(-1);
        if ms > 0 {
            self.page.line(&seconds(strings.getStr(0x1db0)?, ms), WHITE);
        }
        let explain = text(&description.command_key_explain)?;
        if !explain.is_empty() {
            if self.blocked {
                self.page.line(strings.getStr(0x47e)?, RED);
            } else {
                self.page.line(&explain, WHITE);
            }
        }
        let advantage = [
            skill.data.command_mp_reduction,
            skill.data.command_cool_time_reduction,
        ];
        if advantage.iter().any(|&value| value > 0) {
            let hint = crate::help::format_numbers(
                strings.getStr(0x530c)?,
                &advantage.map(|v| f64::from(v) * 0.1),
            )?;
            self.page.line(&hint.replace("%%", "%"), HINT);
        }
        // 9D9C7D..9D9E44 学习时按完整次数预览，持有技能扣除当局已使用次数。
        let limit = skill.limit_count(self.levels.level)?;
        let items = if skill.data.consume_items.is_empty() || maximum <= 1 {
            Vec::new()
        } else {
            skill.consume_items(self.levels.level, maximum, Some(&mut owner.modifier))?
        };
        if limit != 0 || !items.is_empty() {
            self.page.rows += 1;
        }
        if limit != 0 {
            let used = if matches!(self.context, 0 | 1) {
                counts.get(&self.skill).copied().unwrap_or_default()
            } else {
                0
            };
            let remaining = (limit - used).max(0);
            let line = crate::help::format_numbers(
                strings.getStr(0xe0e)?,
                &[f64::from(remaining), f64::from(limit)],
            )?;
            self.page
                .line(&line, if remaining > 0 { HINT } else { RED });
        }
        // 9D9D9B、9D9DB6、9D9DE7 直接以求值原号查库存和取名。4EED1F 的塔内替换仅用于使用检查。
        for (id, n) in items {
            let key = u32::try_from(id)?;
            let name = super::GameUi::item_definition_name(assets, key)?;
            let line = strings
                .getStr(0x47f)?
                .replace("%d", &n.to_string())
                .replace("%s", &name);
            self.page.line(
                &line,
                if materials
                    .iter()
                    .find(|(id, _)| *id == key)
                    .is_some_and(|&(_, v)| i64::from(v) >= i64::from(n))
                {
                    HINT
                } else {
                    RED
                },
            );
        }
        if matches!(self.context, 2 | 3) && !skill.data.learning.pre_required_skill.is_empty() {
            let mut docs = SkillDocuments::for_job(&assets.pvf, owner.modifier.job.try_into()?)?;
            for &[index, level] in &skill.data.learning.pre_required_skill {
                let Some(docs) = &mut docs else { break };
                let Some(raw) = docs.script(index as u32)? else {
                    continue;
                };
                let table = SkillDataTables::from_document(
                    &SkillDocument::parse(&raw)?,
                    owner.modifier.job as usize,
                    0,
                )?;
                let label = strings
                    .getStr(1152)?
                    .replace("%s", &text(&table.description.name)?)
                    .replace("%d", &level.to_string());
                self.page.line(&label, WHITE);
            }
        }
        // 9D9F1E..9D9FC0 在前置技能循环外单独显示公会技能费用。
        // 详情用无符号 jbe 选红色，恰好够钱时 98A87E 的 jae 仍允许确认。
        if matches!(self.context, 2 | 3)
            && self.skill >= i32::from(dnf_protocol::skill::GUILD_SKILL_FIRST)
            && let Some(&cost) = skill.data.learning.purchase_gold.get(self.levels.learned_level as usize)
        {
            self.page.line(
                &strings.getStr(7004)?.replace("%d", &cost.to_string()),
                if gold > u32::try_from(cost)? { WHITE } else { RED },
            );
        }
        let basic = text(&description.basic_explain)?;
        let basic_property = description.property(skill.level, true);
        let has_brief = !basic.is_empty() || basic_property.is_some();
        if self.detailed || !has_brief {
            if let Some(property) = description.property(skill.level, false) {
                self.page.rows += 1;
                self.page.wrap(
                    font,
                    &property_text(assets, &skill, maximum, property)?,
                    WHITE,
                )?;
            }
            let explain = text(&description.explain)?;
            if !explain.is_empty() {
                self.page.rows += 1;
                self.page.wrap(font, &explain, GRAY)?;
            }
        } else if !basic.is_empty() {
            self.page.rows += 1;
            self.page.wrap(font, &basic, GRAY)?;
        } else if let Some(property) = basic_property {
            self.page.rows += 1;
            self.page.wrap(
                font,
                &property_text(assets, &skill, maximum, property)?,
                WHITE,
            )?;
        }
        if matches!(self.context, 2 | 3) && self.levels.learned_level > 0 {
            skill.level = self.levels.learned_level;
            if let Some(property) = description.property(skill.level, !self.detailed && has_brief) {
                self.page.rows += 1;
                self.page.line(strings.getStr(1153)?, WHITE);
                self.page.wrap(
                    font,
                    &property_text(assets, &skill, maximum, property)?,
                    WHITE,
                )?;
            }
        }
        if self.has_command {
            self.page.rows += 1;
            self.page.add(
                strings.getStr(if self.blocked { 0x482 } else { 0x483 })?,
                HINT,
                1,
            );
            self.page.rows += 1;
        }
        if assets.touch_controls {
            return Ok(());
        }
        if has_brief {
            self.page.rows += 1;
            let hint = if self.detailed { 0x158d } else { 0x158c };
            self.page.wrap(
                font,
                &super::window::title(assets, hint, assets.key_name(18)?)?,
                WHITE,
            )?;
        }
        self.page.wrap(
            font,
            &super::window::title(assets, 0x1db9, assets.key_name(41)?)?,
            WHITE,
        )
    }
}

/// 9D98A0、9D9A50、9D9B02 共用毫秒到秒及原编号格式。
fn seconds(template: &str, ms: i32) -> String {
    template.replace("%.*f", &decimal(ms as f32 * 0.001, 1))
}

/// 9D9A18、9D9AC4 用无所有者的数值比较增减。
fn cost_color(actual: i32, base: i32) -> u32 {
    match actual.cmp(&base) {
        std::cmp::Ordering::Less => BONUS,
        std::cmp::Ordering::Equal => WHITE,
        std::cmp::Ordering::Greater => RED,
    }
}

/// 562990、562DC0 按模板顺序消耗索引三元组，替换符本身也从 CStringManager 读取。
fn property_text(
    assets: &Assets,
    skill: &CNRDSkill,
    maximum: i32,
    property: &SkillProperty,
) -> Result<String> {
    let template = assets.script_text(&property.text)?;
    let keys = [
        assets.strings.getStr(0x1e2)?,
        assets.strings.getStr(0x1e5)?,
        assets.strings.getStr(0x1e8)?,
    ];
    let mut output = String::new();
    let mut rest = template.as_str();
    for arg in &property.arguments {
        let Some((offset, precision, key)) = keys
            .iter()
            .enumerate()
            .filter_map(|(i, &key)| rest.find(key).map(|offset| (offset, i, key)))
            .min()
        else {
            break;
        };
        output.push_str(&rest[..offset]);
        let value = skill.property_value(arg, maximum)?;
        if precision == 0 {
            output.push_str(&(value.round() as i32).to_string());
        } else {
            output.push_str(&decimal(value, precision));
        }
        rest = &rest[offset + key.len()..];
    }
    output.push_str(rest);
    Ok(output)
}

/// 已学习技能的预览仅需所有者修正和倍率，不持有施放、输入、时钟或网络引用。
#[derive(Debug)]
struct PreviewOwner {
    rates: SkillMpRates,
    modifier: SkillModifierChain,
    weapon: [f32; 4],
    mp: f32,
    cooldown: f32,
}

impl PreviewOwner {
    /// 保留角色原有的修正链和装备倍率。浏览类别只改变所读的技能表。
    fn owner(&mut self) -> SkillOwner<'_> {
        SkillOwner {
            skill_mp_multiplier: self.mp,
            weapon_multipliers: self.weapon,
            cool_time_multiplier: self.cooldown,
            modifier: &mut self.modifier,
        }
    }
}

/// 场景可反复重建，同一会话只持有一个 33 号提示实例。
pub(crate) type SkillInfoWindow = std::rc::Rc<std::cell::RefCell<CNRDSkillInfoWindow>>;

#[derive(Debug, Default)]
pub(crate) struct CNRDSkillInfoWindow {
    touch_top: i32,
    touch_rect: Option<[i32;4]>,
    owner: Option<PreviewOwner>,
    source: Option<(i32, SkillDocument)>,
    current: Option<SkillInfoReport>,
    detailed: bool,
    mode: Option<usize>,
    pressed: [bool; 2],
    counts: std::collections::BTreeMap<i32, i32>,
    materials: Vec<(u32, u32)>,
    gold: u32,
}

impl CNRDSkillInfoWindow {
    /// 486370 查询主背包最小槽号的第一堆。相同物品的后续堆叠不改变提示颜色。
    pub(super) fn inventory(&mut self, data: &dnf_protocol::player::PlayerData) {
        let items = data
            .inventory
            .spaces
            .get(&0)
            .into_iter()
            .flat_map(|bag| bag.values())
            .map(|item| (item.id, item.additional));
        let gold = data.inventory.currency(0).unwrap_or_default();
        if gold != self.gold || !items.clone().eq(self.materials.iter().copied()) {
            self.gold = gold;
            self.materials.clear();
            self.materials.extend(items);
            self.current = None;
        }
    }
    /// 9DAA60 的预览对象与实战对象分离，逐帧重建的 HUD 只在所有者数值改变时失效。
    pub(super) fn bind(
        &mut self,
        player: &PlayerSkillEnvironment,
        skills: &SkillCollection,
        counts: &std::collections::BTreeMap<i32, i32>,
    ) {
        if let Some(old) = &mut self.owner {
            if old.modifier.job != getJob(player) {
                let materials = std::mem::take(&mut self.materials);
                *self = Self {
                    materials,
                    gold: self.gold,
                    ..Default::default()
                };
            } else if old.weapon == player.weapon_multipliers
                && old.mp == player.skill_mp_multiplier
                && old.cooldown == player.cool_time_multiplier
                && self.counts == *counts
                && old.modifier == player.modifier
            {
                if old.rates.sync(skills) {
                    self.current = None;
                }
                return;
            }
        }
        self.current = None;
        self.counts.clone_from(counts);
        self.mode.get_or_insert(player.modifier.mode as usize);
        let mut rates = self.owner.take().map_or_else(SkillMpRates::default, |o| o.rates);
        rates.sync(skills);
        self.owner = Some(PreviewOwner {
            rates,
            modifier: player.modifier.clone(),
            weapon: player.weapon_multipliers,
            mp: player.skill_mp_multiplier,
            cooldown: player.cool_time_multiplier,
        });
    }

    /// 9DAC30 两个独立按下边沿。项目上排 R 为第四格，说明快捷键改为 F6。
    pub(crate) fn key_state(&mut self, key: usize, down: bool) -> bool {
        let index = match key {
            18 => 0,
            41 => 1,
            _ => return false,
        };
        let previous = std::mem::replace(&mut self.pressed[index], down);
        if self.current.is_none() {
            return false;
        }
        if down && !previous {
            if key == 18 {
                self.detailed = !self.detailed;
            } else if let Some((_, doc)) = &self.source {
                // 568595 初始标记地下城，91D200 按表中第一个同名段标记其它类别。
                let current = self.mode.unwrap_or(3);
                self.mode = (1..=MODE_TAGS.len())
                    .map(|i| (current + i) % MODE_TAGS.len())
                    .find(|&mode| {
                        mode == 3
                            || (matches!(mode, 4 | 6 | 7 | 9 | 10)
                                && doc.sections.iter().any(|tag| {
                                    MODE_TAGS.iter().position(|s| s == tag) == Some(mode)
                                }))
                    });
            }
        }
        true
    }

    /// 失焦时释放两键，不让旧边沿改变下一个技能。
    pub(crate) fn clear_input(&mut self) {
        self.pressed = [false; 2];
        self.current = None;
        self.touch_top = 0;
        self.touch_rect = None;
    }

    /// 以职业 LST 定位 SKL。当前悬停技能的简要和详细说明共用同一次解析。
    fn show(
        &mut self,
        assets: &Assets,
        font: &mut Font,
        (icon, point): (Preview, [i32; 2]),
    ) -> Result<&SkillInfoReport> {
        let (id, blocked) = (icon.id, icon.command_blocked);
        let owner = self.owner.as_mut().context("skill preview owner missing")?;
        let job = u32::try_from(owner.modifier.job)?;
        if self.source.as_ref().is_none_or(|(old, _)| *old != id) {
            self.source = Some((
                id,
                SkillDocument::parse(
                    &skill_script(assets, job, id)?.context("skill path missing")?,
                )?,
            ));
        }
        let (_, doc) = self.source.as_ref().context("skill document missing")?;
        let selected = self.mode.unwrap_or(3);
        let mode = if MODE_TAGS
            .get(selected)
            .is_some_and(|s| doc.sections.iter().any(|tag| tag == s))
        {
            selected
        } else {
            3
        };
        if self.current.as_ref().is_none_or(|r| {
            r.skill != id
                || r.context != icon.context
                || r.levels != icon.levels
                || r.has_command != icon.has_command
                || r.mode != mode
                || r.detailed != self.detailed
                || r.blocked != blocked
        }) {
            self.touch_top = 0;
            let mut report = SkillInfoReport {
                context: icon.context,
                skill: id,
                levels: icon.levels,
                has_command: icon.has_command,
                mode,
                detailed: self.detailed,
                blocked,
                ..Default::default()
            };
            report.populate(assets, font, doc, owner, &self.counts, &self.materials, self.gold)?;
            self.current = Some(report);
        }
        let report = self.current.as_mut().context("skill description missing")?;
        if matches!(icon.context, 2 | 3) {
            report.page.anchor_size(point, 32);
        } else {
            report.page.anchor(point);
        }
        Ok(report)
    }
}

impl Scene {
    /// 按住说明区时指针停在原技能上，关闭、换技能或弹出模态即终止这次滚动。
    pub(crate) fn touch_skill_region(&self, point: [i32;2]) -> Option<(i32, i32)> {
        if !self.touch_controls || !self.window_focused || self.modal_start != 0 { return None }
        let view = self.skill_info.as_ref()?.borrow();
        let report = view.current.as_ref()?;
        crate::input::contains(view.touch_rect?,point).then_some((report.skill, view.touch_top))
    }

    /// 只修改当前提示的首行，滑到尽头时不把位移转交下面的窗口。
    pub(crate) fn scroll_skill_info(&self, id: i32, row: i32) {
        if let Some(window) = self.skill_info.as_ref() {
            let mut view = window.borrow_mut();
            if let Some(current) = view.current.as_ref().filter(|r| r.skill == id) {
                view.touch_top = row.clamp(0, (current.page.rows - TOUCH_LINES).max(0));
            }
        }
    }

    /// 在最终命中登记之后绘制，不给无焦点的 33 号窗口添加命中区。
    pub(crate) fn draw_skill_info(
        &self,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
        cursor_visible: bool,
    ) -> Result<Option<SkillInfoReport>> {
        let Some(window) = &self.skill_info else {
            return Ok(None);
        };
        let mut window = window.borrow_mut();
        let hovered = (cursor_visible && self.window_focused && self.pressed.is_none())
            .then(|| {
                if let Some((icon, point)) = self.hovered_skill() {
                    return Some((Preview::from(icon), point));
                }
                let (index, _) = self.hit()?;
                let preview = *self.learning_previews.get(&index)?;
                let point = self.states[index].position;
                let cursor = self.pointer?;
                (self.window_allows_hover(index, cursor)
                    && crate::input::contains([point[0], point[1], 228, 38], cursor))
                .then_some((preview, point))
            })
            .flatten();
        let Some(skill) = hovered else {
            window.current = None;
            window.touch_rect = None;
            return Ok(None);
        };
        if self.touch_controls {
            window.detailed = true;
            let mut report = window.show(assets, font, skill)?.clone();
            let page = &mut report.page;
            let [sx, sy] = skill.1;
            let mut visible = page.mobile_rows(window.touch_top, TOUCH_LINES);
            visible.anchor(skill.1);
            let [_,_,w,h] = visible.rect;
            let right = sx + if matches!(skill.0.context,2|3) {236} else {39};
            let view = self.screen_view();
            let x = if right + w <= view.left + view.width { right } else { sx - w - 9 };
            visible.rect = [x.clamp(view.left,view.left+view.width-w), (sy-h/2).clamp(0,480-h), w,h];
            window.touch_rect = Some(visible.rect);
            let clip = releaseClip(canvas, None);
            let result = visible.draw(assets,font,canvas);
            releaseClip(canvas, clip);
            result?;
            report.page = visible;
            return Ok(Some(report));
        }
        let report = window.show(assets, font, skill)?;
        let clip = releaseClip(canvas, None);
        let result = report.page.draw(assets, font, canvas);
        releaseClip(canvas, clip);
        result?;
        Ok(Some(report.clone()))
    }
}

// 横屏说明单列最多十八行，技能入口与另一侧的属性栏保持可见。
const TOUCH_LINES: i32 = 18;

/// 物品的技能等级词条与技能快捷栏共用职业注册表，失效的可选引用不占行。
pub(super) fn skill_script(assets: &Assets, job: u32, id: i32) -> Result<Option<Vec<u8>>> {
    let Some(mut docs) = SkillDocuments::for_job(&assets.pvf, job)? else {
        return Ok(None);
    };
    docs.script(id as u32)
}
