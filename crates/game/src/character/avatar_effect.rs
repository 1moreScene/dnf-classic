//! 45E880 识别装备粒子表，4EA844 构造动作帧记录，4E4AE0 仅在首次命中时发射。
use crate::global::animation::GetAnimationFrameIndex;
use crate::global::object::GetDirection;
use super::{
    action_entry::ActionMotion, motion_player::BodyMotion, movement::MovementDirection,
    runtime::CharacterRuntime,
};
use crate::{
    character::runtime_resources::ActionOutput,
    particle_scene::{GraphicSource, ParticleScene},
};
use anyhow::{Result, ensure};
use dnf_pvf::{Archive, equipment::Avatar};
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

/// 4E3F0B 和 4E4026 都按本次请求的槽位查表，缺项和空串分别回退到对应的 CHR 声音。
fn sounds(custom: &[String], normal: &[String]) -> Vec<String> {
    let mut result = normal.to_vec();
    if custom.len() > result.len() {
        result.resize(custom.len(), String::new());
    }
    for (slot, override_name) in result.iter_mut().zip(custom) {
        if !override_name.is_empty() {
            slot.clone_from(override_name);
        }
    }
    result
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
        self.install_with_weapon(archive, runtime, avatar, document, &[])
    }
    /// 4E3E92 根据显示优先级选择展开或实际武器。每次先还原职业表，防止同类型换装串音。
    pub fn install_with_weapon(
        &mut self,
        archive: &Archive,
        runtime: &mut CharacterRuntime,
        avatar: Option<&Avatar>,
        document: &dnf_pvf::character::Document,
        weapon_wav: &[String],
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
            let next = sounds(
                &expand.custom_wav,
                if normal.is_empty() { wav } else { &normal },
            );
            self.original_wav = Some(std::mem::replace(wav, next));
        } else if !weapon_wav.is_empty() {
            let next = sounds(weapon_wav, wav);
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
                source: crate::global::particle::CreateParticleCreater(archive, &path)?,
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
                .position(|(m, f, _)| *m == key && Some(*f) == GetAnimationFrameIndex(ani))
        });
        if p.last == matched {
            return Ok(());
        }
        p.last = matched;
        if let Some(index) = matched {
            let pos = runtime.position();
            let right = GetDirection(&runtime.resources) == MovementDirection::Right;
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
