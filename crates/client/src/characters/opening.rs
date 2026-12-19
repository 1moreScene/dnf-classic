//! CNRDComicCutWindow 与 CNRDComicCutConfirmWindow 共享的翻页、确认及计时。
use super::*;

const CONTROLLER: &str = "interface/tutorial02/openningcontroller.img";

#[derive(Serialize)]
pub(super) struct Comic {
    image: String,
    page: i32,
    count: i32,
    confirm: bool,
    pub(super) finished: bool,
    direction: i32,
    changed: u64,
    pointer: Option<[i32; 2]>,
    moved: u64,
    reveal: Option<u64>,
}

impl CharacterFlow {
    /// 首次装载的通知与普通选图同序，此时没有城镇或世界地图输入。
    pub(super) fn loading_tutorial(&self) -> bool {
        self.state.page == Page::Town && self.dungeon.as_ref().is_some_and(DungeonScene::tutorial)
    }
}

/// A0FF39..A10264 与 A7A1B6、A7A1C6 共同分派发言结束后的下一教学模块。
pub(super) fn next_dialog(module: u8) -> Option<i32> {
    Some(match module {
        0 => 5,
        5 => 33,
        33 => 1,
        1..=3 | 6..=8 => i32::from(module) + 1,
        4 => 10,
        10 => 6,
        _ => return None,
    })
}

impl Comic {
    /// 9EE710 读取职业与 IMG 总帧数，六个职业复用同一窗口。
    pub(super) fn load(assets: &mut Assets, job: u8) -> Result<Self> {
        assets.mount("dungeon-opening-resources.json")?;
        let jobs = [
            "swordman",
            "fighter",
            "gunner",
            "mage",
            "priest",
            "femalegunner",
        ];
        let job = jobs.get(usize::from(job)).context("missing comic job")?;
        let image = format!("interface/tutorial02/comiccut{job}.img");
        let count = assets.sprite_count(&image)?;
        ensure!(count > 0, "empty comic");
        Ok(Self {
            image,
            page: 0,
            count,
            confirm: false,
            finished: false,
            direction: 0,
            changed: 0,
            pointer: None,
            moved: 0,
            reveal: None,
        })
    }

    /// 9EE8F0 使用原控制条的三组帧，确认窗拥有独立的模态输入。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        scene.set_cursor(crate::cursor::CNRDCursor::new(true));
        let page = layout::image(scene, assets, "comic", &self.image, self.page, [0, 0])?;
        // 六套 ComicCut 的 640×480 像素中，正文共用居中的 616×462 区域。
        // 只缩放漫画，翻页位移、控制条、确认窗和指针仍使用游戏坐标。
        const SCALE: f32 = 640.0 / 616.0;
        scene.set_image_scale(page, [320, 240], [SCALE; 2])?;
        layout::image(scene, assets, "comic-control", CONTROLLER, 0, [192, 480])?;
        for (name, first) in [("comic-back", 1), ("comic-next", 6), ("comic-skip", 11)] {
            scene.add_control(
                Control::new(
                    name,
                    [0, 480],
                    P::Button(Button {
                        path: CONTROLLER.into(),
                        frames: [first, first + 1, first + 3, first + 3],
                    }),
                )?,
                assets,
            )?;
        }
        if self.confirm {
            scene.begin_modal();
            let message = assets.strings.getStr(0x1917)?.to_owned();
            crate::dialog::question(scene, assets, font, &message, 125)?;
        }
        Ok(())
    }

    /// 9EEDF0 上一页在首页停住，末页继续与跳过共用确认窗。
    pub(super) fn action(&mut self, key: &str, scene: &mut Scene) -> Result<()> {
        if self.confirm {
            match key {
                "party-yes" | "Enter" => self.finished = true,
                "party-no" | "Escape" => self.confirm = false,
                _ => {}
            }
            return Ok(());
        }
        let direction = match key {
            "comic-back" | "ArrowLeft" | "ArrowUp" if self.page > 0 => -1,
            "comic-next" | "ArrowRight" | "ArrowDown" | "Enter" | "Space" | " " => 1,
            "comic-skip" | "Escape" => {
                self.confirm = true;
                return Ok(());
            }
            _ => return Ok(()),
        };
        if self.page + direction == self.count {
            self.confirm = true;
        } else {
            self.page += direction;
            self.direction = direction;
            self.changed = scene.elapsed_ms;
            scene.audio.play("TUTORIAL");
        }
        Ok(())
    }

    /// 9EF2D4 每二十秒自动前进，最后一页等待操作。
    pub(super) fn update(&mut self, scene: &mut Scene) -> Result<bool> {
        if self.pointer != scene.pointer {
            if scene.elapsed_ms.saturating_sub(self.moved) > 3000 {
                self.reveal = Some(scene.elapsed_ms);
            }
            self.pointer = scene.pointer;
            self.moved = scene.elapsed_ms;
        }
        if !self.confirm
            && self.page + 1 < self.count
            && scene.elapsed_ms.saturating_sub(self.changed) > 20_000
        {
            self.action("comic-next", scene)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// 9EEC31 从屏幕半宽滑入，9EF120 在 446 和 480 间移动控制条。
    pub(super) fn animate(&self, scene: &mut Scene) -> Result<()> {
        if scene.elapsed_ms > 3000 && scene.audio.stage.is_empty() {
            scene.audio.stage.push("M_TUTORIAL".into());
        }
        let remaining = 1000_u64.saturating_sub(scene.elapsed_ms.saturating_sub(self.changed));
        scene.set_position(
            scene.find("comic")?,
            [self.direction * 320 * remaining as i32 / 1000, 0],
        )?;
        let idle = scene.elapsed_ms.saturating_sub(self.moved);
        let hidden = if let Some(start) = self.reveal
            && scene.elapsed_ms.saturating_sub(start) < 1000
        {
            1000 - scene.elapsed_ms.saturating_sub(start)
        } else {
            idle.saturating_sub(3000).min(1000)
        };
        let y = 446 + (hidden * 34 / 1000) as i32;
        for (name, dx, dy) in [
            ("comic-control", 0, 0),
            ("comic-back", 26, 5),
            ("comic-next", 92, 5),
            ("comic-skip", 155, 4),
        ] {
            scene.set_position(scene.find(name)?, [192 + dx, y + dy])?;
        }
        Ok(())
    }
}
