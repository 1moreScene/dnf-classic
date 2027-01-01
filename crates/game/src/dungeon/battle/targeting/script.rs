//! 7AC930 → 547560 使用 AI 自己的目标和 546650 的权重，独立于基类 501820。
use super::*;

/// 34h 的目标沿用活动对象的双标识，APC 与玩家同属 111h。
fn active_key(id: [u16; 2]) -> Key {
    if id[0] == 0x111 {
        Key::Character(id)
    } else {
        Key::Monster(id)
    }
}

impl<'a> Target<'a> {
    /// 547560 和 APC 共用 546650 的角色、怪物属性读取器。
    fn script_actor(self) -> apc::Target<'a> {
        match self {
            Self::Actor(p, _) => apc::Target::Actor(p),
            Self::Monster(m) => apc::Target::Monster(m),
        }
    }
}

impl Monster {
    /// 4CD570 先读命令指定的 +308，再读周期选敌的 +2D0。
    pub(in crate::dungeon::battle) fn script_target(&self) -> Option<Key> {
        self.order
            .as_ref()
            .and_then(|o| o.focus)
            .map(active_key)
            .or(self.ai_events.target)
    }

    /// 7AB3F0 覆盖基类取目标的接口。只有非脚本对象读取 +2430。
    pub(in crate::dungeon::battle) fn action_target(&self) -> Option<Key> {
        if self.data.action.is_some() {
            self.script_target()
        } else {
            self.control.target
        }
    }

    /// 544CE0、544DC0 仅在有无有效目标变化时请求发言。更换对象仍要更新 4AAF80 的当帧快照。
    pub(in crate::dungeon::battle) fn script_target_changed(
        &mut self,
        old: Option<Key>,
        speak: bool,
    ) {
        let next = self.script_target();
        if old == next {
            return;
        }
        if speak && old.is_some() != next.is_some() {
            self.request_speech(if next.is_some() { 25 } else { 26 }, None, true);
        }
        self.objects
            .update_ai_target(Key::Monster(self.identity()), next);
    }

    /// 544D03、544D47 禁换目标时，前目标死亡或为空的本次调用只解除锁定。
    pub(in crate::dungeon::battle) fn set_script_target(
        &mut self,
        target: Option<Key>,
        previous_alive: bool,
    ) {
        let Some(action) = &self.data.action else {
            return;
        };
        let old = self.script_target();
        if !action.change_target && self.ai_events.target_locked {
            self.ai_events.target_locked = old.is_some() && previous_alive;
            return;
        }
        self.ai_events.target_locked = !action.change_target;
        self.ai_events.target = target;
        self.script_target_changed(old, true);
    }

    /// 7AB440 → 544ED0 只解除离场对象的引用，命令号、时长及基类时钟均保留。
    pub(in crate::dungeon::battle) fn retain_script_targets(
        &mut self,
        present: impl Fn(Key) -> bool,
    ) {
        let old = self.script_target();
        self.ai_events.target = self.ai_events.target.filter(|&k| present(k));
        if let Some(order) = &mut self.order {
            order.focus = order.focus.filter(|&id| present(active_key(id)));
        }
        self.script_target_changed(old, false);
    }

    /// 547560 只遍历一次。546650 返回值必须大于初始 -1，平分保留世界表中先登记者。
    pub(in crate::dungeon::battle) fn search_script_target(
        &mut self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
    ) -> Result<()> {
        let Some(action) = &self.data.action else {
            return Ok(());
        };
        let attacker = match self.control.recent_attacker {
            Some(Key::Character(id) | Key::Monster(id)) => Some(id),
            _ => None,
        };
        let confused = self.confused();
        let old = self.script_target();
        let mut previous_alive =
            old == Some(Key::Monster(self.identity())) && self.hp > 0 && !self.acknowledged;
        let mut best = None;
        let mut high = -1;
        let mut rank = usize::MAX;
        for candidate in Self::active_targets(player, party, apcs) {
            let Some(key) = candidate.key() else { continue };
            if Some(key) == old {
                previous_alive = candidate.alive();
            }
            if !candidate.enemy_in_range(self, 0, None, confused) {
                continue;
            }
            let score = apc::Target::Monster(self).score(
                candidate.script_actor(),
                &action.targeting,
                attacker,
            )?;
            if score < 0 || score < high {
                continue;
            }
            let order = self.target_order.get(&key).copied().unwrap_or(usize::MAX);
            if score > high || order < rank {
                (best, high, rank) = (Some(key), score, order);
            }
        }
        self.set_script_target(best, previous_alive);
        Ok(())
    }

    /// 547660 和 545770 按各自调用时的目标取坐标。离开视野后，旧引用在重选前仍可用于算落点。
    pub(in crate::dungeon::battle) fn script_actor<'a>(
        &'a self,
        player: &'a PlayerCharacter,
        party: &'a PartyFrame<'_>,
        apcs: &'a [Apc],
    ) -> Option<apc::Target<'a>> {
        let key = self.script_target()?;
        if key == Key::Monster(self.identity()) {
            return Some(apc::Target::Monster(self));
        }
        Self::active_targets(player, party, apcs)
            .find(|t| t.key() == Some(key))
            .map(Target::script_actor)
    }
}
