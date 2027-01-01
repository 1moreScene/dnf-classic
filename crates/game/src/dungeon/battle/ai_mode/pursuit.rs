//! 原工厂最终 +60C 的追击分派。不同虚表可以共享回调，不能用怪物名或动作文件名推断。
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pursuit {
    Approach,
    ApproachOnly,
    Thief,
    Chase,
    Nugol,
    Alternate(u32),
    TauCaptain,
    YoungSpider,
    Zepplin,
}

impl Pursuit {
    /// 对照 7C22C0 所建对象的最终虚表。父类方法已被覆盖的对象不能再执行父类分派。
    fn callback(entry: u32) -> Option<Self> {
        Some(match entry {
            0x83D950 | 0x8431C0 => Self::Alternate(1),
            0x7EEE20 | 0x7EF7D0 | 0x7EF9B0 => Self::Alternate(10),
            0x7EEC30 => Self::YoungSpider,
            0x83F4D0 | 0x8456F0 => Self::TauCaptain,
            0x83EF50 | 0x83DE10 | 0x7F5580 | 0x7F5640 => Self::ApproachOnly,
            0x846C90 | 0x7E3170 | 0x86D5C0 | 0x86D420 | 0x876520 | 0x872FE0 | 0x873280
            | 0x7E0570 | 0x824E80 => Self::Approach,
            0x8368C0 | 0x836460 => Self::Zepplin,
            0x879F40 => Self::Thief,
            0x86E970 | 0x872C50 => Self::Chase,
            0x7EACE0 => Self::Nugol,
            _ => return None,
        })
    }

    /// 50B180 返回后重新读 +22DC。4、5 各自独立抽取，仅原调用到达 92B830 时前移随机序列。
    fn next(self, mode: i32, target: bool, mut roll: impl FnMut() -> u32) -> Option<i32> {
        use Pursuit::*;
        let mut below = |limit| (roll() as i32 % 100) < limit;
        match (mode, target) {
            (4, false) => Some(13),
            (5, false) if !matches!(self, ApproachOnly | TauCaptain) => Some(13),
            (13..=15, true) => Some(match self {
                Chase | Nugol => 5,
                TauCaptain if mode != 13 => 5,
                _ => 4,
            }),
            (4, true) => match self {
                Chase | Nugol | YoungSpider => Some(5),
                TauCaptain if below(30) => Some(5),
                Zepplin if below(5) => Some(5),
                Alternate(_) if below(10) => Some(5),
                _ => None,
            },
            (5, true) => match self {
                Zepplin if below(5) => Some(4),
                Alternate(chance) if below(chance as i32) => Some(4),
                YoungSpider if below(10) => Some(4),
                _ => None,
            },
            _ => None,
        }
    }
}

impl Monster {
    /// 8311B0、832CD0 等在相同的追击分支之外还有职业行为，仍由各自入口控制调用时机。
    pub(in crate::dungeon::battle) fn advance_pursuit_mode(
        &mut self,
        target: bool,
        now: i32,
        return_chance: u32,
        roll: impl FnMut() -> u32,
    ) -> Result<()> {
        self.apply_pursuit(Pursuit::Alternate(return_chance), target, now, roll)
    }

    /// 879F40 在模式 25 直接返回，模式 0 在基类之前初始化。7EAD05 初始化后继续切入 15。
    fn apply_pursuit(
        &mut self,
        policy: Pursuit,
        target: bool,
        now: i32,
        roll: impl FnMut() -> u32,
    ) -> Result<()> {
        if policy == Pursuit::Thief {
            match self.native_ai_mode.mode {
                25 => return Ok(()),
                0 => self.initialize_native_ai_mode(now)?,
                _ => {}
            }
        }
        self.advance_native_ai_mode_base(target, now)?;
        let mode = self.native_ai_mode.mode;
        if mode == 0 {
            // 835D95 明确提交 13，不走 500D20 的领主分支。
            if policy == Pursuit::Zepplin { return self.change_native_ai_mode(13, now); }
            self.initialize_native_ai_mode(now)?;
            if policy == Pursuit::Nugol {
                self.change_native_ai_mode(15, now)?;
            }
        } else if let Some(next) = policy.next(mode, target, roll) {
            self.change_native_ai_mode(next, now)?;
        }
        Ok(())
    }

    /// 5018D5 调度前也保留初始模式零，不能在首次检查前擅自追击。
    pub(in crate::dungeon::battle) fn uses_pursuit(&self) -> bool {
        Pursuit::callback(native_rtti::ai_mode_callback(self.info.monster_index)).is_some()
    }

    /// 控制端在 5018D5 的时钟门内调用一次。7EF7D0、7EF9B0 只有动作状态零才尾调 7EEE20。
    pub(in crate::dungeon::battle) fn advance_factory_pursuit(
        &mut self,
        target: bool,
        now: i32,
        roll: impl FnMut() -> u32,
    ) -> Result<()> {
        let entry = native_rtti::ai_mode_callback(self.info.monster_index);
        let Some(policy) = Pursuit::callback(entry) else {
            return Ok(());
        };
        if matches!(entry, 0x7EF7D0 | 0x7EF9B0) && self.state_packet().state != 0 {
            return Ok(());
        }
        self.apply_pursuit(policy, target, now, roll)
    }
}
