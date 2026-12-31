//! 主对象的寿命和改装，旋雷者的充放电，捕食者的选敌与直击。
use crate::character::state::CastingStyle;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetSkill};
use super::*;
use crate::numeric::truncate_i32;
use crate::global::math::{SinTable,GetAngleDistanceXPos};

impl Geometry {
    /// 66DCB0 与 66F6FE 的 X 偏移受朝向影响，Y、Z 使用 SD 原符号。
    pub(super) fn center(&self, skill: i32, p: [i32; 3], right: bool) -> [i32; 3] {
        if skill == RAPTOR {
            return p;
        }
        let [x, y, z] = self.offsets[(skill - CORONA) as usize];
        [p[0] + if right { x } else { -x }, p[1] + y, p[2] + z]
    }

    /// 66F9B0 旋转的平面投影和高度分量使用同一个时钟。
    pub(super) fn rotor(
        center: [i32; 3],
        right: bool,
        period: i32,
        radius: i32,
        n: usize,
        elapsed: i32,
    ) -> Result<[i32; 3]> {
        ensure!(period > 0, "invalid G2 period");
        let angle = elapsed.wrapping_mul(360) / period + n as i32 * 120;
        let sin = SinTable(angle);
        let x = sin * f64::from(radius);
        Ok([
            truncate_i32(f64::from(center[0]) + x * if right { 0.5 } else { -0.5 }),
            truncate_i32(f64::from(center[1]) - x * 29. * f64::from(0.01f32)),
            truncate_i32(f64::from(center[2]) + crate::global::math::CosTable(angle) * f64::from(radius)),
        ])
    }

    /// 671030、6711E0。中心取半身高，最大飞行高度、半径与周期由 SD 约束。
    fn orbit(
        &self,
        center: [i32; 3],
        height: i32,
        step: i32,
        elapsed: i32,
    ) -> ([i32; 3], i32, i32) {
        let height = (height / 2 + self.overhead).min(self.max_height);
        let radius = truncate_i32(f64::from(height) * self.tangent);
        let period = radius.wrapping_mul(self.max_round_time) / self.max_radius;
        let phase = if period > 0 {
            elapsed.wrapping_mul(360) / period
        } else {
            0
        };
        let angle = (phase + step).rem_euclid(360);
        let sin = SinTable(angle);
        (
            [
                GetAngleDistanceXPos(center[0], angle, radius, true),
                center[1] - truncate_i32(f64::from(radius) * sin * 29. * f64::from(-0.01f32)),
                center[2] + height,
            ],
            angle,
            period,
        )
    }
}

/// 672C9C…672CC8 在最后 300 毫秒前停止发起新一轮攻击，保留相等点。
fn raptor_attack_end(duration: i32) -> i32 {
    duration.wrapping_sub(300)
}

/// 670C90 返回有符号累计时钟。比较之前不能先将已用时间从总时长中扣掉。
fn raptor_attack_time(duration: i32, elapsed: i32) -> bool {
    elapsed <= raptor_attack_end(duration)
}

impl Form {
    /// 672780、672910 过滤已由其他编队追击的受体，按 +240 当前 HP 降序插入等价的候选表。
    fn available(&self, w: &ObjectWorld, owner: Identity, pos: [i32; 3], radius: i32) -> Vec<i32> {
        let mut targets = w.wave_targets(owner, pos, radius, i32::MAX, false);
        targets.reverse();
        targets.sort_by_key(|(c, _)| std::cmp::Reverse(c.hp));
        targets
            .into_iter()
            .filter_map(|(c, _)| c.network.map(packed))
            .filter(|&key| {
                !self.children.iter().any(|&id| {
                    object(w, id).is_some_and(|o| {
                        let (state, arg, _) = o.g_phase();
                        state == g::ATTACKING && arg == Some(key)
                    })
                })
            })
            .take(3)
            .collect()
    }

    /// 671440、672780。按候选对象的当前体力排序，两个连续的子件分到同一个目标。
    pub(super) fn toggle(
        &mut self,
        w: &mut ObjectWorld,
        owner: Option<Identity>,
        pos: [i32; 3],
        now: i32,
    ) -> Result<()> {
        let Some(owner) = owner else { return Ok(()) };
        let Some(manager) = object(w, self.manager) else {
            return Ok(());
        };
        let Parameters::Raptor { radius, .. } = manager.g_parameters()? else {
            unreachable!()
        };
        let recall = self
            .children
            .iter()
            .any(|&id| object(w, id).is_some_and(|o| o.g_phase().0 == g::ATTACKING));
        let targets = if recall {
            vec![]
        } else {
            self.available(w, owner, pos, radius)
        };
        if !recall && targets.is_empty() {
            return Ok(());
        }
        let active = targets.len() * 2;
        for (i, &id) in self.children.iter().enumerate() {
            let Some(o) = object_mut(w, id) else { continue };
            if recall {
                o.g_command(g::IDLE, vec![], now)?;
            } else if let Some(&network) = targets.get(i / 2) {
                o.g_command(g::ATTACKING, vec![network], now)?;
            } else {
                // 672FE1 将留守者按剩余数量等分一圈。
                o.g_command(g::IDLE, vec![((i - active) * 360 / (6 - active)) as i32], now)?;
            }
        }
        Ok(())
    }

    /// 66EDA8、6700E6、6719DD 一次只注销当前管理者及其绑定子件。已射出的子弹保留独立寿命。
    fn remove(&self, w: &mut ObjectWorld) -> Result<()> {
        for id in self
            .children
            .iter()
            .copied()
            .chain(std::iter::once(self.manager))
        {
            if let Some(o) = object_mut(w, id) {
                o.destroy()?;
            }
        }
        Ok(())
    }

    /// 66F410 统一子件时钟，66FC00 在任一放电动画结束时让所有子件回到待机。
    fn thunder(
        &mut self,
        w: &mut ObjectWorld,
        geo: &Geometry,
        center: [i32; 3],
        right: bool,
        r: &mut CharacterRuntime,
        now: i32,
    ) -> Result<()> {
        let (state, argument, changed) = object(w, self.manager).unwrap().g_phase();
        let mut completed = false;
        if state == g::ATTACKING {
            self.rotation = changed.wrapping_sub(argument.context("missing G2 spin time")?);
        }
        for (i, &id) in self.children.iter().enumerate() {
            let Some(o) = object_mut(w, id) else { continue };
            let Parameters::Rotor { period, radius, .. } = o.g_parameters()? else {
                unreachable!()
            };
            if state == g::ASSEMBLING {
                let p = Geometry::rotor(center, right, period, radius, i, 0)?;
                o.g_transform(p, now, geo.thunder_move);
            } else if state != g::SWITCHING {
                let p = Geometry::rotor(
                    center,
                    right,
                    period,
                    radius,
                    i,
                    now.wrapping_sub(self.rotation),
                )?;
                o.g_follow(p, right, now, 0);
            }
            match state {
                g::IDLE => o.g_rotor(now),
                g::ATTACKING if o.g_charged() => {
                    o.g_state(g::ATTACKING, &[], now)?;
                    // 6709CF…670A0C 只给 ETC 8 的纵向比例取随机符号，本体攻击框不翻转。
                    let y = if r.damage.random_value() % 2 == 0 {
                        1.
                    } else {
                        -1.
                    };
                    o.attached
                        .last_mut()
                        .context("missing G2 Spark")?
                        .clock
                        .setImageRate([1., y]);
                }
                g::ATTACKING if o.g_phase().0 == g::ATTACKING => completed |= o.g_finished(),
                g::ASSEMBLING => completed |= now.wrapping_sub(changed) >= geo.thunder_move,
                g::SWITCHING => completed |= o.g_finished(),
                _ => {}
            }
        }
        let timer = self.charge.as_mut().unwrap();
        if completed && self.children.len() == 3 {
            self.joint = true;
            if matches!(state, g::ASSEMBLING | g::SWITCHING) {
                self.rotation = now;
            }
            timer.reset();
            object_mut(w, self.manager).unwrap().g_state(g::IDLE, &[], now)?;
            for &id in &self.children {
                if let Some(o) = object_mut(w, id) {
                    o.g_state(g::IDLE, &[], now)?;
                }
            }
        } else if state == g::IDLE && IsMyControlObject(r) && timer.isOnEvent(now) {
            // 66FF87…66FFD8 用 S1、三次、计划周期、非立即启动，在状态 2 的首次检查建立起点。
            if let Some(&id) = self.children.get((timer.count() - 1) as usize)
                && let Some(o) = object_mut(w, id)
            {
                o.g_charge(now)?;
            }
        }
        Ok(())
    }

    /// 672D0C 偶数台核对登记目标并触发配对召回，离场的受体不保留待处理的直接命中。
    fn drones(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        geo: &Geometry,
        now: i32,
    ) -> Result<()> {
        let elapsed = now.wrapping_sub(self.started);
        let Parameters::Raptor { radius, .. } = object(w, self.manager).unwrap().g_parameters()?
        else {
            unreachable!()
        };
        if !self.joint && self.children.len() == 6 && elapsed >= geo.transform_time {
            self.joint = true;
            object_mut(w, self.manager).unwrap().g_state(g::IDLE, &[], now)?;
        }
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        for (i, &id) in self.children.iter().enumerate() {
            let Some(o) = object(w, id) else { continue };
            let (state, arg, changed) = o.g_phase();
            let target = arg
                .filter(|_| state == g::ATTACKING)
                .and_then(|identity| {
                    w.action_scene()
                        .iter()
                        .find(|c| c.alive && c.network.map(packed) == Some(identity))
                })
                .filter(|c| {
                    crate::global::motion::GetDistanceObject(r.position(), c.position, false)
                        <= radius
                })
                .and_then(|c| {
                    w.target_body_height(c.key)
                        .map(|height| (c.key, c.position, height))
                });
            if state == g::ATTACKING && target.is_none() && i % 2 == 0 && IsMyControlObject(r) {
                // 672980 为失去目标的编队补选。无剩余受体时与留守机重新均分角度。
                let next = r.network_identity.and_then(|owner| {
                    self.available(w, owner, r.position(), radius)
                        .first()
                        .copied()
                });
                if let Some(next) = next {
                    for &child in &self.children[i..(i + 2).min(self.children.len())] {
                        if let Some(o) = object_mut(w, child) {
                            o.g_command(g::ATTACKING, vec![next], now)?;
                        }
                    }
                } else {
                    let idle = self
                        .children
                        .iter()
                        .enumerate()
                        .filter_map(|(n, &id)| {
                            ((n / 2 == i / 2) || object(w, id).is_some_and(|o| o.g_phase().0 == g::IDLE))
                                .then_some(id)
                        })
                        .collect::<Vec<_>>();
                    for (n, &id) in idle.iter().enumerate() {
                        if let Some(o) = object_mut(w, id) {
                            o.g_command(g::IDLE, vec![(n * 360 / idle.len()) as i32], now)?;
                        }
                    }
                }
                continue;
            }
            let (mut pos, height) = target.map_or((r.position(), r.height), |(_, p, h)| (p, h));
            pos[2] += height / 2;
            let angle = if state == g::ATTACKING {
                ((i / 2) * 60 + (i % 2) * 180) as i32
            } else {
                arg.unwrap_or(i as i32 * 60)
            };
            let (orbit, phase, period) = geo.orbit(
                pos,
                height,
                angle,
                if state == g::ATTACKING {
                    now.wrapping_sub(changed)
                } else {
                    elapsed
                },
            );
            let travel = if !o.g_in_transit() {
                0
            } else if state == g::ASSEMBLING {
                geo.transform_time
            } else {
                geo.move_time
            };
            let o = object_mut(w, id).unwrap();
            o.g_follow(orbit, right, now, travel);
            o.g_drone(
                now,
                travel,
                [phase, period],
                target.map(|(key, _, _)| (key, pos)),
                raptor_attack_time(self.duration, self.elapsed(now))
                    .then(|| raptor_attack_end(self.duration)),
                || r.damage.random_value(),
            )?;
        }
        Ok(())
    }

    /// 主对象收到解体状态后所有子件跟随。转换前保留旋雷者三点供捕食者成对读取。
    fn disassemble(
        &mut self,
        w: &mut ObjectWorld,
        geo: &Geometry,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        state: u8,
        changed: i32,
    ) -> Result<bool> {
        let now = r.resources.now_ms;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        if self.changing.is_none() {
            let new = match (self.skill, state) {
                (CORONA, g::CORONA_TO_THUNDER) | (RAPTOR, g::TO_OTHER) => THUNDER,
                (THUNDER | RAPTOR, g::TO_CORONA) => CORONA,
                _ => RAPTOR,
            };
            self.changing = Some(new);
            for &id in &self.children {
                if let Some(o) = object_mut(w, id) {
                    o.g_state(state, &[], now)?;
                }
            }
        }
        let travel = if self.skill == THUNDER {
            geo.thunder_move
        } else {
            geo.transform_time
        };
        if state == g::TO_CORONA || self.skill == RAPTOR && state == g::TO_OTHER {
            for (i, &id) in self.children.iter().enumerate() {
                let Some(o) = object_mut(w, id) else { continue };
                let destination = if state == g::TO_CORONA {
                    geo.center(CORONA, r.position(), right)
                } else {
                    let s = GetSkill(&r.skills, THUNDER).context("missing G2")?;
                    Geometry::rotor(
                        geo.center(THUNDER, r.position(), right),
                        right,
                        GetIntData(s, 3, Some(m)),
                        GetIntData(s, 4, Some(m)) / 2,
                        i / 2,
                        0,
                    )?
                };
                o.g_transform(destination, now, travel);
            }
        }
        Ok(match self.skill {
            CORONA => object(w, self.manager).is_some_and(|o| o.g_finished()),
            THUNDER if state == g::TO_OTHER => self
                .children
                .iter()
                .any(|&id| object(w, id).is_some_and(|o| o.g_finished())),
            THUNDER | RAPTOR => now.wrapping_sub(changed) >= travel,
            _ => unreachable!(),
        })
    }
}

impl GSeries {
    /// 66EB40、66FEE0、671850 共用所有者时钟。控制席决定出手、换形和注销，观察席只推进显示。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let Some(mut f) = self.active.take() else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let casting = GetState(&r.action) == CharacterState::Casting
            && r.casting
                .is_some_and(|c| c.item_style == CastingStyle::Normal && matches!(c.skill, CORONA..=RAPTOR));
        let g0 = GetState(&r.action).job::<crate::jobs::gunner::GunnerState>()
            == Some(crate::jobs::gunner::GunnerState::G0);
        // 713B7A 发出的旧主对象 05 优先于普通改装。观察席停在终点，等待每个实例的 17。
        if let Some(done) = f.g0_assembly(w, r.position(), right, now)? {
            if IsMyControlObject(r) && (done || r.hp.dead) {
                f.remove(w)?;
                self.clear(r);
            } else {
                self.active = Some(f);
            }
            return Ok(());
        }
        let Some(manager) = object_mut(w, f.manager) else {
            if self.expected.is_none() {
                self.clear(r);
            }
            return Ok(());
        };
        let (phase, _, changed) = manager.g_phase();
        let transform = matches!(
            (f.skill, phase),
            (CORONA, g::CORONA_TO_THUNDER | g::CORONA_TO_RAPTOR)
                | (THUNDER | RAPTOR, g::TO_CORONA | g::TO_OTHER)
        );
        if IsMyControlObject(r)
            && (r.hp.dead || (!transform && !casting && !g0 && f.elapsed(now) >= f.duration))
        {
            f.remove(w)?;
            self.clear(r);
            return Ok(());
        }
        if transform {
            if f.disassemble(w, &self.geometry, r, m, phase, changed)? && IsMyControlObject(r) {
                let next = f.changing.unwrap();
                let points = if f.skill == THUNDER && next == RAPTOR && f.children.len() == 3 {
                    Some(std::array::from_fn(|i| {
                        object(w, f.children[i]).map_or(r.position(), |o| o.position())
                    }))
                } else {
                    None
                };
                f.remove(w)?;
                self.create(
                    r,
                    m,
                    w,
                    next,
                    f.duration,
                    Some(f.skill),
                    f.elapsed(now),
                    points,
                )?;
                return Ok(());
            }
        } else {
            let center = self.geometry.center(f.skill, r.position(), right);
            manager.g_follow(center, right, now, 0);
            match manager.g_parameters()? {
                Parameters::Corona {
                    count, interval, ..
                } => {
                    if !f.joint && manager.g_finished() {
                        f.joint = true;
                        manager.g_state(g::IDLE, &[], now)?;
                    } else if phase == g::ATTACKING && now.wrapping_sub(changed) >= 100 {
                        manager.g_state(g::IDLE, &[], now)?;
                    }
                    if f.joint
                        && IsMyControlObject(r)
                        && manager.g_phase().0 == g::IDLE
                        && f.due(now, count, interval)
                    {
                        manager.g_command(g::ATTACKING, vec![0], now)?;
                        f.last_shot = Some(now);
                        let packet = self.bullet(r, m, manager.g_muzzle_position(), right)?;
                        manager.g_shot_delivered();
                        if w.permits_creation(r.network_identity.map(Key::Character), g::CORONA_BULLET) {
                            w.skill_motion(
                                self.definitions[1].clone(),
                                self.particle.clone(),
                                packet,
                                now,
                                false,
                            )?;
                        }
                    }
                }
                Parameters::Thunder { .. } => {
                    f.thunder(w, &self.geometry, center, right, r, now)?
                }
                Parameters::Raptor { .. } => f.drones(r, w, &self.geometry, now)?,
                _ => anyhow::bail!("unexpected G-series manager"),
            }
        }
        if IsMyControlObject(r)
            && !g0
            && !r.hp.dead
            && f.ready(w)
            && let Some(s) = r.skills.skills.get_mut(&f.skill)
        {
            s.setCommandEnable(true, &mut r.checker)?;
        }
        self.active = Some(f);
        Ok(())
    }
}

#[cfg(test)]
include!("objects_test.rs");
