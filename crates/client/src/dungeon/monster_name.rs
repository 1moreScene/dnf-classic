//! 怪物实例姓名由头顶文字和目标血条共用，等级由血条另行拼接。
use super::{Assets, Scene};
use crate::{font::Font, layout::styled_text};
use anyhow::Result;
use dnf_game::combat::{
    is_boss, is_champion, is_common_champion, is_super_champion, named_monster,
};
use dnf_game::dungeon::battle::Monster;
use dnf_pvf::ui::TextStyle;

/// 4BD48C 的怪物与 495092 → 4CE300 的 APC 领主共用 873 号名称格式。
pub(super) fn boss_name(assets: &Assets, name: &str) -> Result<String> {
    Ok(assets.strings.getStr(873)?.replacen("%s", name, 1))
}

/// 4BD48C 和 51053B 按实例类型修饰 +1DC 的 MOB 名称。
pub(super) fn display_name(assets: &Assets, m: &Monster) -> Result<String> {
    let display = m.display();
    let name = assets.script_text(&display.name)?;
    let kind = m.info.monster_type;
    if is_boss(kind) {
        return boss_name(assets, &name);
    }
    let Some(element) = display.element else {
        return Ok(name);
    };
    let prefix = if is_super_champion(kind) {
        assets.strings.getStr(1605)?
    } else {
        ""
    };
    let attribute = assets.strings.getStr(1600 + element as i32)?;
    Ok(format!("{prefix}{attribute}{name}"))
}

/// 同房同模板的本地化姓名可以复用。箱子、封印门和召唤物实际出场时才查表。
#[derive(Default)]
pub(super) struct OverheadNames {
    names: std::cell::RefCell<std::collections::BTreeMap<NameKey, String>>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct NameKey {
    index: u16,
    kind: u8,
    element: Option<usize>,
    ally_level: Option<u8>,
}

/// 503F81 先设置绿名，503FB5…5040BA 的领主、精英和同队分支随后覆盖它。
fn name_style(index: u16, kind: u8, ally: bool) -> Option<(u32, bool)> {
    if is_boss(kind) || is_super_champion(kind) {
        Some((0xfff000ff, false))
    } else if is_common_champion(kind) {
        Some((0xffff6bb3, false))
    } else if ally {
        Some((0xffffe700, true))
    } else {
        named_monster(index).then_some((0xff1eff96, false))
    }
}

/// 50413F…50418D 的复活项留空但仍占一行，异常状态抗性有独立词条。
fn property_string(code: u32) -> Option<i32> {
    match code {
        0x20013 => None,
        0x3001b => Some(4756),
        _ => Some(1573 + (code & 0xff) as i32),
    }
}

impl OverheadNames {
    /// 503F23…503F4C 按当前高度投影，51142A…51147A 的居中描边样式持续到最后一条属性。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        m: &Monster,
        [x, y]: [i32; 2],
        local_team: u16,
    ) -> Result<i32> {
        let head = y - m.hit_height();
        let index = m.info.monster_index;
        let kind = m.info.monster_type;
        let Some((color, with_level)) = name_style(index, kind, m.team() == local_team) else {
            return Ok(head);
        };
        let Some(dx) = m.overhead_offset() else {
            return Ok(head);
        };
        let key = NameKey {
            index,
            kind,
            element: m.display().element,
            ally_level: with_level.then_some(m.info.monster_level),
        };
        let mut names = self.names.borrow_mut();
        let name = match names.entry(key) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => {
                let mut name = display_name(assets, m)?;
                // 5040A1 的 D245EC 为 Lv.%d %s，仅同队分支带等级。
                if let Some(level) = e.key().ally_level {
                    name = format!("Lv.{level} {name}");
                }
                e.insert(name)
            }
        };
        if name.is_empty() {
            return Ok(head);
        }
        let [owner, uid] = m.identity();
        let control = format!("mob-{owner}-{uid}-name");
        let x = x + dx - 75;
        let y = head - 30;
        let style = TextStyle {
            string_id: 0,
            width: 180,
            alignment: 1,
            bold: false,
            outline: true,
            line_limit: 1,
            rgba: color.to_le_bytes(),
        };
        styled_text(scene, assets, font, &control, name, [x, y], style)?;
        if !is_champion(kind) {
            return Ok(y);
        }
        // 504118…5041B5 从姓名向上每行 15 像素，使用同一字体和不透明白色。
        let mut top = y;
        for (line, &code) in m.champion_properties().enumerate() {
            let Some(id) = property_string(code) else {
                continue;
            };
            let text = assets.strings.getStr(id)?.to_owned();
            top = y - 15 * (line as i32 + 1);
            styled_text(
                scene,
                assets,
                font,
                &format!("{control}-property-{line}"),
                &text,
                [x, top],
                TextStyle {
                    rgba: [255; 4],
                    ..style
                },
            )?;
        }
        Ok(top)
    }
}

#[cfg(test)]
#[path = "monster_name_test.rs"]
mod tests;
