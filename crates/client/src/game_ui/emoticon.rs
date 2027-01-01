//! 4A72DA 的角色表情实例和普通文字气泡分别计时，发言仅在频道回送时触发。
use crate::{
    appearance::title,
    assets::{Assets, normalize},
    audio::SceneAudio,
    scene::Scene,
};
use anyhow::{Context, Result};
use dnf_game::{
    animation::AnimationClip,
    global::animation::{
        AnimationProc, CreateAnimation, GetAnimationFrameIndex, IsEnd, SetFrameDelayTime,
    },
};
use dnf_protocol::Character;
use dnf_pvf::{
    emoticon::EmoticonTypeTags,
    ui::{Control, Parameters},
};
use std::sync::Arc;

const BALLOON: &str = "common/emoticon/emoballoons.ani";

/// 537D30 持有底图，537FD0 根据本次命中的行另建内容动画，二者不修改共享模板。
pub(super) struct Emoticon {
    background: Arc<AnimationClip>,
    show_background: bool,
    path: String,
    started: Option<u64>,
    age: u64,
    /// 底图停在最后一帧且内容只有一帧时，无需在余下的显示期间逐帧重建场景。
    static_from: Option<u64>,
}

impl Emoticon {
    /// 537EB0 → C5B58A 的首实参是表中词条，次实参是 CHAT 正文，按脚本顺序取首个命中。
    fn find(table: &EmoticonTypeTags, text: &str) -> Option<usize> {
        if text.is_empty() {
            return None;
        }
        table
            .entries
            .iter()
            .position(|row| row.tags.iter().any(|tag| tag.contains(text)))
    }

    /// A62995 → 5382D0 → 5381B0。先确定原表索引，再由发言者的实际穿戴授权有声音的表情。
    pub(super) fn receive(
        target: &mut Option<Self>,
        assets: &mut Assets,
        audio: &mut SceneAudio,
        character: &Character,
        text: &str,
    ) -> Result<()> {
        let Some(item) = title::equipped(character) else {
            return Ok(());
        };
        let catalog = assets.equipment()?;
        let equ = catalog.get(item)?;
        if equ.slot != 10
            || equ.special_ability() != Some(1)
            || equ
                .required_full_set_for_chatting_emoticon()
                .is_some_and(|v| v != 0)
        {
            return Ok(());
        }
        if assets.emoticons.is_none() {
            assets.mount("emoticon-resources.json")?;
            assets.emoticons = Some(EmoticonTypeTags::load(&assets.pvf)?);
        }
        let table = assets.emoticons.as_ref().unwrap();
        let Some(index) = Self::find(table, text) else {
            return Ok(());
        };
        let row = &table.entries[index];
        if equ.chat_emoticon_index() != Some(index as i32) || row.sound.is_empty() {
            return Ok(());
        }
        let path = normalize(&row.animation);
        let show_background = row.parameter != 0;
        let sound = row.sound.clone();
        // 53803B..538063 空路径不建立动画，5382B1 的声音仍然播放。
        if !path.is_empty() {
            let mut background = assets.game_animation(BALLOON)?;
            let frame = Arc::make_mut(&mut background)
                .frames
                .get_mut(3)
                .context("missing EmoBalloonS frame 3")?;
            SetFrameDelayTime(frame, 3000);
            let content = assets.game_animation(&path)?;
            let static_from = (content.frames.len() == 1).then(|| {
                (background.duration_ms() - background.frames.last().unwrap().delay_ms) as u64
            });
            *target = Some(Self {
                background,
                show_background,
                path,
                started: None,
                age: 0,
                static_from,
            });
        }
        audio.play(&sound);
        Ok(())
    }

    /// 537E90 以底图时间轴为准。最后一帧仍在时普通文本可先到期。
    pub(super) fn update(target: &mut Option<Self>, now: u64) -> bool {
        let Some(this) = target else { return false };
        let age = now.saturating_sub(*this.started.get_or_insert(now));
        let changed = this.age != age && this.static_from.is_none_or(|at| this.age < at);
        this.age = age;
        if age >= this.background.duration_ms() as u64 {
            *target = None;
            return true;
        }
        changed
    }

    /// 537CA1..537D19 用未扣文字预留高度的角色头顶作锚点。底图进入 1 帧才重启内容。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        actor: u16,
        head: [i32; 2],
    ) -> Result<()> {
        let mut background = CreateAnimation(self.background.clone(), 0)?;
        AnimationProc(&mut background, self.age as i32)?;
        if IsEnd(&background) {
            return Ok(());
        }
        if self.show_background {
            let id = scene.add_control(
                Control::new(
                    format!("emoticon:{actor}:balloon"),
                    head,
                    Parameters::Animation {
                        path: BALLOON.into(),
                    },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, &background, false, 1.)?;
        }
        if GetAnimationFrameIndex(&background).is_some_and(|v| v >= 1) {
            let mut content = CreateAnimation(
                assets.game_animation(&self.path)?,
                self.background.frames[0].delay_ms,
            )?;
            AnimationProc(&mut content, self.age as i32)?;
            let id = scene.add_control(
                Control::new(
                    format!("emoticon:{actor}:content"),
                    head,
                    Parameters::Animation {
                        path: self.path.clone(),
                    },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, &content, false, 1.)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "emoticon_test.rs"]
mod tests;
