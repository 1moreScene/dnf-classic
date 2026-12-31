//! 角色动作独占的临时附层与预载层共用绘制、时钟和声音。只有临时层可以原位复用。
use super::{CharacterState, EffectAnimation, PlayerEffects};

/// 按追加顺序保存临时槽。动画自然结束时仍保留归属，换状态时才将该槽交还。
pub(super) struct Slot {
    index: usize,
    owner: Option<CharacterState>,
}

impl PlayerEffects {
    /// 4BBD80 装入新动作实例。优先重用空出的临时槽，保留同次挂接的先后顺序。
    pub(in crate::jobs) fn push_state_layer(&mut self, owner: CharacterState, layer: EffectAnimation) {
        if let Some(slot) = self.state_layers.iter_mut().find(|s| s.owner.is_none()) {
            self.animations[slot.index] = layer;
            slot.owner = Some(owner);
        } else {
            self.state_layers.push(Slot {
                index: self.animations.len(),
                owner: Some(owner),
            });
            self.animations.push(layer);
        }
    }

    /// 只释放指定动作的实例。末尾连续的空槽可以弹出，中间的空槽留给下次动作，避免挪动后续技能的缓存区间。
    pub(in crate::jobs) fn remove_state_layers(&mut self, owner: CharacterState) {
        for slot in &mut self.state_layers {
            if slot.owner == Some(owner) {
                let layer = &mut self.animations[slot.index];
                layer.removeLayerAnimation();
                layer.path.clear();
                slot.owner = None;
            }
        }
        while self.state_layers.last().is_some_and(|slot| {
            slot.owner.is_none() && slot.index + 1 == self.animations.len()
        }) {
            self.state_layers.pop();
            self.animations.pop();
        }
    }
}
