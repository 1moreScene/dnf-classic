//! 异常有效性、尝试、控制端请求与解除。接收端不重复投骰或发送。
use crate::{
    attack::AttackActiveStatus,
    character::{
        active_status::{ActiveStatus, ActiveStatusSource},
        runtime::CharacterRuntime,
    },
};
use anyhow::Result;

/// A1025 524270 查询当前有效实例，保留多重叠加槽的原判定。
pub fn IsValidActiveStatus(actor: &CharacterRuntime, kind: ActiveStatus) -> bool {
    actor.has_active_status(kind)
}

/// A1207 4BA9B0 控制端执行等级差、抗性和概率判断，成功才进入请求链。
pub fn IsSetActiveStatus(
    actor: &mut CharacterRuntime,
    slot: &AttackActiveStatus,
    source: ActiveStatusSource,
) -> Result<bool> {
    actor.try_active_status(slot, source)
}

/// A1208 4BF9E0 直接申请，沿用角色对期限、参数和 0Eh 的处理。
pub fn sendSetActiveStatusPacket(
    actor: &mut CharacterRuntime,
    slot: &AttackActiveStatus,
    source: ActiveStatusSource,
) -> Result<bool> {
    actor.request_active_status(slot, source)
}

/// A1216 解除时保留本地清理与需通知控制端的区别。
pub fn ReleaseActiveStatus(
    actor: &mut CharacterRuntime,
    kind: ActiveStatus,
    notify: bool,
) -> Result<bool> {
    actor.remove_active_status(kind, notify)
}

/// A1176 4770B0、5B0160 创建单项能力变更。期限和来源属于持有该项的附加实例。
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
/// A1341 AF0C32 按来源及完整变更内容撤销，期限不参与匹配。
pub fn RemoveChangeStatus(
    appendages: &mut crate::action::appendage::Appendages,
    source: crate::action::Key,
    changes: &[dnf_pvf::equipment::ChangeStatus],
) {
    appendages.remove_changes(source, changes);
}

/// A1032 取附加异常的直接施加者。归属检查由调用处另行选择父来源，不能把受体当成攻击者。
pub fn GetAppendageAttacker(
    entry: &crate::character::active_status::StatusInstance,
) -> Option<[u16; 2]> {
    entry.source.identity
}
/// A1195 只检查已查到的 STK 是否声明恢复资料，冷却、用途和消耗仍在道具流程结算。
pub fn IsItemRecover(item: &dnf_pvf::equipment::Stackable) -> bool {
    item.recovery.is_some()
}
