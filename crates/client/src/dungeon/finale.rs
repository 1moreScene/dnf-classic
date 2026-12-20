//! 4C3F1A、54AAC0 和 549430 以系统时间控制战斗时钟。频道和结算窗口仍用真实时钟。
use super::*;
use dnf_game::combat::hit_effect::HitEffect;

const STRIKE: &str = "common/commoneffect/animation/laststrikeforkillboss.ani";

#[derive(Default)]
pub(super) struct Finale {
    start: Option<i32>,
    /// 既往慢动作已扣除的时间，擂台换人和生存战复活后仍在同一张地图。
    previous_delay: u64,
    pending: bool,
    pub(super) elapsed: i32,
    pub(super) sound: bool,
}

/// 在各速度区间按毫秒积分，避免每帧单独取整使高刷新率下的 5% 速度变成静止。
fn battle_time(ms: i32) -> i32 {
    let first = ms.min(2100);
    let second = ms.clamp(2100, 3850) - 2100;
    let mut scaled = first * 5 + second * 30;
    // 5494C1 把自开始起的整个差值传入 43F720，而非进入最后阶段后的差值。
    for t in 3850..ms.min(3920) {
        scaled += 30 + (100 - 30) * t / 3920;
    }
    scaled / 100 + (ms - 3920).max(0)
}

impl Finale {
    /// 4C3940 与 4EF7E7 使用同一份 ANI、同一前景层，位置由各自的死亡分支给定。
    fn strike(position: [i32; 3]) -> HitEffect {
        HitEffect {
            position,
            mirrored: false,
            element_mask: 0,
            paths: [Some(STRIKE), None],
        }
    }

    /// 54AAC0 重新设置本段起点。重入时保存之前已经消耗的差值，战斗时钟不得回拨或追帧。
    fn begin(&mut self, wall: i32) {
        self.previous_delay = self.at(wall).1;
        self.start = Some(wall);
        self.elapsed = 0;
    }

    /// 将实际时刻映射到战斗时间，供帧更新和两帧之间的复活通知共用。
    pub(super) fn at(&self, wall: i32) -> (i32, u64) {
        let Some(start) = self.start else {
            return (wall, 0);
        };
        let ms = wall.wrapping_sub(start).max(0);
        let delay = self.previous_delay + (ms - battle_time(ms)) as u64;
        (wall.wrapping_sub(delay as i32), delay)
    }

    /// 返回当前世界时刻和从场景计时中扣去的慢动作时长。
    pub(super) fn update(&mut self, wall: i32) -> (i32, u64) {
        if let Some(start) = self.start {
            self.elapsed = wall.wrapping_sub(start).max(0);
        }
        self.at(wall)
    }
}

impl combat::RoomCombat {
    /// 4C3940 将最后一击放到前景层，复用命中特效的世界投影、ANI 插值和结束回收。
    pub(super) fn advance_finale(&mut self, now: i32) {
        if self.finale.start.is_none()
            && let Some(position) = self.battle.final_strike(now)
        {
            self.finale.begin(now);
            self.finale.sound = true;
            self.battle.effects.push(Finale::strike(position));
        }
    }
}

impl DungeonScene {
    /// 4EF722…4EF79F 只检查八个角色席。观察者、擂台替补和召唤物都不能阻止本组最后一击。
    pub(super) fn collect_pvp_strike(&mut self, local: &mut ActiveCharacter) {
        let Some(p) = &self.pvp else { return };
        // 平常帧没有归零事件，避免反复按 ActorId 查组号。
        if local.player.runtime.pvp_death_position.is_none()
            && self
                .others
                .iter()
                .all(|m| m.active.player.runtime.pvp_death_position.is_none())
        {
            return;
        }
        let mut alive = [false; 2];
        let mut fallen = [None, None];
        let teams = !p.finished && p.info.team_battle();
        for actor in
            std::iter::once(&mut *local).chain(self.others.iter_mut().map(|m| &mut m.active))
        {
            let r = &mut actor.player.runtime;
            let position = r.pvp_death_position.take();
            if !teams || p.observes(actor.actor_id) {
                continue;
            }
            let Some(group @ (0 | 1)) = p.info.group(actor.actor_id) else {
                continue;
            };
            let side = usize::from(group);
            if !r.hp.dead {
                alive[side] = true;
            } else if let Some(position) = position {
                fallen[side] = Some((actor, position));
            }
        }
        for (survived, death) in alive.into_iter().zip(fallen) {
            if !survived && let Some((actor, position)) = death {
                // 4EF887 → 7A7030(0)。此分支没有领主的 4498C0 音效调用。
                actor.player.runtime.hit_enabled = false;
                self.impacts.pending.push(Finale::strike(position));
                self.combat.finale.pending = true;
            }
        }
    }

    /// 与本帧新建的命中动画同一时刻起算，场景音效、心跳、倒计时和结算继续走实际时间。
    pub(super) fn advance_pvp_finale(&mut self, local: &mut ActiveCharacter, wall: i32) {
        self.collect_pvp_strike(local);
        if std::mem::take(&mut self.combat.finale.pending) {
            self.combat.finale.begin(wall);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 擂台与团队生存可多次归零。重启时不追帧，已经恢复速度后不丢失旧段累计时间。
    #[test]
    fn repeated_final_clock() {
        let mut clock = Finale::default();
        clock.begin(100);
        assert_eq!(clock.update(2100), (200, 1900));
        clock.begin(2100);
        assert_eq!(clock.update(2120), (201, 1919));
        assert_eq!(clock.update(8100), (2979, 5121));
        clock.begin(8100);
        assert_eq!(clock.update(8200), (2984, 5216));
    }

    /// 跨有符号时钟边界后仍按 549451、54945C、5494BA 切速，恢复时不追赶旧帧。
    #[test]
    fn final_clock() {
        let start = i32::MAX - 10;
        let mut clock = Finale {
            start: Some(start),
            ..Default::default()
        };
        for (ms, expected) in [
            (0, 0),
            (19, 0),
            (20, 1),
            (2100, 105),
            (3850, 630),
            (3920, 699),
            (6000, 2779),
        ] {
            let (now, lost) = clock.update(start.wrapping_add(ms));
            assert_eq!(now.wrapping_sub(start), expected);
            assert_eq!(lost, (ms - expected) as u64);
        }
    }
}
