//! 女弹药使用自身 CHR 和 SKL。708BC0 的投掷附层偏移与引爆语音在本职业指定。
use crate::jobs::gunner::spitfire::Presentation;
pub(in crate::jobs) const PRESENTATION: Presentation = Presentation {
    offset: [0, -7],
    sound: "FG_C4_FIRE",
};
