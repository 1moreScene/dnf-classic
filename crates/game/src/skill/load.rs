//! 60 枪手 728FD0、551420 分别按同一技能槽读取余量和投掷期限。
//! 这里只组合这两项，末发的技能冷却、空投次数和 C4 期限都由原持有者处理。
#![allow(non_snake_case)]

#[derive(Debug, Clone, Copy, Default)]
pub struct CNSkillLoad {
    remaining: i32,
    end_ms: i32,
}

impl CNSkillLoad {
    /// A10 取当前装填余量，不折入本跳投掷额度。
    pub fn getRemainLoadNumber(&self) -> i32 {
        self.remaining
    }

    /// A7 取角色时钟上的下一次可投时刻。704FC0 的图标用当前时刻减此值。
    pub fn getEndCoolTime(&self) -> i32 {
        self.end_ms
    }

    /// A5 70376C 空仓不受间隔限制，703792 判定有弹时的有符号时间差。
    pub(crate) fn isCooling(&self, now_ms: i32) -> bool {
        self.remaining != 0 && now_ms.wrapping_sub(self.end_ms) < 0
    }

    /// A6 出手和落地覆盖同一个期限。调用点按动作读取 S5、S7 或 S11。
    pub(crate) fn setStartCool(&mut self, now_ms: i32, interval_ms: i32) {
        self.end_ms = now_ms.wrapping_add(interval_ms);
    }

    /// 70C641 正常结束装填只替换库存，不重置现有投掷间隔。
    pub(crate) fn reload(&mut self, remaining: i32) {
        self.remaining = remaining;
    }

    /// A4 71818A 进入投掷准备时扣一发，返回是否用尽，技能冷却由动作启动。
    pub(crate) fn decreaseLoadCount(&mut self) -> bool {
        self.remaining -= 1;
        self.remaining == 0
    }
}

#[cfg(test)]
#[path = "load_test.rs"]
mod members_test;
