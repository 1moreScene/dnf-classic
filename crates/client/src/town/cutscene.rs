//! 城镇入场由原区域类型、城镇编号和本次城镇会话的完成标志共同决定。
use super::{TownScene, VIEW_WIDTH};
use crate::{assets::Assets, layout, scene::Scene};
use anyhow::Result;
use dnf_pvf::{
    town::{Town, resolve},
    ui::{Control, Document, Parameters},
};
use serde::Serialize;

// B1EE17、B1EF34、B1EEFE 与 4932BC。首段的插值结果被 B1EF0F 丢弃。
const FADE_MS: u64 = 300;
const PICTURE_MS: u64 = FADE_MS + 1500 + FADE_MS;
const TITLE_MS: u64 = 3000;
// BC5D25…BC5D4A 的 D3DCMP_GREATER 和 ALPHAREF，过场边缘与来源截图逐像素核对。
const ALPHA_REF: u8 = 3;

#[derive(Clone, Serialize)]
pub(super) struct TownCutscene {
    image: Option<(String, i32)>,
    title: Option<String>,
    elapsed_ms: u64,
    #[serde(skip)]
    previous_maps_ms: u64,
}

impl TownCutscene {
    /// B214E7…B21532 普通城镇分支。初次安装没有来源区域，同城过门不重启已有标题。
    pub(super) fn on_entry(
        previous: Option<&TownScene>,
        town_id: u8,
        gate: bool,
        path: &str,
        town: &Town,
    ) -> Result<Option<Self>> {
        let Some(old) = previous else {
            return Ok(None);
        };
        let first_exit = !old.entered_town && old.private && !gate;
        if old.entry.town == town_id && !first_exit {
            return Ok(old.cutscene.as_ref().map(|cut| Self {
                previous_maps_ms: cut.elapsed_ms,
                ..cut.clone()
            }));
        }
        let image = town
            .cutscene_image
            .clone()
            .filter(|(name, _)| !name.is_empty());
        let title = town
            .entering_title
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|name| resolve(path, name))
            .transpose()?;
        Ok(Some(Self {
            image,
            title,
            elapsed_ms: 0,
            previous_maps_ms: 0,
        }))
    }

    /// B1EDDE、49346E 均按逻辑屏幕中心绘制，实际偏移由 ANI 和 IMG 给出。
    fn add_title(&self, scene: &mut Scene, assets: &mut Assets) -> Result<()> {
        if let Some(path) = &self.title {
            let id = scene.add_control(
                Control::new(
                    "town-entering-title",
                    [VIEW_WIDTH / 2, 240],
                    Parameters::Animation { path: path.clone() },
                )?,
                assets,
            )?;
            scene.states[id.index()].alpha_ref = ALPHA_REF;
            if self.elapsed_ms >= PICTURE_MS {
                scene.screen_fade_before = Some(id);
            }
        }
        Ok(())
    }
}

impl TownScene {
    /// B1F17B 过场播放期间仅绘制插图、版本标识和标题，不绘制普通窗口树。
    pub fn showing_cutscene(&self) -> bool {
        self.cutscene
            .as_ref()
            .is_some_and(|cut| cut.elapsed_ms < PICTURE_MS)
    }

    /// B1EC90 使用 TWN 指定的帧和 nowloading 第 18 帧。无插图时保留黑底与版本标识。
    pub fn cutscene_scene(&self, assets: &mut Assets) -> Result<Option<Scene>> {
        let Some(cut) = self.cutscene.as_ref().filter(|c| c.elapsed_ms < PICTURE_MS) else {
            return Ok(None);
        };
        let mut scene = Scene::from_document(
            &self.map_path,
            Document {
                encoding: "utf-8-bom",
                controls: Vec::new(),
            },
            assets,
        )?;
        scene.fullscreen_cutscene = true;
        scene.audio.map.path.clone_from(&self.map_path);
        scene.audio.stage.clone_from(&self.map.sounds);
        scene.audio.listener = self.player.position()[0];
        if let Some((path, frame)) = &cut.image {
            let id = layout::image(&mut scene, assets, "town-cutscene", path, *frame, [0, 0])?;
            scene.states[id.index()].alpha_ref = ALPHA_REF;
        }
        let id = layout::image(
            &mut scene,
            assets,
            "town-loading",
            "sprite/nowloading.img",
            18,
            [0, 0],
        )?;
        scene.states[id.index()].alpha_ref = ALPHA_REF;
        cut.add_title(&mut scene, assets)?;
        self.update_cutscene(&mut scene)?;
        Ok(Some(scene))
    }

    /// 54F093 在场景之后、窗口之前绘制第二次标题。窗口重排只重建控件，不重启过场。
    pub(crate) fn install_entering_title(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
    ) -> Result<()> {
        if let Some(cut) = &self.cutscene {
            cut.add_title(scene, assets)?;
        }
        Ok(())
    }

    /// 同城换图时只累计前图时间。重复处理同一帧不推进时钟，跨阶段时请求重建场景。
    pub fn advance_cutscene(&mut self, now: u64) -> bool {
        let Some(cut) = &mut self.cutscene else {
            return false;
        };
        let was_picture = cut.elapsed_ms < PICTURE_MS;
        cut.elapsed_ms = cut.previous_maps_ms.saturating_add(now);
        let elapsed = cut.elapsed_ms;
        if elapsed < PICTURE_MS {
            return false;
        }
        self.entered_town = true;
        let ended = elapsed >= PICTURE_MS + TITLE_MS || cut.title.is_none();
        if ended {
            self.cutscene = None;
        }
        ended || was_picture
    }

    /// B1EE01 末段将原图调制为黑色。493280 以独立时钟控制街景遮罩和标题透明度。
    pub(crate) fn update_cutscene(&self, scene: &mut Scene) -> Result<()> {
        let Some(cut) = &self.cutscene else {
            return Ok(());
        };
        if cut.elapsed_ms < PICTURE_MS {
            if cut.image.is_some() {
                let fade = cut.elapsed_ms.saturating_sub(PICTURE_MS - FADE_MS);
                scene.screen_fade = (fade * 255 / FADE_MS) as u8;
            }
        } else {
            let time = cut.elapsed_ms - PICTURE_MS;
            scene.screen_fade = ((TITLE_MS - time) * 255 / TITLE_MS) as u8;
            let visible = time
                .saturating_sub(FADE_MS)
                .min(TITLE_MS - time)
                .min(FADE_MS);
            scene.set_alpha(
                scene.find("town-entering-title")?,
                (visible * 255 / FADE_MS) as u8,
            )?;
        }
        Ok(())
    }
}
