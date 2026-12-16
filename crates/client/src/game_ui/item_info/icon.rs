//! 483750 的物品绑定、封装、胜点价格边框及脚本图标标记。
use crate::{
    assets::Assets,
    canvas::{Canvas, SpriteStyle},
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
    /// 8DB719、8D8207 使用同一原类型值；标记来自各自作用域的 icon mark。
    fn read(fields: &ItemFields) -> Result<Self> {
        let attach = match fields.value("[attach type]") {
            "[trade]" => 1,
            "[trade delete]" => 2,
            "[sealing]" => 3,
            _ => 0,
        };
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
        let (path, first_frame) = if count >= limit {
            ("interface/mininumberset.img", -1)
        } else {
            ("interface/skillbuywindow.img", 13)
        };
        let value = i32::try_from(count)?;
        let spec = NumberSet {
            path: path.into(),
            first_frame,
            digits: 7,
            spacing: 0,
            alignment: 2,
            value,
            zero_pad: false,
        };
        Scene::draw_numbers(assets, canvas, &spec, value, [x + 27, y + 1], 255)?;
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
        canvas: &mut Canvas,
    ) -> Result<()> {
        if self.dragging_icon(index) {
            return Ok(());
        }
        for slot in self
            .items
            .slots
            .iter()
            .filter(|slot| slot.hit.after == index)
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
                        rgba: [255, 255, 255, alpha],
                        ..Default::default()
                    },
                );
                continue;
            }
            if !assets.item_icon_decorations.contains_key(&item.id) {
                let catalog = assets.equipment()?;
                let fields = catalog.item_info(&assets.pvf, item.id)?;
                assets
                    .item_icon_decorations
                    .insert(item.id, IconDecoration::read(&fields)?);
            }
            let decoration = assets.item_icon_decorations[&item.id].clone();
            let position = slot.position(self);
            // 969F92 的徽章页传入的是扣除暂放数后的实例，窗口内单枚副本没有数量角标。
            if slot.hit.context == 2 && slot.hit.space == 0 {
                decoration.draw_count(assets, canvas, position, item.additional)?;
            }
            decoration.draw(assets, canvas, position, item.sealed)?;
        }
        Ok(())
    }
}
