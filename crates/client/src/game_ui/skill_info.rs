//! CNRDSkillInfoWindow，快捷栏上下文 0。预览对象不进入战斗技能集合。
use super::{
    info::{DETAIL_KEY, InfoPage, decimal},
    quickslot::SkillIcon,
};
use crate::{assets::Assets, canvas::Canvas, font::Font, scene::Scene};
use anyhow::{Context, Result};
use dnf_game::{
    character::player_skill_environment::PlayerSkillEnvironment,
    skill::{
        CNRDSkill, SkillDataTables, SkillModifierChain, SkillOwner, SkillType, integer_level_table,
    },
};
use dnf_pvf::{
    appearance::numbered_paths,
    skill::{MODE_TAGS, SkillDocument, SkillProperty, SkillValue},
};
use serde::Serialize;

const MODE_KEY: &str = "F7";
const WHITE: u32 = 0xffffffff;
const HINT: u32 = 0xfffab65e;
const RED: u32 = 0xff3232ff;
const BONUS: u32 = 0xffffcd53;
const GRAY: u32 = 0xffdcdcdc;

#[derive(Clone, Debug, Default, Serialize)]
pub struct SkillInfoReport {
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
    /// 9D9430 上下文零。等级、指令封印来自当前图标，重新构造所查看类别的数值表。
    fn populate(
        &mut self,
        assets: &Assets,
        font: &mut Font,
        doc: &SkillDocument,
        owner: &mut PreviewOwner,
    ) -> Result<()> {
        let data = SkillDataTables::from_document(doc, owner.modifier.job as usize, self.mode)?;
        let mut skill = CNRDSkill::new(self.skill, data);
        skill.level = self.levels.level;
        let mut maximum = 0;
        let mut texts = std::collections::BTreeMap::new();
        let mut properties = std::collections::BTreeMap::new();
        let mut start = [0.0; 2];
        for declaration in doc.declarations_for_mode(self.mode)? {
            let tag = declaration.tag.as_str();
            match &declaration.value {
                SkillValue::Text(value) => {
                    texts.insert(tag, assets.script_text(value)?);
                }
                SkillValue::Integers(v) if tag == "[maximum level]" => maximum = v[0],
                SkillValue::Integers(v) if tag == "[start cool time]" => {
                    start = [v[0] as f32, v[1] as f32]
                }
                SkillValue::Property(p)
                    if (p.level_range[0]..=p.level_range[1]).contains(&self.levels.level) =>
                {
                    properties.entry(tag).or_insert(p);
                }
                _ => {}
            }
        }
        let text = |tag: &str| texts.get(tag).map(String::as_str).unwrap_or_default();
        let strings = &assets.strings;
        let category = strings.getStr(match self.mode {
            4 => 0x1db6,
            6 | 7 => 0x1db7,
            10 => 0x1db8,
            _ => 0x1db5,
        })?;
        let title = if self.levels.boosted() {
            BONUS
        } else {
            0xffc8c8c8
        };
        self.page.line(
            &format!("{} Lv {}{category}", text("[name]"), self.levels.level),
            title,
        );
        self.page.line(text("[name2]"), title);
        self.page.rows += 1;
        let cast = skill.casting_time(&mut owner.modifier);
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
            self.page.add(
                &format!("MP {mp}"),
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
        if start != [0.0; 2] {
            let table = integer_level_table(start, maximum)?;
            let ms = table
                .get((self.levels.level - 1) as usize)
                .copied()
                .unwrap_or_default();
            if ms > 0 {
                self.page.line(&seconds(strings.getStr(0x1db0)?, ms), WHITE);
            }
        }
        let explain = text("[command key explain]");
        if !explain.is_empty() {
            if self.blocked {
                self.page.line(strings.getStr(0x47e)?, RED);
            } else {
                self.page.line(explain, WHITE);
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
        let basic = text("[basic explain]");
        let has_brief = !basic.is_empty() || properties.contains_key("[basic property]");
        if self.detailed || !has_brief {
            if let Some(property) = properties.get("[level property]") {
                self.page.rows += 1;
                self.page.wrap(
                    font,
                    &property_text(assets, &skill, maximum, property)?,
                    WHITE,
                )?;
            }
            let explain = text("[explain]");
            if !explain.is_empty() {
                self.page.rows += 1;
                self.page.wrap(font, explain, GRAY)?;
            }
        } else if !basic.is_empty() {
            self.page.rows += 1;
            self.page.wrap(font, basic, GRAY)?;
        } else if let Some(property) = properties.get("[basic property]") {
            self.page.rows += 1;
            self.page.wrap(
                font,
                &property_text(assets, &skill, maximum, property)?,
                WHITE,
            )?;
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
        if has_brief {
            self.page.rows += 1;
            let hint = if self.detailed { 0x158d } else { 0x158c };
            self.page.wrap(
                font,
                &super::window::title(assets, hint, DETAIL_KEY)?,
                WHITE,
            )?;
        }
        self.page.wrap(
            font,
            &super::window::title(assets, 0x1db9, MODE_KEY)?,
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
    owner: Option<PreviewOwner>,
    source: Option<(i32, SkillDocument)>,
    current: Option<SkillInfoReport>,
    detailed: bool,
    mode: Option<usize>,
    pressed: [bool; 2],
}

impl CNRDSkillInfoWindow {
    /// 9DAA60 的预览对象与实战对象分离，逐帧重建的 HUD 只在所有者数值改变时失效。
    pub(super) fn bind(&mut self, player: &PlayerSkillEnvironment) {
        if let Some(old) = &self.owner {
            if old.modifier.job != player.job {
                *self = Self::default();
            } else if old.weapon == player.weapon_multipliers
                && old.mp == player.skill_mp_multiplier
                && old.cooldown == player.cool_time_multiplier
                && old.modifier == player.modifier
            {
                return;
            }
        }
        self.current = None;
        self.mode.get_or_insert(player.modifier.mode as usize);
        self.owner = Some(PreviewOwner {
            modifier: player.modifier.clone(),
            weapon: player.weapon_multipliers,
            mp: player.skill_mp_multiplier,
            cooldown: player.cool_time_multiplier,
        });
    }

    /// 9DAC30 两个独立按下边沿。项目上排 R 为第四格，说明快捷键改为 F6。
    pub(crate) fn key_state(&mut self, key: &str, down: bool) -> bool {
        let index = match key {
            DETAIL_KEY => 0,
            MODE_KEY => 1,
            _ => return false,
        };
        let previous = std::mem::replace(&mut self.pressed[index], down);
        if self.current.is_none() {
            return false;
        }
        if down && !previous {
            if key == DETAIL_KEY {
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
    }

    /// 以职业 LST 定位 SKL。当前悬停技能的简要和详细说明共用同一次解析。
    fn show(
        &mut self,
        assets: &Assets,
        font: &mut Font,
        (icon, point): (&SkillIcon, [i32; 2]),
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
                || r.levels != icon.levels
                || r.has_command != icon.has_command
                || r.mode != mode
                || r.detailed != self.detailed
                || r.blocked != blocked
        }) {
            let mut report = SkillInfoReport {
                skill: id,
                levels: icon.levels,
                has_command: icon.has_command,
                mode,
                detailed: self.detailed,
                blocked,
                ..Default::default()
            };
            report.populate(assets, font, doc, owner)?;
            self.current = Some(report);
        }
        let report = self.current.as_mut().context("skill description missing")?;
        report.page.anchor(point);
        Ok(report)
    }
}

impl Scene {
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
            .then(|| self.hovered_skill())
            .flatten();
        let Some(skill) = hovered else {
            window.current = None;
            return Ok(None);
        };
        let report = window.show(assets, font, skill)?;
        let clip = canvas.clip(None);
        let result = report.page.draw(assets, font, canvas);
        canvas.clip(clip);
        result?;
        Ok(Some(report.clone()))
    }
}

/// 物品的技能等级词条与技能快捷栏共用职业注册表，失效的可选引用不占行。
pub(super) fn skill_script(assets: &Assets, job: u32, id: i32) -> Result<Option<Vec<u8>>> {
    let lists = numbered_paths(&assets.pvf.read("skill/skilllist.lst")?)?;
    let Some(list) = lists.get(&job) else {
        return Ok(None);
    };
    let paths = numbered_paths(&assets.pvf.read(&format!("skill/{list}"))?)?;
    let Some(path) = paths.get(&(id as u32)) else {
        return Ok(None);
    };
    Ok(Some(assets.pvf.read(&format!("skill/{path}"))?))
}
