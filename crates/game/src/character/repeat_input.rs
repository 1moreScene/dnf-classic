//! 6FB650、6FB680、4E4970。连按按角色 +20 时钟记录最近一秒，不依赖主体状态时钟。
use std::collections::VecDeque;

#[derive(Default)]
pub(crate) struct RepeatInput {
    events:VecDeque<i32>,
    started:i32,
}
impl RepeatInput {
    /// 6FB680 清空同一队列并记下本次动作起点，后续阶段重入不能重置该值。
    pub fn reset(&mut self,now:i32) {self.events.clear();self.started=now;}
    /// 6FB650 每次实际攻击按下或技能再次匹配各追加一个当前时刻，不把持续按住视作连按。
    pub fn press(&mut self,now:i32) {self.events.push_back(now);}
    /// 4E4970 仅移除严格早于 now-1000 的记录；不足一秒时按已过去时间换算每秒次数。
    pub fn rate(&mut self,now:i32)->f64 {
        let before=now.wrapping_sub(1000);
        while self.events.front().is_some_and(|time|*time<before) {self.events.pop_front();}
        let elapsed=now.wrapping_sub(self.started);
        if elapsed<1000 {self.events.len() as f64*1000./f64::from(elapsed)}else{self.events.len() as f64}
    }
    /// 原各 caller 先乘其声明倍率再经 C5C294 截断；零时间的无效浮点保持原零值。
    pub fn integer(&mut self,now:i32,scale:f64)->i32 {crate::numeric::truncate_i32(self.rate(now)*scale)}
}
