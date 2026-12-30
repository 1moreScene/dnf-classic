//! A173A0 → A76F90。首播截获 107 号窗，播毕或跳过后在该窗下层保留重播。
use super::{Assets, EventKind, Font, GameUi, Quest, Scene, UiEvent, layout};
use crate::{assets::checked, video::Video};
use anyhow::{Context, Result};
use dnf_pvf::ui::{Control, Parameters, parameters::Button};

const PANEL: &str = "interface/classchangevideo.img";
const FRAME: &str = "quest-video:frame";
const REPLAY: &str = "quest-video:replay";
const SKIP: &str = "quest-video:skip";

#[derive(Clone, Debug)]
pub(in crate::game_ui) struct ClassChangeVideo {
    movie: Video,
    path: String,
    title: i32,
    start: Option<u64>,
    first: bool,
}

impl ClassChangeVideo {
    /// A77007 在职业替换之前计算文件号，A77012 才把女枪手标题换为男枪手。
    fn open(assets: &Assets, job: u8, grow: i32, now: u64) -> Result<Self> {
        anyhow::ensure!((0..4).contains(&grow), "转职视频编号越界");
        let index = i32::from(job) * 4 + grow;
        let title = if job == 5 { 2 * 4 + grow } else { index };
        let path = format!("Video/ClassChange{index}.avi");
        let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(
            assets.root.join("class-change-videos.json"),
        )?)?;
        let entry = manifest["files"]
            .as_array()
            .and_then(|rows| rows.iter().find(|r| r["path"] == path))
            .context("转职视频未登记")?;
        let movie = Video::open(checked(&assets.root, entry, "path")?)?;
        Ok(Self {
            movie,
            path,
            title,
            start: Some(now),
            first: true,
        })
    }

    /// A7678C 先画 129 号遮罩，随后原尺寸视频、边框、职业标题和首播操作提示。
    pub(in crate::game_ui) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        scene.begin_modal();
        let view = scene.screen_view();
        let shade = layout::image(
            scene,
            assets,
            "quest-video:shade",
            layout::COMMON,
            129,
            [view.left, 0],
        )?;
        let width = assets.sprite(layout::COMMON, 129)?.canvas[0];
        scene.set_image_scale(shade, [0; 2], [view.width as f32 / width as f32, 1.])?;
        // 原图中间有透明放映区。宽屏只从边缘向外延展底纹，20:9 也不会露出第二个边框。
        let [panel_width, panel_height] = assets.sprite(PANEL, 0)?.canvas;
        if view.width > panel_width {
            let scale = -(view.width as f32) / panel_width as f32;
            // 0 帧最左一列是亮边。从下一列接缝，避免宽屏延展时把亮边复制到画面内部。
            for (name, edge) in [("quest-video:left", 1), ("quest-video:right", panel_width)] {
                let side = layout::image(scene, assets, name, PANEL, 0, [0, 0])?;
                scene.set_image_scale(side, [edge, 0], [scale, 1.])?;
            }
        }
        if self.start.is_some() {
            // A7706C、A7BB81 登记三号。停止时重建场景，恢复原地图的声音集合。
            scene.audio.select_bgm(3, Some("M_JOB_GUIDE"));
            let id = layout::image(scene, assets, FRAME, &self.path, 0, [200, 137])?;
            scene.set_size(id, self.movie.sprite().canvas)?;
            scene.video_frame = Some((id, self.movie.sprite().clone()));
        }
        let panel = layout::image(scene, assets, "quest-video:panel", PANEL, 0, [0, 0])?;
        if view.width > panel_width {
            scene.set_image_clip(panel, Some([1, 0, panel_width - 1, panel_height]))?;
        }
        layout::image(
            scene,
            assets,
            "quest-video:title",
            "interface/questreward.img",
            self.title,
            [215, 66],
        )?;
        if self.first {
            let hint = assets.strings.getStr(46026)?.to_owned();
            layout::text(
                scene,
                assets,
                font,
                "quest-video:hint",
                &hint,
                [210, 290, view.width, 0],
                [255; 4],
            )?;
            // 触屏没有物理右键。透明按区只在首播时把单击转交同一跳过分支。
            if scene.touch_controls {
                let hit = scene.add_control(
                    Control::new(
                        SKIP,
                        [view.left, 0],
                        Parameters::Button(Button {
                            path: PANEL.into(),
                            frames: [-1; 4],
                        }),
                    )?,
                    assets,
                )?;
                scene.set_size(hit, [view.width, crate::town::mobile::HEIGHT])?;
                scene.set_button_audio(hit, "", None)?;
            }
        }
        Ok(())
    }

    /// A778AD、A7BB4A 只在停止时显示三态重播控件，命中与对白共用模态范围。
    pub(in crate::game_ui) fn replay_button(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
    ) -> Result<()> {
        if self.start.is_none() {
            scene.add_control(
                Control::new(
                    REPLAY,
                    [289, 163],
                    Parameters::Button(Button {
                        path: PANEL.into(),
                        frames: [1, 2, 3, -1],
                    }),
                )?,
                assets,
            )?;
        }
        Ok(())
    }
}

impl GameUi {
    /// 5522E0 先排除活动，再看任务分类。A1747E 对正在交付、剩余量为零的任务不播。
    pub(super) fn prepare_class_change_video(&mut self, assets: &Assets, id: u16, now: u64) {
        self.quest.video = None;
        let Some(Quest { definition: q, .. }) = self.quest.table.get(&id) else {
            return;
        };
        let Some(grow) = q.grow_number.filter(|&n| n != -1) else {
            return;
        };
        if q.event == Some(true)
            || q.job_change != Some(1)
            || self.quest.active.get(&id) == Some(&0)
        {
            return;
        }
        let Some(actor) = &self.data.current else {
            return;
        };
        match ClassChangeVideo::open(assets, actor.job, grow, now) {
            Ok(movie) => self.quest.video = Some(movie),
            Err(error) => self.class_change_video_error(error, now),
        }
    }

    /// A77091 的 43 号通知只报告播放失败，原委托对白仍可继续。
    fn class_change_video_error(&mut self, error: anyhow::Error, now: u64) {
        eprintln!("转职视频播放失败 {error:#}");
        self.finish_class_change_video(now);
        self.quest.video = None;
        self.quest.notice = Some(46025);
    }

    /// 首播期间 107 尚不显示，不允许底层对白计时、翻页或提交。
    pub(in crate::game_ui) fn previewing_class(&self) -> bool {
        self.quest.video.as_ref().is_some_and(|v| v.first)
    }

    /// A7BA63、A7BAE8 首播结束只唤起一次原对白。重播结束不重置对白正文。
    fn finish_class_change_video(&mut self, now: u64) {
        if let Some(video) = &mut self.quest.video {
            video.start = None;
            if video.first {
                video.first = false;
                self.dialog_clock = now;
                if let Some(dialog) = &mut self.npc_dialog {
                    dialog.opened_ms = now;
                }
            }
        }
    }

    /// 普通播放只替换当前图像。播放状态发生变化时才要求重建控件和命中范围。
    pub(crate) fn tick_class_change_video(&mut self, scene: &mut Scene) -> bool {
        let Some(video) = &mut self.quest.video else {
            return false;
        };
        let Some(start) = video.start else {
            return false;
        };
        let now = scene.elapsed_ms;
        match video.movie.seek(now.saturating_sub(start)) {
            Ok(true) => {
                if let Some((_, sprite)) = &mut scene.video_frame {
                    *sprite = video.movie.sprite().clone();
                }
                return false;
            }
            Ok(false) => self.finish_class_change_video(now),
            Err(error) => self.class_change_video_error(error, now),
        }
        true
    }

    /// 12907DA 为右键按住位，仅在首播时跳过。重播按钮不会再次进入接取分支。
    pub(in crate::game_ui) fn class_change_video_events(
        &mut self,
        events: &[UiEvent],
        scene: &Scene,
    ) -> Option<bool> {
        let video = self.quest.video.as_mut()?;
        let now = scene.elapsed_ms;
        if video.first {
            let skip = events.iter().any(|e| {
                matches!(
                    (e.name.as_str(), &e.kind),
                    (FRAME, EventKind::RightClicked) | (SKIP, EventKind::Clicked)
                )
            });
            if skip {
                self.finish_class_change_video(now);
            }
            return Some(skip);
        }
        if video.start.is_none()
            && events
                .iter()
                .any(|e| e.name == REPLAY && matches!(e.kind, EventKind::Clicked))
        {
            video.start = Some(now);
            if let Err(error) = video.movie.seek(0) {
                self.class_change_video_error(error, now);
            }
            return Some(true);
        }
        None
    }
}

/// 从真实可接表进入每个首任务，校对未交付、交付、觉醒与触屏跳过分支。
#[test]
fn class_change_video_quests() -> Result<()> {
    use crate::{canvas::Canvas, game_ui::WindowKind};
    use dnf_protocol::player::CurrentCharacterInfo;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    assets.equipment()?;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = GameUi::default();
    ui.install_quest_offers(&assets)?;
    let mut paths = std::collections::BTreeSet::new();
    for job in 0..6 {
        ui.data.current = Some(CurrentCharacterInfo {
            actor_id: 1,
            job,
            growth: 0,
            level: 18,
            expert_job: 0,
            expert_experience: 0,
        });
        let offers = ui
            .quest
            .table
            .values()
            .filter(|q| q.definition.job_change == Some(1) && ui.quest_eligible(q))
            .map(|q| q.id)
            .collect::<Vec<_>>();
        for id in offers {
            ui.open_quest_message(&assets, id, 0, false)?;
            let video = ui.quest.video.as_ref().context("首任务缺少视频")?;
            let grow = ui.quest.table[&id].definition.grow_number.unwrap();
            let index = 4 * i32::from(job) + grow;
            assert_eq!(video.title, if job == 5 { 8 + grow } else { index });
            assert_eq!(video.path, format!("Video/ClassChange{index}.avi"));
            assert!(paths.insert(video.path.clone()));
            ui.key("Enter")?;
            assert!(ui.previewing_class() && !ui.npc_dialog.as_ref().unwrap().complete);
            if id == 5101 {
                use crate::town::mobile;
                mobile::configure(20, 9);
                let mut canvas = Canvas::mobile()?;
                let mut scene = Scene::from_document(
                    "town",
                    dnf_pvf::ui::Document {
                        encoding: "utf-8-bom",
                        controls: vec![],
                    },
                    &mut assets,
                )?;
                scene.enable_wide_preview();
                scene.touch_controls = true;
                let handle = ui.manager.find(WindowKind::Popup(107)).unwrap();
                ui.build_dialog_window(
                    &mut scene,
                    &mut assets,
                    &mut font,
                    ui.manager.window(handle)?,
                )?;
                scene.render(&mut assets, &mut font, &mut canvas)?;
                if let Some(dir) = std::env::var_os("DNF_WINDOW_FRAMES") {
                    std::fs::create_dir_all(&dir)?;
                    canvas.save(&std::path::Path::new(&dir).join("video-touch.png"))?;
                }
                // 左右两侧均有原底纹，且最左侧触摸可跳过，不落到城镇。
                for x in [0, canvas.width - 1] {
                    let mut rows = canvas.pixels.chunks_exact(canvas.width);
                    assert!(rows.any(|line| line[x] != canvas.pixels[x]));
                }
                scene.pointer_move(Some([scene.screen_view().left + 1, 180]), &mut font)?;
                scene.mouse(true, &mut font)?;
                scene.mouse(false, &mut font)?;
                assert!(ui.events(&scene.drain_events(), &scene, &assets)?);
                assert!(!ui.previewing_class());
                assert!(!ui.npc_dialog.as_ref().unwrap().complete);
                mobile::configure_desktop();
            }
            ui.key("Escape")?;
            assert!(ui.quest.video.is_none() && ui.npc_dialog.is_none());
            // 再从导师的实际委托列表进入，跳过后逐段读完并确认，直到产生接取命令。
            let table = ui.quest.table.clone();
            let mut mentor = GameUi::default();
            mentor.quest.table = table.clone();
            mentor.data.current.clone_from(&ui.data.current);
            super::audit::dialog(&mut mentor, &mut assets, &mut font, &table[&id], false)?;
            assert!(mentor.quest.active.contains_key(&id) && mentor.quest.video.is_none());
            ui.quest.active.insert(id, 0);
            ui.prepare_class_change_video(&assets, id, 0);
            assert!(ui.quest.video.is_none());
            ui.quest.active.remove(&id);
        }
    }
    assert_eq!(paths.len(), 23);
    for id in [805, 806, 971, 1059] {
        ui.prepare_class_change_video(&assets, id, 0);
        assert!(ui.quest.video.is_none());
    }
    // 指向不包含清单的测试目录，不修改工作区的任何素材。
    assets.root = root.join("Video");
    ui.data.current.as_mut().unwrap().job = 0;
    ui.open_quest_message(&assets, 804, 0, false)?;
    assert!(ui.quest.video.is_none() && ui.npc_dialog.is_some());
    assert_eq!(ui.quest.notice, Some(46025));
    Ok(())
}
