//! B48AA0/B48940 的延时回调队列；回调内容、对象登记和通知派发由所属对象持有。

pub(crate) struct TimedEvents<T> {
    pending: Vec<(i32,i32,T)>,
}

impl<T> Default for TimedEvents<T> {
    /// 空事件表不要求具体通知值提供虚假的默认命令。
    fn default()->Self {Self {pending:Vec::new()}}
}

impl<T> TimedEvents<T> {
    /// B48AA0 保留入队时间和原持续值；相同命令不会覆盖更早的独立回调。
    pub(crate) fn schedule(&mut self,now:i32,duration:i32,event:T) {
        self.pending.push((now,duration,event));
    }

    /// B48940 按入队次序交付已达到持续值的项，并原序保留其余项；零与负值也走原有比较。
    pub(crate) fn drain_ready(&mut self,now:i32)->Vec<T> {
        self.pending.extract_if(..,|(start,duration,_)|now.wrapping_sub(*start)>=*duration)
            .map(|(_,_,event)|event).collect()
    }

    /// 对象和房间生命周期撤销尚未投递的记录，调用者决定是否需要先派发清理回调。
    pub(crate) fn drain_all(&mut self)->impl Iterator<Item=T> {
        self.pending.drain(..).map(|(_,_,event)|event)
    }
}

#[cfg(test)]
#[path = "object_events_test.rs"]
mod tests;
