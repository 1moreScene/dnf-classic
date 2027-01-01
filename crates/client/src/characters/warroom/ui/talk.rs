//! 战场阶段的图片提示。脚本控制图层顺序和出现时间，输入继续由当前房间状态决定。
use super::*;
use dnf_game::dungeon::BattleTalk;

#[derive(Default)]
pub(super) struct Talk(Option<BattleTalk>);

/// 首行两张带波次的图将数字空位留给 A57AA0。所有消息的白色字身到四边各留两像素黑描边。
fn message(
    scene: &mut Scene,
    assets: &mut Assets,
    id: ControlId,
    frame: i32,
    [width, height]: [i32; 2],
) -> Result<()> {
    let text = war_text(assets, "battlestep", frame)?;
    let white = [255; 3];
    if matches!(frame, 12 | 13) {
        // 12、13 的「제」字身是 [2,19)，后文从 60 开始。原数字图在 31、43 原位叠加。
        let (first, rest) = text
            .split_once("%d")
            .context("missing TLK wave placeholder")?;
        picture_text(
            scene,
            assets,
            id,
            Erase::All,
            &[
                Label::new(first, [0, 0, 21, height], white)
                    .outline(2)
                    .left(),
                Label::new(rest, [58, 0, width - 58, height], white)
                    .outline(2)
                    .left(),
            ],
        )?;
    } else {
        let line = Label::new(&text, [0, 0, width, height], white)
            .outline(2)
            .left();
        picture_text(scene, assets, id, Erase::All, &[line])?;
    }
    Ok(())
}

impl Talk {
    /// B29B84 加载当前战场的 TLK，A57CA0 先画脚本图层，A57AA0 再画波次数字。
    pub(super) fn draw(
        &mut self,
        scene: &mut Scene,
        assets: &mut Assets,
        view: &View<'_>,
        room: &WarRoomInfo,
    ) -> Result<()> {
        let Some((wave, last)) = view.progress else {
            return Ok(());
        };
        if room.state < wire::BATTLE_SPAWN || (view.result.is_some() && room.state != wire::RESULT)
        {
            return Ok(());
        }
        if self.0.is_none() {
            for name in assets.missing_manifests(&[&["warroom-talk-resources.json"]]) {
                assets.mount(name)?;
            }
            self.0 = Some(BattleTalk::load_war_room(&assets.pvf)?);
        }
        let script = self.0.as_ref().context("missing WarRoom TLK")?;
        let elapsed = i32::try_from(view.phase_ms).unwrap_or(i32::MAX);
        // 头像、消息及独立波数使用同一贴底基线。触屏物品栏和职业次数槽不能被对白盖住。
        let bottom = scene
            .touch_war
            .as_ref()
            .and_then(|war| war.item_top)
            .unwrap_or(crate::town::mobile::HEIGHT);
        for (index, image) in script
            .war_room(room.state, wave, last, elapsed)
            .iter()
            .enumerate()
        {
            let [width, height] = assets.sprite(image.path, image.frame)?.canvas;
            let [x, y] = image.position(width, height);
            let draw = if image.is_background() {
                layout::page_background
            } else {
                layout::image
            };
            let id = draw(
                scene,
                assets,
                &format!("war-talk-{index}"),
                image.path,
                image.frame,
                [x, y + bottom - crate::town::mobile::HEIGHT],
            )?;
            scene.set_alpha(id, image.alpha)?;
            if (12..=17).contains(&image.frame) {
                message(scene, assets, id, image.frame, [width, height])?;
            }
            // 头像从原绘制区左侧滑入，避免宽屏的额外区域提前露出头像。
            if !image.is_background() && (x < 0 || x + width > crate::town::VIEW_WIDTH) {
                scene.set_image_clip(id, Some([-x, 0, crate::town::VIEW_WIDTH, height]))?;
            }
        }
        Ok(())
    }
}
