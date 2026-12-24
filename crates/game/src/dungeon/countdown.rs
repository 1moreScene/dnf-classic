//! CNRDCountDown 的A9FDC0/A9FEB0查询门；本模块不生成原版未声明的界面或时间限制。

/// 原对象+58取消位独立于+50显示模式，取消后当前地下城不再给出有效期限。
#[derive(Default)]
pub struct CNRDCountDown {cancelled:bool}

/// 世界及当前地图的实际查询值；字段名为Rust封装，不声称恢复原C++结构符号。
pub struct CountDownContext {
    pub limit:Option<i32>,
    pub special_mode:bool,
    pub extra_limit:Option<i32>,
    pub rules_flag:bool,
    pub explicit_timer:bool,
}
impl CNRDCountDown {
    /// 86EA70对自身移除直接写一，不能用切换显示模式代替此取消位。
    pub fn cancel(&mut self) {self.cancelled=true;}
    /// 场景检查及调试读取同一原取消位，不派发额外网络消息。
    pub fn cancelled(&self)->bool {self.cancelled}
    /// A9FDC0先判实际地图和取消位，再按原模式门选常规或额外期限。
    pub fn limit(&self,c:&CountDownContext)->Option<i32> {
        if self.cancelled {return None;}let limit=c.limit?;
        let value=if !c.special_mode {limit}
            else if c.rules_flag {if limit==-1 {c.extra_limit.unwrap_or(-1)}else{limit}}
            else if c.explicit_timer {limit}else{-1};
        (value!=-1).then_some(value)
    }
    /// A9FEB0在无有效期限时返回假；有地图时比较实际计时，第二次世界查询为空则只检查期限不足一。
    pub fn expired(&self,c:&CountDownContext,elapsed:Option<i32>)->bool {
        self.limit(c).is_some_and(|limit|elapsed.map_or(limit<1,|elapsed|limit<=elapsed))
    }
}
