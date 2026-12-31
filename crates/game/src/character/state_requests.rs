//! 原公共角色/活动对象的状态请求生命周期，职业状态入口由职业模块实现。
use super::state::CharacterState;
use crate::combat::target_kind::ObjectFlags;
use anyhow::Result;
#[cfg(feature = "probe")]
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "probe", derive(Serialize, Deserialize))]
pub struct StateRequest {
    pub state: CharacterState,
    pub arguments: Vec<i32>,
    pub priority: i32,
    pub sent: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "probe", derive(Serialize, Deserialize))]
pub struct StateRequestQueue {
    pub enabled: bool,
    pub object_flags: u32,
    pub pending: Option<StateRequest>,
}
#[allow(non_snake_case)]
impl StateRequestQueue {
    /// 对应原 0x4FC320 的允许请求标记和空待发送状态；对象类型标记沿用原位掩码。
    pub fn new(object_flags: u32) -> Self {
        Self {
            enabled: true,
            object_flags,
            pending: None,
        }
    }
    /// 原 0x4FC5B0：控制端或强制请求才可入队，同优先级以后一次覆盖；0x211 类型待死亡不可覆盖。
    pub fn addSetStatePacket(
        &mut self,
        state: CharacterState,
        arguments: Vec<i32>,
        priority: i32,
        controlling: bool,
        force: bool,
    ) -> bool {
        if !self.enabled || (!controlling && !force) {
            return false;
        }
        if let Some(previous) = &self.pending
            && ((ObjectFlags(self.object_flags).isObjectType(ObjectFlags::MONSTER) && previous.state == CharacterState::Dead)
                || previous.priority > priority)
        {
            return false;
        }
        self.pending = Some(StateRequest {
            state,
            arguments,
            priority,
            sent: false,
        });
        true
    }
    /// A134 +484 是待确认状态。发出后仍保留到同号回包，不能用 unsent 或当前动作代替。
    pub fn getSendState(&self) -> Option<CharacterState> {
        self.pending.as_ref().map(|request| request.state)
    }

    /// A133 +480 仅控制新请求入队。禁用后保留正在等待提交或确认的状态。
    pub fn setEnableChangeState(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// A110 4FD040 提交成功才置 +481。返回本次请求供本机按原顺序接收，失败留给下次重试。
    pub(crate) fn flushSetStatePacket(
        &mut self,
        submit: impl FnOnce(&StateRequest) -> Result<()>,
    ) -> Result<Option<StateRequest>> {
        let Some(request) = self.unsent().cloned() else {
            return Ok(None);
        };
        submit(&request)?;
        self.mark_sent();
        Ok(Some(request))
    }

    /// 原 0x4FD040：每个未更新请求只发送一次，待原回包应用后再确认；发送不提前执行状态入口。
    pub fn unsent(&self) -> Option<&StateRequest> {
        self.pending.as_ref().filter(|v| !v.sent)
    }
    /// 报文已提交传输队列后设置发送标记，不能在编码或提交失败时提前设置。
    pub fn mark_sent(&mut self) {
        if let Some(pending) = &mut self.pending {
            pending.sent = true;
        }
    }
    /// 原 0x942550 case 5：应用的状态与待发送状态相同才清空请求。
    pub fn acknowledge(&mut self, state: CharacterState) {
        if self.getSendState() == Some(state) {
            self.pending = None;
        }
    }
    /// 原 0x43E470：离图、重置或销毁时解除待处理状态。
    pub fn clear(&mut self) {
        self.pending = None;
    }
}

#[cfg(test)]
#[path = "state_requests_test.rs"]
mod members_test;
