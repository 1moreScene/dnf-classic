//! 66B7D0 的 G-0 光标选敌。读当前主体帧，不拿攻击框或模板宽度代替图边。
use super::*;
use crate::jobs::at_gunner::at_mechanic::Target;
impl Battle {
    /// 66A0A0 优先查地狱、稀有、领主与人型护甲，66BA4C 同锁定数按当前 HP 排序。
    pub(crate) fn g0_targets(&self, p: &crate::character::runtime::CharacterRuntime) -> Vec<Target> {
        self.monsters
            .iter()
            .filter(|m| m.active() && !m.acknowledged && m.hp > 0 && m.enemy_of_runtime(p, 0))
            .filter_map(|m| {
                let bounds = m
                    .attack_body()
                    .body_images
                    .current(
                        &self.monster_resources.frames,
                        &m.animation,
                        m.motion_scale(),
                    )
                    .ok()??;
                let special = Target::special(m.target_kind(), &m.display().categories);
                Some(Target {
                    id: m.identity(),
                    position: m.position(),
                    bounds,
                    right: m.right,
                    special,
                    priority: m.hp,
                })
            })
            .chain(
                self.apcs
                    .iter()
                    .filter(|a| a.team != 0 && !a.acknowledged && !a.unsummoning())
                    .filter_map(|a| {
                        Target::character(&a.player.runtime, Some(a.info.monster_type))
                    }),
            )
            .collect()
    }
}
