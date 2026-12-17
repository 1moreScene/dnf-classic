//! 怪物实例姓名由头顶文字和目标血条共用，等级由血条另行拼接。
use super::{Assets, Scene};
use crate::{font::Font, layout::styled_text};
use anyhow::{Context, Result};
use dnf_game::dungeon::battle::Monster;
use dnf_pvf::ui::TextStyle;

/// 4BD48C 和 51053B 按实例类型修饰 +1DC 的 MOB 名称。
pub(super) fn display_name(assets: &Assets, m: &Monster) -> Result<String> {
    let display = m.display();
    let name = assets.script_text(&display.name)?;
    let kind = m.info.monster_type;
    if kind == 3 {
        return Ok(assets.strings.getStr(873)?.replacen("%s", &name, 1));
    }
    let Some(element) = display.element else {
        return Ok(name);
    };
    let prefix = if kind == 2 {
        assets.strings.getStr(1605)?
    } else {
        ""
    };
    let attribute = assets.strings.getStr(1600 + element as i32)?;
    Ok(format!("{prefix}{attribute}{name}"))
}

/// 4CBE14 → AD61F0 用主体首帧的 ANI 偏移、IMG 裁剪与缩放求上沿。
pub(super) fn body_height(assets: &mut Assets, body: &str) -> Result<i32> {
    Ok(assets
        .animation(body)?
        .frames
        .first()
        .context("monster waiting frame missing")?
        .bounds(assets, 1.)?
        .top)
}

/// 随房间实例保存固定的显示资料，绘制时只更新投影坐标。
pub(super) struct OverheadName {
    control: String,
    name: String,
    height: i32,
}

impl OverheadName {
    /// 503FB5 的领主分支。通知 29 的 5 至 8 走 APC 虚表，保留其角色姓名。
    pub(super) fn load(assets: &mut Assets, m: &Monster) -> Result<Self> {
        let [kind, uid] = m.identity();
        Ok(Self {
            control: format!("mob-{kind}-{uid}-name"),
            name: display_name(assets, m)?,
            height: body_height(assets, m.idle_body())?,
        })
    }

    /// 503F23..503F4C 按身高偏移，51142A..51147A 初始化单行居中描边样式。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        [x, y]: [i32; 2],
    ) -> Result<()> {
        styled_text(
            scene,
            assets,
            font,
            &self.control,
            &self.name,
            [x - 75, y - self.height - 30],
            TextStyle {
                string_id: 0,
                width: 180,
                alignment: 1,
                bold: false,
                outline: true,
                line_limit: 1,
                // 503FEA → 5040F7 按小端 RGBA 传给公共文字绘制。
                rgba: 0xfff000ff_u32.to_le_bytes(),
            },
        )?;
        Ok(())
    }
}
