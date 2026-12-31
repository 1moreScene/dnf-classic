//! 异常有效性、尝试、控制端请求与解除。接收端不重复投骰或发送。
use crate::{
    attack::AttackActiveStatus,
    character::{
        active_status::{ActiveStatus, ActiveStatusSource},
        runtime::CharacterRuntime,
    },
};
use anyhow::Result;

/// A1025 判断指定异常状态当前是否在角色身上生效。
pub fn IsValidActiveStatus(actor: &CharacterRuntime, kind: ActiveStatus) -> bool {
    actor.has_active_status(kind)
}

/// A1207 在控制端尝试施加异常状态，返回状态是否改变。概率判定通过后会直接申请并安排同步，无需再发包。
pub fn IsSetActiveStatus(
    actor: &mut CharacterRuntime,
    slot: &AttackActiveStatus,
    source: ActiveStatusSource,
) -> Result<bool> {
    actor.try_active_status(slot, source)
}

/// A1208 在控制端跳过概率判定，直接请求施加或解除异常状态。返回值表示本地状态是否改变，即使未改变也可能发出通知。
pub fn sendSetActiveStatusPacket(
    actor: &mut CharacterRuntime,
    slot: &AttackActiveStatus,
    source: ActiveStatusSource,
) -> Result<bool> {
    actor.request_active_status(slot, source)
}

/// A1216 解除角色的指定异常状态，返回状态是否改变。`notify` 为真时由控制端同步解除，否则仅在本地清理。
pub fn ReleaseActiveStatus(
    actor: &mut CharacterRuntime,
    kind: ActiveStatus,
    notify: bool,
) -> Result<bool> {
    actor.remove_active_status(kind, notify)
}

/// A1176 创建一项按固定值或百分比调整角色能力的配置，供附加效果使用。
pub const fn CreateChangeStatus(
    kind: i32,
    percent: bool,
    value: f32,
) -> dnf_pvf::equipment::ChangeStatus {
    dnf_pvf::equipment::ChangeStatus {
        kind,
        percent,
        value,
    }
}
/// A1341 撤销指定来源且变更内容完全匹配的能力调整，匹配时忽略持续时间。
pub fn RemoveChangeStatus(
    appendages: &mut crate::action::appendage::Appendages,
    source: crate::action::Key,
    changes: &[dnf_pvf::equipment::ChangeStatus],
) {
    appendages.remove_changes(source, changes);
}

/// A1032 返回直接施加该异常状态的对象的网络身份。未记录来源时返回 `None`。
pub fn GetAppendageAttacker(
    entry: &crate::character::active_status::StatusInstance,
) -> Option<[u16; 2]> {
    entry.source.identity
}
/// A1195 判断道具是否配置了恢复效果，不检查当前能否使用。
pub fn IsItemRecover(item: &dnf_pvf::equipment::Stackable) -> bool {
    item.recovery.is_some()
}
