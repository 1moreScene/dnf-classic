//! 546030、5462A0 的事件变量与 7AB530 的累计伤害窗口。按实例保存，房间切换时释放。
use crate::global::object::GetState;
use crate::global::status::IsValidActiveStatus;
use super::ai::Actor;
use super::*;

#[derive(Default)]
pub(super) struct Combo {
    last: Option<i32>,
    hits: i32,
}

impl Combo {
    /// 4F94F5 → 545470 重新启动 1500 毫秒计时，5464C0 在到期时清零。
    pub(super) fn hit(&mut self, now: i32) {
        self.hits = self.count(now).saturating_add(1);
        self.last = Some(now);
    }
    /// 读取 546459 所用的当前连击数。
    pub(super) fn count(&self, now: i32) -> i32 {
        if self.last.is_some_and(|t| now.wrapping_sub(t) < 1500) {
            self.hits
        } else {
            0
        }
    }
}

#[derive(Default)]
pub(super) struct Events {
    pub(super) intelligence: ai::Intelligence,
    pub scene: Arc<[(Option<[u16; 2]>, Actor)]>,
    pub members: usize,
    pub attack_skill: i32,
    pub window: DamageWindow,
    /// 只记录周期思考已经提交的原始攻击槽，供回归区分事件、ACT 转招和强制回放。
    #[cfg(test)]
    pub periodic_attack: Option<usize>,
}

#[derive(Clone, Copy, Default)]
pub(super) struct DamageWindow {
    damage: i32,
    duration: i32,
    start: i32,
}

impl Events {
    /// 7AD8F7 初始值来自 MOB，后续由 ACT 重置。
    pub(super) fn new(duration: i32, now: i32) -> Self {
        Self {
            attack_skill: -1,
            window: DamageWindow {
                duration,
                start: now,
                damage: 0,
            },
            ..Default::default()
        }
    }
}

impl DamageWindow {
    /// AF106A、AF107D 启用与禁用都清空累计值。
    pub(super) fn start(&mut self, duration: i32, now: i32) {
        self.start = now;
        self.duration = duration;
        self.damage = 0;
    }
    /// 7ADA31 严格超过期限才开始下一次统计。
    pub(super) fn tick(&mut self, now: i32) {
        if self.duration > 0 && now.wrapping_sub(self.start) > self.duration {
            self.start(self.duration, now);
        }
    }
    /// 7AB623 在恰好到期时不再累加，也不会清零。
    pub(super) fn add_damage(&mut self, value: i32, now: i32) {
        if now.wrapping_sub(self.start) < self.duration {
            self.damage = self.damage.wrapping_add(value);
        }
    }
    /// 53B45A 只有实际经过此分支且达到阈值才消费累计值。
    pub(super) fn check(&mut self, min: i32, now: i32) -> bool {
        if self.damage < min {
            return false;
        }
        self.start(self.duration, now);
        true
    }
}

impl Battle {
    /// 4E9F54 使用技能的回执已由公共入口校验。所有观察者使用同一份场景，副本不发起动作。
    pub(super) fn prepare_ai_events(
        &mut self,
        player: &PlayerCharacter,
        others: &[&PlayerCharacter],
        now: i32,
    ) -> Result<()> {
        let scene =
            if self.monsters.iter().any(|m| m.data.action.is_some()) || !self.apcs.is_empty() {
                Actor::snapshot(player, others, &self.monsters, &self.apcs, &self.map_actors)
            } else {
                Arc::from([])
            };
        let members = self.roster.members.iter().flatten().count();
        for m in self.monsters.iter_mut().filter(|m| m.data.action.is_some()) {
            m.ai_events.scene = scene.clone();
            m.ai_events.members = members;
        }
        for a in &mut self.apcs {
            a.install_event_scene(scene.clone(), members);
        }
        for source in std::iter::once(player).chain(others.iter().copied()) {
            Self::dispatch_cube(
                source,
                0,
                &mut self.monsters,
                &mut self.apcs,
                self.roster.local,
                now,
            )?;
        }
        for i in 0..self.apcs.len() {
            let (left, rest) = self.apcs.split_at_mut(i);
            let (actor, right) = rest.split_first_mut().unwrap();
            Self::dispatch_cube(
                &actor.player,
                actor.team,
                &mut self.monsters,
                left.iter_mut().chain(right),
                self.roster.local,
                now,
            )?;
        }
        Ok(())
    }

    /// 4D1500 与 7ACB80 各自检查控制者和敌我关系，使用者本身不参与派发。
    fn dispatch_cube<'a>(
        source: &PlayerCharacter,
        team: u16,
        monsters: &mut [Monster],
        apcs: impl IntoIterator<Item = &'a mut Apc>,
        local: u16,
        now: i32,
    ) -> Result<()> {
        let events = source.cube_events.take();
        if events.is_empty() {
            return Ok(());
        }
        let enemy = |other: u16, flags| {
            crate::combat::relation::EnemyRelationContext::dungeon(
                team.into(),
                other.into(),
                IsValidActiveStatus(
                    &source.runtime,
                    crate::character::active_status::ActiveStatus::Confuse,
                ),
                false,
                flags,
            )
        };
        for m in monsters {
            // 4EA05B、4EA071 在所有席位调用 +678。862AA0 在 509FB0 后独立处理首次使用。
            if m.thief.is_some() && !m.acknowledged {
                m.thief_cube();
            }
            if m.info.monster_index == 50089 && !m.acknowledged {
                m.emre_cube();
            }
            if m.master() != Some(local)
                || !enemy(m.team(), MONSTER)
                || m.acknowledged
                || (m.data.action.is_none() && m.hold_warp.is_none() && m.info.monster_index!=1077)
            {
                continue;
            }
            for &cube in &events {
                m.warp_cube(source.runtime.network_identity, now)?;
                m.piper_cube(cube.1, now, || {
                    let mut clock = source.runtime.damage.clock;
                    crate::random::next_time_random(None, &mut source.runtime.damage.random.borrow_mut(), &mut clock)
                })?;
                m.actor_event(source, ai::Event::Cube(cube.0, cube.1), now)?;
            }
        }
        for a in apcs {
            if enemy(a.team, 0x111) && !a.acknowledged && a.master == Some(local) {
                for &cube in &events {
                    a.cube_event(source, cube, now)?;
                }
            }
        }
        Ok(())
    }
}

/// 50A193 → 503460 逐帧把 ANI 攻击框投影到地面，只扩张四个外沿，保留 MOB 的内沿。
pub(super) fn include_attack_boxes(ranges: &mut [[i32; 2]; 4], clip: &AnimationClip) {
    for &[x, y, _, w, h, _] in clip.frames.iter().flat_map(|f| &f.attack_boxes) {
        for (side, edge) in ranges.iter_mut().zip([
            x.wrapping_add(w),
            x.wrapping_neg(),
            y.wrapping_neg(),
            y.wrapping_add(h),
        ]) {
            side[0] = side[0].max(edge);
        }
    }
}

/// 505800 按活动对象的地面宽深和种类筛选。伤害仍由实际攻击帧和命中包决定。
pub(super) struct AttackTarget {
    pub(super) position: [i32; 3],
    pub(super) size: [i32; 2],
    pub(super) team: u16,
    pub(super) flags: u32,
}

impl AttackTarget {
    /// 50591A 排除不具备状态 8 的倒地者、死亡和不可选对象。
    pub(super) fn actor(p: &PlayerCharacter, team: u16) -> Option<Self> {
        let r = &p.runtime;
        if r.hp.dead
            || p.effects.camouflaged
            || GetState(&r.action).native_code() == 4
                && !IsValidActiveStatus(r, crate::character::active_status::ActiveStatus::ALL[8])
        {
            return None;
        }
        Some(Self {
            position: r.position(),
            size: r.footprint,
            team,
            flags: 0x111,
        })
    }
    /// 505896 已由前后两段怪物表排除自身。
    pub(super) fn monster(m: &Monster) -> Option<Self> {
        if !m.active()
            || m.acknowledged
            || m.hp <= 0
            || m.data.out_of_targetting
            || m.state_packet().state == 4
                && !m
                    .statuses
                    .as_ref()
                    .is_some_and(|s| s.has(crate::character::active_status::ActiveStatus::ALL[8]))
        {
            return None;
        }
        Some(Self {
            position: m.position(),
            size: m.data.width,
            team: m.team(),
            flags: MONSTER,
        })
    }
}

impl Battle {
    /// 53BB92 的类型三还包括没有碰撞和伤害框的 MAP 对象。静态行不参与 221h 攻击目标判定。
    pub fn include_static_objects(&mut self, rows:impl Iterator<Item=(u32,[i32;3],i32)>) {
        if self.monsters.iter().any(|m|m.data.action.is_some()) || !self.apcs.is_empty() {
            self.map_actors.extend(rows.map(|(id,position,team)|Actor{
                position,team,kind:3,index:id as i32,alive:true,width:0,right:true
            }));
        }
    }
    /// 5059C3 仅 221h 的 MAP 对象参加第三项判定，不能用普通遮挡物代替。
    pub fn install_attack_targets(&mut self, world: Option<&ObjectWorld>) {
        self.map_targets.clear();
        self.map_actors.clear();
        if self.monsters.iter().any(|m|m.data.action.is_some()) || !self.apcs.is_empty() {
            self.map_actors.extend(world.into_iter().flat_map(|w| &w.instances).filter(|o|!o.dead)
                .map(|o| Actor {position:o.position(),team:o.team.unwrap_or(200),kind:3,
                    index:o.definition.index as i32,alive:true,width:o.width.unwrap_or_default()[0],right:o.motion.right}));
        }
        // 6348A0、6349F0 按当前存活对象重算，离开、破坏以及覆盖范围重叠均不残留标志。
        use crate::passive_object::breakable::{breakable, Breakable};
        let victims = world.into_iter().flat_map(|w| &w.instances)
            .filter(|o| !o.dead && breakable(o.definition.index)==Some(Breakable::Victim))
            .filter_map(|o| Some((o.position(), *o.definition.document.int_data.first()?)))
            .collect::<Vec<_>>();
        // 4A5CA0 依实例当前标志判定 221h，按地图顺序保留同一批目标供 +46C 视野查询。
        let mut traps = Vec::new();
        for o in world
            .into_iter()
            .flat_map(|w| &w.instances)
            .filter(|o| !o.dead && o.object_flags() == 0x221)
        {
            traps.push(o.candidate());
            self.map_targets.push(AttackTarget {
                position: o.position(),
                size: o.width.unwrap_or_default(),
                team: o.team.unwrap_or(200) as u16,
                flags: 0x221,
            });
        }
        let traps: Arc<[_]> = traps.into();
        for m in &mut self.monsters {
            m.victim_protected = !victims.is_empty() && m.team()==100 && victims.iter()
                .any(|&(pos,radius)| crate::global::motion::GetDistanceObject(pos,m.position(), false)<=radius);
            if m.object_goal_state() == Some(17) {
                m.native_ai_mode.traps = traps.clone();
            }
        }
    }
}

impl Monster {
    /// 505950 和 505A30 每个通过范围筛选的对象各抽一次，全部失败后才抽第二列。
    pub(super) fn attack_kind<'a>(
        &self,
        skill: &Skill,
        kind: &dnf_pvf::monster::behavior::AttackKind,
        targets: impl Iterator<Item = &'a AttackTarget>,
        mut draw: impl FnMut() -> u32,
    ) -> bool {
        let [x, y, _] = self.position();
        let mut pass = |rate: f32| {
            let n = draw() as i32 % 10000;
            (n as f32) < rate * 100.
        };
        for t in targets {
            let enemy = self.attacks_team(t.team,t.flags);
            let trap = t.flags == 0x221;
            if trap && !enemy
                || !trap
                    && ((200..=204).contains(&t.team)
                        || !skill.attack.as_ref().map_or(enemy, |a| {
                            if enemy {
                                a.attack_enemy
                            } else {
                                a.attack_friend
                            }
                        }))
            {
                continue;
            }
            if vehicle::attack_area(
                kind.ranges,
                [t.position[0] - x, t.position[1] - y],
                t.size,
                self.right,
                self.data.keep_distance.unwrap_or(0),
            ) && pass(if trap {
                // 8497A0、849820 只覆盖本实例进入模式 25 后首槽的物件概率。
                if skill.index == 0 && self.kagel_chasing_switch() { 100. } else { kind.parameters[2] }
            } else {
                self.condition_chance(skill.index, kind.parameters[0])
            }) {
                return true;
            }
        }
        pass(kind.parameters[1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 545470 与 5464C0 计数按控制角色隔离，跨时钟回绕仍在 1500 毫秒到期。
    #[test]
    fn ai_combo_window() {
        let mut c = Combo::default();
        let start = i32::MAX - 1;
        c.hit(start);
        c.hit(start.wrapping_add(1499));
        assert_eq!(c.count(start.wrapping_add(2998)), 2);
        assert_eq!(c.count(start.wrapping_add(2999)), 0);
    }

    /// 原时钟边界、重复检查、关闭及换动作重启。
    #[test]
    fn ai_damage_window() {
        let mut e = Events::new(3000, 10).window;
        e.add_damage(9, 3009);
        e.add_damage(1, 3010);
        e.tick(3010);
        assert!(!e.check(10, 3010));
        assert!(e.check(9, 3010));
        assert!(!e.check(9, 3010));
        e.add_damage(8, 4010);
        e.tick(6011);
        assert!(!e.check(1, 6011));
        e.start(0, 6012);
        e.add_damage(10, 6012);
        assert!(!e.check(1, 6012));
    }
}
