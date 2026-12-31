//! 7039E0 只在枪神仍保留的目标上临时开放判交。登记攻击方历史与受击图形，不发送 13，也不调用伤害回调。
use crate::global::attack::AddHitObject;
use crate::global::object::GetDirection;
use crate::global::status::IsValidActiveStatus;
use super::*;
use crate::{
    character::{active_status::ActiveStatus, damage::DamageRuntime},
    combat::{
        hit_attempt::{AttackPermissions, HitAttempt, HitEnvironment, attempt_hit},
        hit_history::{CollisionHitHistories, HitHistory},
        relation::EnemyRelationContext,
    },
};

/// 4FED50 的三个形参由 attempt_hit 提供，本结构只借用本帧的 ATK 和动画。
struct Pair<'a> {
    target: &'a Monster,
    attack: &'a AttackInfo,
    owner_is_target: bool,
    team: i32,
    confused: bool,
    boxes: &'a [[i32; 6]],
    position: [i32; 3],
    right: bool,
}

impl HitEnvironment for Pair<'_> {
    /// 703AB1 传零。4FED77 应在控制检查之前跳转。
    fn is_controlled(&mut self, _: u32) -> Result<bool> {
        anyhow::bail!("unexpected control check for display contact")
    }
    /// 4FEDBC 即使没有通知也会查询 +2B4。两个对象相同归属时返回同一键。
    fn attack_owner(&mut self, id: u32) -> Result<u32> {
        Ok(if self.owner_is_target {
            self.target.hit_key()
        } else {
            id
        })
    }
    /// 普通地下城怪物没有穿过友方过滤的 +424 标志。
    fn bypass_friend_filter(&self, _: u32) -> Result<bool> {
        Ok(false)
    }

    /// 4FB700 采用实际攻击者的混乱槽和原队伍，不能按控制者归属选敌。
    fn is_enemy(&mut self, _: u32, _: u32) -> Result<bool> {
        Ok(EnemyRelationContext::dungeon(
            self.team,
            self.target.team().into(),
            self.confused,
            self.owner_is_target,
            MONSTER,
        ))
    }

    /// +24C 直接读取暂时开放的受体动画，判交结束后不留下开放标志。
    fn intersect_hit(&mut self, _: u32, _: u32) -> Result<Option<CollisionBox>> {
        let Some(frame) = self.target.animation.current_frame() else {
            return Ok(None);
        };
        Ok(intersect_animation_boxes(
            self.boxes,
            self.position,
            self.right,
            &frame.damage_boxes,
            self.target.position(),
            self.target.right,
        ))
    }

    /// 4FEEC9 只拒绝类型三，不执行 +314。
    fn defense_response(&mut self, _: u32, _: u32, _: i32) -> Result<i32> {
        Ok(self.target.monster_defense(self.attack, false).kind)
    }

    /// 4FEEE4 在 +1B0 及 4FAF50 前返回，若误入完整命中即报错。
    fn dispatch_hit(&mut self, _: u32, _: u32, _: CollisionBox, _: bool, _: bool) -> Result<()> {
        anyhow::bail!("unexpected dispatch for display contact")
    }
}

/// 使用 4FEC00 的真实历史键。临时归属表只复用当前目标的一个槽，不复制整套攻击者记录。
struct Scan<'a> {
    target: &'a Monster,
    histories: CollisionHitHistories,
    effects: &'a mut Vec<HitEffect>,
    now: i32,
}

impl<'a> Scan<'a> {
    /// 703A50 持有目标的强引用期间才执行。生命为零的其它对象不开放攻击框。
    fn new(target: &'a Monster, now: i32, effects: &'a mut Vec<HitEffect>) -> Result<Option<Self>> {
        if target.state != State::Held
            || !target.held_by_desperado()
            || target.acknowledged
            || !target.desperado.as_ref().is_some_and(|c| {
                !c.all_bosses_dead && c.shots.iter().any(|(_, w)| w.strong_count() != 0)
            })
        {
            return Ok(None);
        }
        // 1、2 与地图碰撞使用相同局部编号，只有查询后写回的目标使用实际场景键。
        let histories = CollisionHitHistories::from_owners([(1, 1), (2, 2)].into())?;
        Ok(Some(Self {
            target,
            histories,
            effects,
            now,
        }))
    }

    /// 4FC030 与 4FEC90 只借用本枚攻击针对该受体的历史和时间戳。
    fn prepare(&mut self, h: &HitHistory) {
        let key = self.target.hit_key();
        let scratch = &mut self.histories.objects.get_mut(&1).unwrap().history;
        scratch.reset_for_attack();
        if h.objects.contains(&key) {
            AddHitObject(scratch, 2);
        }
        if let Some(&then) = h.repeat_times.get(&key) {
            scratch.repeat_times.insert(2, then);
        }
    }

    /// 703AD1 只在交集成功时写回。+1D4 指向公用历史的物件也必须走其原容器。
    fn record(&self, h: &mut HitHistory) {
        let key = self.target.hit_key();
        AddHitObject(h, key);
        if let Some(&then) = self.histories.objects[&1].history.repeat_times.get(&2) {
            h.repeat_times.insert(key, then);
        }
    }

    /// 703AB8 的第二参数为零，仍按攻击资料 +178 决定多次命中时钟。
    fn check(
        &mut self,
        mut pair: Pair<'_>,
        damage: &DamageRuntime,
        direction: MovementDirection,
        custom: Option<&'static str>,
    ) -> Result<bool> {
        let mode = pair.attack.hit_attack_type;
        let query = HitAttempt {
            attacker: 1,
            target: 2,
            execute: false,
            copy_contact: true,
            collision_mode: mode,
            now_ms: self.now,
        };
        let result = attempt_hit(
            AttackPermissions::from(pair.attack),
            query,
            &mut self.histories,
            &mut pair,
        )?;
        let Some(bounds) = result.contact else {
            return Ok(false);
        };
        // 703AEA 只进入 4FBCE0，不能调用 4FB830 的普通受击、攻击回调、音效或命中停顿。
        if pair.attack.has_damage()
            && pair
                .target
                .animation
                .current_frame()
                .is_some_and(|f| matches!(f.damage_type, None | Some(0 | 1)))
        {
            let hit = Contact {
                bounds,
                direction,
                facing: facing(pair.right),
                custom,
            };
            self.effects.push(hit.effect_with_clock(
                pair.attack,
                pair.target.position()[1],
                damage,
            ));
        }
        Ok(true)
    }

    /// 角色、怪物及地图发射的对象共用投射物的实际角度、附层几何和历史。判交不消耗贯穿次数。
    fn objects(
        &mut self,
        sources: &mut ObjectWorld,
        team: i32,
        confused: bool,
        damage: &DamageRuntime,
    ) -> Result<()> {
        for o in &mut sources.instances {
            if o.dead
                || !o.attack_enabled
                || o.excludes_target(self.target.identity())
                || o.attack_box_slice().is_empty()
            {
                continue;
            }
            let Some(attack) = o.attack.as_ref() else {
                continue;
            };
            o.with_collision_history(|h| self.prepare(h));
            let pair = Pair {
                target: self.target,
                attack,
                owner_is_target: o.attack_root() == self.target.identity(),
                team: o.candidate().team.unwrap_or(team),
                confused,
                boxes: o.attack_box_slice(),
                position: o.position(),
                right: o.motion.right,
            };
            if self.check(
                pair,
                damage,
                o.direction(self.target.position()[0]),
                o.hit_effect,
            )? {
                o.with_collision_history_mut(|h| self.record(h));
            }
        }
        Ok(())
    }

    /// 角色本体与 APC 使用当前装备和 ACT 更新过的 ATK，技能变更攻击资料后沿用共用重置。
    fn character(&mut self, player: &mut PlayerCharacter) -> Result<()> {
        let r = &mut player.runtime;
        let confused = IsValidActiveStatus(r, ActiveStatus::Confuse);
        let team = i32::from(r.combat_team());
        if !r.hp.dead && r.attack_enabled {
            let m = &r.resources.motions;
            let boxes = m.current_attack_boxes();
            if !boxes.is_empty() {
                self.prepare(&m.hit_history);
                let pair = Pair {
                    target: self.target,
                    attack: &m.attack,
                    owner_is_target: false,
                    team,
                    confused,
                    boxes: &boxes,
                    position: r.position(),
                    right: GetDirection(&r.resources) == MovementDirection::Right,
                };
                if self.check(
                    pair,
                    &r.damage,
                    r.hit_direction_at(self.target.position()[0]),
                    None,
                )? {
                    self.record(&mut r.resources.motions.hit_history);
                }
            }
        }
        self.objects(&mut player.objects, team, confused, &r.damage)
    }

    /// 复用怪物实际攻击动作和 ACT 当前帧，死亡本体已发射的 OBJ 可继续参与。
    fn monster(&mut self, source: &mut Monster, damage: &DamageRuntime) -> Result<()> {
        let team = i32::from(source.team());
        let confused = source.confused();
        self.objects(&mut source.objects, team, confused, damage)?;
        if source.acknowledged || source.hp <= 0 || !source.active() {
            return Ok(());
        }
        let Some(frame) = source
            .animation
            .current_frame()
            .filter(|f| !f.attack_boxes.is_empty())
        else {
            return Ok(());
        };
        let Some(raw) = source.current_body_attack() else {
            return Ok(());
        };
        let enchant = source.enchanted_attack(raw);
        let attack = enchant.as_ref().unwrap_or(raw);
        let direction = HitDirectionContext {
            hit_direction: attack.hit_direction,
            attacker_flags: MONSTER,
            attacker_x: source.position()[0],
            target_x: self.target.position()[0],
            attacker_facing: facing(source.right),
            attacker_horizontal_motion: 0,
        }
        .direction();
        self.prepare(&source.grass_history);
        let pair = Pair {
            target: self.target,
            attack,
            team,
            confused,
            owner_is_target: false,
            boxes: &frame.attack_boxes,
            position: source.position(),
            right: source.right,
        };
        if self.check(pair, damage, direction, None)? {
            self.record(&mut source.grass_history);
        }
        Ok(())
    }
}

impl Battle {
    /// 703A8A 只在有保留目标时遍历场景。所有角色在各自可写的 sync_body_hits 中登记碰撞历史。
    pub(in crate::dungeon::battle) fn display_desperado_character(
        &mut self,
        actor: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        for m in self.monsters.iter().filter(|m| m.desperado.is_some()) {
            if let Some(mut scan) = Scan::new(m, now, &mut self.effects)? {
                scan.character(actor)?;
            }
        }
        Ok(())
    }

    /// 角色外的攻击源每帧只扫描一次。召唤物与普通怪物从同一主体和 OBJ 入口进入。
    pub(in crate::dungeon::battle) fn display_desperado_scene(
        &mut self,
        actor: &PlayerCharacter,
        mut devices: Option<&mut ObjectWorld>,
        now: i32,
    ) -> Result<()> {
        for i in 0..self.monsters.len() {
            if self.monsters[i].desperado.is_none() {
                continue;
            }
            let (before, rest) = self.monsters.split_at_mut(i);
            let (target, after) = rest.split_first_mut().unwrap();
            let Some(mut scan) = Scan::new(target, now, &mut self.effects)? else {
                continue;
            };
            for a in &mut self.apcs {
                if !a.acknowledged {
                    scan.character(&mut a.player)?;
                }
            }
            for m in before.iter_mut().chain(after) {
                scan.monster(m, &actor.runtime.damage)?;
            }
            if let Some(w) = devices.as_deref_mut() {
                scan.objects(w, 200, false, &actor.runtime.damage)?;
            }
        }
        Ok(())
    }
}
