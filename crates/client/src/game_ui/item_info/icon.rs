//! 483750 的物品绑定、封装、胜点价格边框及脚本图标标记。
use crate::{
    assets::Assets,
    canvas::{Canvas, SpriteStyle},
    font::Font,
    scene::Scene,
};
use anyhow::{Context, Result};
use dnf_pvf::{
    equipment::ItemFields,
    ui::parameters::{NumberSet, SpriteRef},
};

#[derive(Clone, Debug)]
pub(crate) struct IconDecoration {
    attach: u8,
    stack_limit: Option<i32>,
    finish_point_price: bool,
    mark: Option<SpriteRef>,
}

impl IconDecoration {
    /// 484B61 的 108E3EC 供 483CB5 物品条件和 561D74 技能等级不足共用。
    pub(crate) const REQUIREMENT_MASK: (&'static str, i32, u8) =
        ("interface/iteminventorywindow.img", 4, 0x4d);

    /// 附着类型与装备、材料及任务物品共用一张原编号表。
    pub(super) fn attach(kind: &str) -> u8 {
        match kind {
            "[trade]" => 1,
            "[trade delete]" => 2,
            "[sealing]" => 3,
            _ => 0,
        }
    }

    /// 8DB719、8D8207 使用同一原类型值；标记来自各自作用域的 icon mark。
    fn read(fields: &ItemFields) -> Result<Self> {
        let attach = Self::attach(fields.value("[attach type]"));
        let mark = fields
            .field("[icon mark]")
            .map(|field| -> Result<_> {
                let [path, frame] = field.values.as_slice() else {
                    anyhow::bail!("invalid icon mark");
                };
                Ok(SpriteRef {
                    path: path.clone(),
                    frame: frame.parse().context("invalid icon mark frame")?,
                })
            })
            .transpose()?;
        Ok(Self {
            attach,
            stack_limit: fields.number("[stack limit]"),
            finish_point_price: fields
                .number("[finish point price]")
                .is_some_and(|n| n != 0),
            mark,
        })
    }

    /// 483600 和 4836C8 共用两套右对齐数字，任务槽未提供堆叠上限时用普通颜色。
    pub(crate) fn count_spec(count:u32, limit:Option<u32>)->Result<NumberSet> {
        let (path,first_frame)=if limit.is_some_and(|n|n!=0 && count>=n) {
            ("interface/mininumberset.img",-1)
        }else{
            ("interface/skillbuywindow.img",13)
        };
        Ok(NumberSet {path:path.into(),first_frame,digits:7,spacing:0,alignment:2,value:count.try_into()?,zero_pad:false})
    }

    /// 4836C8 按堆栈上限选择数字组，484B97 的位数在 BB6956 限为七位，右对齐。
    fn draw_count(
        &self,
        assets: &mut Assets,
        canvas: &mut Canvas,
        [x, y]: [i32; 2],
        count: u32,
    ) -> Result<()> {
        if count <= 1 {
            return Ok(());
        }
        let limit = dnf_game::inventory::stack_limit(self.stack_limit)?;
        let spec = Self::count_spec(count, Some(limit))?;
        let value = spec.value;
        Scene::draw_numbers(assets, canvas, &spec, value, [x + 27, y + 1], 255)?;
        Ok(())
    }

    /// 460D10 由装扮实例的首孔决定起点。45A410 先绘孔底，已镶嵌时再叠加同色徽章。
    fn draw_avatar_sockets(
        assets: &mut Assets,
        canvas: &mut Canvas,
        [x, y]: [i32; 2],
        bytes: &[u8],
    ) -> Result<()> {
        const IMAGE: &str = "interface/avatar_iconslot.img";
        const OFFSETS: [[i32; 2]; 5] = [[0, 20], [21, 21], [15, 21], [9, 21], [21, 15]];
        let mut cells = dnf_pvf::equipment::avatar_sockets(bytes)?.peekable();
        let start = usize::from(!cells.peek().is_some_and(|cell| cell.mask == 16));
        for (cell, &[dx, dy]) in cells.zip(&OFFSETS[start..]) {
            // 45A52C 的跳表按孔色选择两帧，白金孔有独立的底图和填充图。
            let (base, filled) = match cell.mask {
                1 => (3, 7),
                2 => (1, 5),
                4 => (2, 6),
                8 => (0, 4),
                16 => (8, 9),
                _ => continue,
            };
            canvas.sprite(&assets.sprite(IMAGE, base)?, x + dx, y + dy);
            if cell.jewel != 0 {
                canvas.sprite(&assets.sprite(IMAGE, filled)?, x + dx, y + dy);
            }
        }
        Ok(())
    }

    /// 483750 先封装，再胜点价格，再 attach 类型，最后绘制 mark；不以 rarity 决定边框。
    fn draw(
        &self,
        assets: &mut Assets,
        canvas: &mut Canvas,
        [x, y]: [i32; 2],
        sealed: u8,
    ) -> Result<()> {
        if self.attach == 3 && sealed != 0 {
            canvas.sprite(&assets.sprite("interface/base.img", 0x77)?, x, y);
            canvas.sprite_styled(
                &assets.sprite("interface/base.img", 0x76)?,
                [x + 1, y + 1],
                SpriteStyle {
                    effect: 2,
                    ..Default::default()
                },
            );
        } else if let Some(frame) = if self.finish_point_price {
            Some(2)
        } else {
            match self.attach {
                1 | 3 => Some(0),
                2 => Some(1),
                _ => None,
            }
        } {
            canvas.sprite(&assets.sprite("item/attachicon.img", frame)?, x, y);
        }
        if let Some(mark) = &self.mark {
            canvas.sprite(&assets.sprite(&mark.path, mark.frame)?, x, y);
        }
        Ok(())
    }
}

impl Scene {
    /// 同一个登记格消费当前实例；源图标捕获期间装饰一同隐藏，同编号的其它实例不受影响。
    pub(crate) fn draw_item_decorations(
        &self,
        index: usize,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
    ) -> Result<()> {
        if self.dragging_icon(index) {
            return Ok(());
        }
        for slot in self
            .items
            .slots
            .iter()
            .filter(|slot| slot.hit.after == index
                && slot.hit.context != super::PACKAGE_ITEM && !slot.hit.cash_product())
        {
            let Some(item) = &slot.hit.item else {
                continue;
            };
            // A2A3B1 / A2A431 的第二帧仅覆盖有徽章的孔；暂放项按 700 毫秒半周期渐变。
            if let Some(socket) = slot.socket {
                let alpha = if socket.pending {
                    (255 * crate::animation::triangle_phase(self.elapsed_ms, 700)? / 700) as u8
                } else {
                    255
                };
                let [x, y] = slot.position(self);
                canvas.sprite_styled(
                    &assets.sprite(crate::game_ui::emblem::IMAGE, socket.frame + 1)?,
                    [x - 23, y - 32],
                    SpriteStyle {
                        effect: 2,
                        rgba: crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
                        ..Default::default()
                    },
                );
                continue;
            }
            if !assets.item_icon_decorations.contains_key(&item.id) {
                let catalog = assets.equipment()?;
                // 三类物品已在注册时检查标记和价格，首次翻页无需重新读取 STK。
                let decoration = if let Some(stk) = catalog.1.stackables.get(&item.id)
                    && let Some(m) = &stk.material
                {
                    IconDecoration {
                        attach: IconDecoration::attach(
                            m.attach_type.as_deref().unwrap_or_default(),
                        ),
                        stack_limit: stk.stack_limit,
                        finish_point_price: m
                            .numbers
                            .get("[finish point price]")
                            .is_some_and(|&v| v != 0),
                        mark: m.icon_mark.as_ref().map(|icon| SpriteRef {
                            path: icon.path.clone(),
                            frame: icon.frame,
                        }),
                    }
                } else {
                    IconDecoration::read(&catalog.item_info(&assets.pvf, item.id)?)?
                };
                assets.item_icon_decorations.insert(item.id, decoration);
            }
            let decoration = assets.item_icon_decorations[&item.id].clone();
            let position = slot.position(self);
            // 483C97 → 483660 在边框之前画数量。装备的 additional 是品质种子。
            // 969F92 的徽章页传入的是扣除暂放数后的实例，窗口内单枚副本没有数量角标。
            // 971E57..971E6B 的宠物格同样传入数量显示标志，仅 STK 使用堆数。
            if (slot.stackable.is_some() && (slot.hit.context <= 1 || slot.hit.space == 2
                || slot.hit.context == 3 && slot.hit.space == 7))
                || (slot.hit.context == 2 && slot.hit.space == 0)
                || ((matches!(slot.hit.context, super::MAIL_ITEM | super::AUCTION_ITEM)
                    || slot.hit.space == super::super::private_store::SPACE
                    || slot.hit.context == 4 && slot.hit.space == dnf_protocol::exchange::SPACE)
                    && assets.equipped_catalog()?.1.stackables.contains_key(&item.id))
            {
                decoration.draw_count(assets, canvas, position, item.additional)?;
            }
            // 483741 在 483750 的边框和 483CB5 的条件遮罩之前调用装备虚表 +10。
            if !item.avatar_sockets.is_empty()
                && assets.equipped_catalog()?.0.get(&item.id).is_some_and(|e| e.slot <= 8)
            {
                IconDecoration::draw_avatar_sockets(assets, canvas, position, &item.avatar_sockets)?;
            }
            decoration.draw(assets, canvas, position, item.sealed)?;
            // 483CAF → 58D950。试用图标随实例 UID，放在普通边框之后、资格遮罩之前。
            if !slot.hit.another
                && (slot.hit.space == 3 && slot.hit.slot == 19
                    || slot.hit.space == 7 && dnf_protocol::inventory::CREATURE_SLOTS.contains(&slot.hit.slot))
                && self.items.viewer.as_ref()
                    .and_then(|v| v.creatures.get(&item.additional))
                    .is_some_and(|r| r.trial())
                && assets.equipped_catalog()?.0.get(&item.id)
                    .is_some_and(|e| e.slot == 19 && e.parameters.as_ref().and_then(|v| v.sub_type) == Some(0))
            {
                canvas.sprite(&assets.sprite("interface/demoicon.img", 0)?, position[0], position[1]);
            }
            if !slot.hit.another && self.items.locks.iter().any(|l| l.space == slot.hit.space && l.slot == slot.hit.slot) {
                // 沿用本版 Base.img 的锁标，锁的生效和移除只看 270。
                canvas.sprite(&assets.sprite("interface/base.img", 0x9c)?, position[0], position[1]);
            }
            // 项目将损坏实例纳入 483CB5..483CF6 的资格遮罩，覆盖数量、边框和标记，冷却仍在上层。
            if let Some(viewer) = &self.items.viewer
                && !dnf_game::inventory::meets_item_requirements(
                    assets.equipped_catalog()?,
                    item,
                    viewer.job,
                    viewer.equip_level(assets,item.id)?,
                    self.items.pause,
                    self.items.tower_consumables_only,
                    viewer.equipped.iter().any(|w| w.slot == 19),
                    |id| viewer.skill_level(id),
                )?
            {
                let (path, frame, alpha) = IconDecoration::REQUIREMENT_MASK;
                canvas.sprite_styled(
                    &assets.sprite(path, frame)?,
                    position,
                    SpriteStyle {
                        rgba: crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
                        ..Default::default()
                    },
                );
            }
            // 9BDF0F 将经过的毫秒减半后交给 483A20 的冷却结束帧。
            if slot.hit.space == crate::game_ui::emblem::TEMP_SPACE
                && let Some(start) = self.items.box_started
            {
                crate::game_ui::quickslot::draw_cool_time(
                    assets, canvas, [position[0] - 1, position[1] - 1],
                    [1, -((self.elapsed_ms.saturating_sub(start).min(1000) / 2) as i32)],
                )?;
            }
            if let Some(time) = slot.cool_time {
                crate::game_ui::quickslot::draw_icon_cool_time(assets, font, canvas, position, time)?;
            }
        }
        Ok(())
    }
}
