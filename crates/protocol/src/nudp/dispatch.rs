//! 93FD00 的收件范围与 BDF010 的本机链。回调可在处理当前节点时继续投递。
use super::PeerMessage;
use std::collections::VecDeque;
impl PeerMessage {
    /// 首字节 0 为指定席，1 排除自己，2 含自己。可靠标志不参与判断。
    pub fn addressed_to_local(&self, local: u8, destination: Option<u8>) -> bool {
        self.kind == 2 || self.kind == 0 && destination == Some(local)
    }
}

/// 本机保存应用消息和所属实例，网络只编码原始正文。
pub struct LocalMessages<T>(VecDeque<T>);
impl<T> Default for LocalMessages<T> {
    /// 新场景不继承旧房间的链表。
    fn default() -> Self {
        Self(VecDeque::new())
    }
}
impl<T> LocalMessages<T> {
    /// BDF3F8…BDF424，不论当前是否正在收件，均按提交顺序追加在尾部。
    pub fn post(&mut self, value: T) {
        self.0.push_back(value);
    }

    /// BDF02E…BDF03B 打开本机阶段时仅读一次初始长度。之后的网络回调不能重开本轮。
    pub fn dispatch<E>(
        &mut self,
        mut handle: impl FnMut(T, &mut Self) -> Result<(), E>,
    ) -> Result<(), E> {
        let limit = self.0.len().saturating_add(2);
        for _ in 0..limit {
            let Some(value) = self.0.pop_front() else {
                break;
            };
            handle(value, self)?;
        }
        Ok(())
    }

    /// +38 尚未派发的节点数。
    pub fn pending(&self) -> usize {
        self.0.len()
    }
}

#[cfg(test)]
#[path = "dispatch_test.rs"]
mod tests;
