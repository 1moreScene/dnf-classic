//! 45E880 识别装备粒子表，4EA844 构造动作帧记录，4E4AE0 仅在首次命中时发射。
use super::{
    action_entry::ActionMotion, motion_player::BodyMotion, movement::MovementDirection,
    runtime::CharacterRuntime,
};
use crate::{
    character::runtime_resources::ActionOutput,
    particle_scene::{GraphicSource, ParticleScene},
};
use anyhow::{Result, ensure};
use dnf_pvf::{
    Archive,
    equipment::{Avatar, ExpandAnimation},
};
use std::sync::Arc;

#[derive(Default)]
pub struct AvatarEffect {
    attack: Option<AttackParticle>,
    original_wav: Option<Vec<String>>,
}
struct AttackParticle {
    path: String,
    source: Arc<GraphicSource>,
    entries: Vec<(BodyMotion, usize, [i32; 3])>,
    last: Option<usize>,
}

/// 4B12F0 的显示优先级与实际装备种类分离。只覆盖声音资源，不改变职业攻击判定。
fn sounds(expand: &ExpandAnimation, normal: &[String]) -> Vec<String> {
    if !expand.custom_wav.is_empty() {
        expand.custom_wav.clone()
    } else {
        normal.to_vec()
    }
}

impl AvatarEffect {
    /// 更换武器或外观前先解除声音覆盖，避免旧武器声表被写回新武器。
    pub(crate) fn restore_sound(&mut self, runtime: &mut CharacterRuntime) {
        if let Some(original) = self.original_wav.take() {
            runtime.resources.weapon_wav = original;
        }
    }
    /// 安装或释放展开动画附带的音效和粒子，重复详情保留正在播放的帧锁。
    pub fn install(
        &mut self,
        archive: &Archive,
        runtime: &mut CharacterRuntime,
        avatar: Option<&Avatar>,
        document: &dnf_pvf::character::Document,
    ) -> Result<()> {
        self.restore_sound(runtime);
        let wav = &mut runtime.resources.weapon_wav;
        if let Some(expand) = avatar.and_then(|a| a.expand_ani.as_ref()) {
            let mut normal = Vec::new();
            if let Some(sub) = expand.sub_type
                && let Some(table) = document.weapon_wav.get(usize::try_from(sub)?)
            {
                for text in table {
                    if let dnf_pvf::character::TextValue::Literal { text } = text {
                        normal.push(text.clone());
                    }
                }
            }
            let next = sounds(expand, if normal.is_empty() { wav } else { &normal });
            self.original_wav = Some(std::mem::replace(wav, next));
        }
        let Some(a) =
            avatar.filter(|a| a.int_data.first() == Some(&654321) && !a.string_data.is_empty())
        else {
            self.attack = None;
            return Ok(());
        };
        let path = dnf_pvf::normalize_path(&format!("character/{}", a.string_data[0]));
        let n = usize::try_from(
            *a.int_data
                .get(1)
                .ok_or_else(|| anyhow::anyhow!("missing attack count"))?,
        )?;
        ensure!(
            a.int_data.len() == 2 + 4 * (n + 2),
            "invalid particle frame list"
        );
        let mut entries = Vec::new();
        for (i, row) in a.int_data[2..].chunks_exact(4).enumerate() {
            let (action, index) = if i < n {
                (ActionMotion::NormalAttack, i)
            } else if i == n {
                (ActionMotion::DashAttack, 0)
            } else {
                (ActionMotion::JumpAttack, 0)
            };
            entries.push((
                BodyMotion { action, index },
                usize::try_from(row[0])?,
                [row[1], row[2], row[3]],
            ));
        }
        if self
            .attack
            .as_ref()
            .is_some_and(|p| p.path == path && p.entries == entries)
        {
            return Ok(());
        }
        // 原包缺失的 PTL 不替换为同目录其它职业的粒子。
        self.attack = if archive.find(&path).is_ok() {
            Some(AttackParticle {
                source: GraphicSource::load(archive, &path)?,
                path,
                entries,
                last: None,
            })
        } else {
            None
        };
        Ok(())
    }
    /// 4EBCBE 翻转横向偏移。角色坐标替代编辑器的 creation pos，粒子继续使用公共寿命时钟。
    pub fn advance(
        &mut self,
        runtime: &mut CharacterRuntime,
        scene: &mut ParticleScene,
    ) -> Result<()> {
        let Some(p) = &mut self.attack else {
            return Ok(());
        };
        let matched = runtime.resources.current_motion().and_then(|(key, ani)| {
            p.entries
                .iter()
                .position(|(m, f, _)| *m == key && Some(*f) == ani.frame)
        });
        if p.last == matched {
            return Ok(());
        }
        p.last = matched;
        if let Some(index) = matched {
            let pos = runtime.position();
            let right = runtime.resources.facing == MovementDirection::Right;
            let mut offset = p.entries[index].2;
            if !right {
                offset[0] = -offset[0];
            }
            let point = std::array::from_fn(|k| pos[k] + offset[k]);
            if let Some(sound) = scene.emit_at(&p.source, point, right, runtime.resources.now_ms)? {
                runtime
                    .resources
                    .outputs
                    .push(ActionOutput::SoundResource(sound));
            }
        }
        Ok(())
    }
}
