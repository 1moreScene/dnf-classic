//! 6F7362 直接来源与跟随目标均写施放者。6D9C30 的一次性叠色仅交给主体。
use crate::jobs::player::PlayerCharacter;
use crate::jobs::fighter::nen_aura;

impl PlayerCharacter {
    /// 只放行 21007 的同源跟随运动块，其他职业物件沿用空第二对象的限制。
    pub fn fighter_following(index: u16, owner: Option<[u16; 2]>, secondary: [u16; 2]) -> bool {
        index == nen_aura::SPIRAL_NEN && owner == Some(secondary) && secondary[0] != u16::MAX
    }

    /// 6D9C1C→AD7F30(1,2,1,FFCD8C64,96FFFFFF,1,0)，低字节为红，不递归叠加到装备。
    pub fn white_tiger_overlay(&self) -> Option<(i16, [u8; 4])> {
        (self.profession.fighter().is_some() && nen_aura::white_tiger(&self.runtime))
            .then_some((2, [100, 140, 205, 150]))
    }
}
