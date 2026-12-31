//! 7CE4D0、7CF1D0。登场、飞入、绕行与指向自爆分用 17…20，瞄准信息由控制者下发。
use crate::global::animation::IsEnd;
use crate::global::motion::GetUniformVelocity;
use super::*;
use crate::{
    numeric::{degree_sin_cos, truncate_i32},
    random::interpolate_curve,
};
use dnf_protocol::peer::SetStatePacket;

/// 43F720 对两个整数端点只作一次浮点插值。
fn lerp(a: i32, b: i32, t: i32, total: i32) -> i32 {
    GetUniformVelocity(a as f32, b as f32, t, total)
}
/// 4A60D0→7CF630 的结果是世界角，朝向判断在 7CE2C0 进行。
fn bearing([x, y, _]: [i32; 3], to: [i32; 3]) -> i32 {
    let dx = f64::from(to[0] - x);
    let dy = f64::from(to[1] - y) * 100. / 29.;
    // D23808 为负角度倍率，4A6111 再从 360 减掉所得整数。
    truncate_i32(crate::global::math::ToDegree(crate::global::math::Atan2(dy, dx))).rem_euclid(360)
}
/// 4A6AD0 与 4A6B00 在乘纵深百分比前就截断两个分量。
fn radial([x, y, _]: [i32; 3], angle: i32, r: i32, z: i32) -> [i32; 3] {
    let (s, c) = degree_sin_cos(angle);
    [
        x + truncate_i32(c * f64::from(r)),
        y + truncate_i32(s * f64::from(r)) * 29 / 100,
        z,
    ]
}
/// 7CF329…7CF3CA 先按世界角偏移枪口，再按面向把弹道旋转写成局部角。
pub(super) fn muzzle(pos: [i32; 3], angle: i32, right: bool) -> ([i32; 3], i32) {
    (
        radial(pos, angle, 20, pos[2] - 2),
        if right { angle } else { 180 - angle },
    )
}
/// 7CE2DC…7CE377 用 23、68、90、292、337 划分机身的五个方向槽。
pub(super) fn sector(angle: i32) -> (bool, usize) {
    let right = !(90..270).contains(&angle);
    let local = if right { angle } else { (540 - angle) % 360 };
    let slot = match local {
        24..=68 => 3,
        69..=90 => 4,
        91..=292 => 0,
        293..=337 => 1,
        _ => 2,
    };
    (right, slot)
}
#[derive(Clone, Copy)]
enum FlightPhase {
    Appear,
    Approach {
        near: bool,
        travel: Option<i32>,
    },
    Circle {
        base: i32,
        turn: i32,
        start: i32,
        end: i32,
    },
}

pub(super) struct Patrol {
    phase: FlightPhase,
    origin: [i32; 3],
    since: i32,
    target: Option<i32>,
    height: Option<i32>,
    heading: i32,
    velocity: i32,
    first_weight: i32,
    cycle: i32,
    shots: i32,
    fire: IntervalTimer,
    search: IntervalTimer,
}
impl Patrol {
    /// 7CE1D0 两只时钟分别复查目标、检查射击。S5 是一轮飞过与转向的总时间。
    pub(super) fn new(
        settings: &crate::passive_object::mechanic_air::Settings,
        origin: [i32; 3],
        cycle: i32,
        shots: i32,
        now: i32,
    ) -> Self {
        Self {
            phase: FlightPhase::Appear,
            origin,
            since: now,
            target: None,
            height: None,
            heading: -1,
            velocity: settings.velocity,
            first_weight: settings.target_rate,
            cycle,
            shots,
            fire: IntervalTimer::new(settings.attack_term, 0, false, true),
            search: IntervalTimer::new(250, -1, true, false),
        }
    }

    /// 6829FA→7CF140 自爆取正在跟踪的敌人。没有敌人时以本机三轴为准且不另加延迟。
    pub(super) fn finish(
        &self,
        m: &Monster,
        p: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        factory: [i32; 3],
        limit: i32,
        speed: i32,
        now: i32,
    ) -> Result<command::Strike> {
        let tracked = self.target.and_then(|id| {
            m.sparrow_target(p, party, apcs, Some(id), factory, limit, self.first_weight)
        });
        let mut to = tracked.map_or_else(|| m.position(), |(_, pos, _)| pos);
        let delay = if tracked.is_some() {
            (p.runtime.damage.random_value() % 500) as i32
        } else {
            0
        };
        to[0] += (p.runtime.damage.random_value() % 30) as i32 - 15;
        to[1] += (p.runtime.damage.random_value() % 20) as i32 - 10;
        command::Strike::sparrow(m.position(), to, now, speed, m.movement_rate(), delay)
    }

    /// 408890 的组合标识高位是网络号。7CEEF0 的空参数表示返回工厂，7CEFA0 的第二项为有符号转角。
    pub(super) fn packet(&self, [network_id, object_id]: [u16; 2]) -> SetStatePacket {
        let (state, arguments) = match self.phase {
            FlightPhase::Appear => (17, vec![]),
            FlightPhase::Approach { near, .. } => (
                18,
                self.target
                    .map_or_else(Vec::new, |target| vec![target, i32::from(near)]),
            ),
            FlightPhase::Circle { base, turn, .. } => (19, vec![base, turn]),
        };
        SetStatePacket {
            network_id,
            object_id,
            state,
            arguments,
        }
    }

    /// 7CEB87、7CECC2。进入 18 后由两席同一更新入口采样目标位置和高度，不发送本地对象地址。
    pub(super) fn receive(&mut self, p: &SetStatePacket, pos: [i32; 3], now: i32) -> bool {
        match (p.state, p.arguments.as_slice()) {
            (17, []) => return matches!(self.phase, FlightPhase::Appear),
            (18, &[id, n]) if matches!(n, 0 | 1) => {
                self.approach(Some(id), n == 1, pos, now);
            }
            (18, []) => self.approach(None, false, pos, now),
            (19, &[a, t]) if (0..360).contains(&a) && (20..30).contains(&t.saturating_abs()) => {
                if matches!(self.phase,FlightPhase::Circle{base,turn,..} if base==a && turn==t)
                    && self.since == now
                {
                    return false;
                }
                self.circle(a, t, pos, now);
            }
            _ => return false,
        }
        true
    }
    /// 7CEC46…7CECB7 保存飞行起点，到目标小于 150 时直达。
    fn approach(&mut self, target: Option<i32>, near: bool, pos: [i32; 3], now: i32) {
        self.target = target;
        self.phase = FlightPhase::Approach { near, travel: None };
        self.height = None;
        self.origin = pos;
        self.since = now;
    }

    /// 7CED10…7CEDB6 切入靶区。首次从中心出发仅用半段，返航或工厂盘旋不允许射击。
    fn circle(&mut self, base: i32, turn: i32, pos: [i32; 3], now: i32) {
        let direct = matches!(
            self.phase,
            FlightPhase::Appear | FlightPhase::Approach { near: true, .. }
        );
        let across = truncate_i32(f64::from(self.cycle) * f64::from(0.7_f32));
        let start = if direct { across / 2 } else { across };
        self.phase = FlightPhase::Circle {
            base,
            turn,
            start,
            end: start + self.cycle - across,
        };
        self.origin = pos;
        self.since = now;
        self.height = None;
        self.fire.setEventMaxCount(if direct || self.target.is_none() {
            0
        } else {
            self.shots
        });
        self.fire.reset();
    }

    /// 7CE2C0 转向跨过分档时才切换主层。同一机身不因每帧角度变化重启动画。
    fn orient(&mut self, m: &mut Monster, angle: i32, now: i32) -> Result<usize> {
        self.heading = angle.rem_euclid(360);
        let (right, slot) = sector(self.heading);
        m.right = right;
        if m.attack_motion.extra != Some(1 + slot) {
            m.set_extra(1 + slot, now, &mut vec![])?;
        }
        Ok(slot)
    }

    /// 7CF1D0 只有控制者请求新航段。两席复用状态时钟和 7CE4D0 的三轴采样。
    pub(super) fn advance(
        &mut self,
        m: &mut Monster,
        p: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
        factory: [i32; 3],
        range: [i32; 2],
        gun: &Projectile,
        pitch: i32,
        damage: i32,
        now: i32,
    ) -> Result<()> {
        let elapsed = now.wrapping_sub(self.since).max(0);
        let appearing = matches!(self.phase, FlightPhase::Appear);
        if appearing {
            let total = m.animation.clip.duration_ms();
            m.set_attack_position([
                self.origin[0],
                self.origin[1],
                self.origin[2] + lerp(0, 120, elapsed, total),
            ]);
            if !IsEnd(&m.animation) || !party.controller {
                return Ok(());
            }
        }
        let mut current = self.target.and_then(|id| {
            m.sparrow_target(
                p,
                party,
                apcs,
                Some(id),
                factory,
                range[1],
                self.first_weight,
            )
        });
        if party.controller
            && (appearing
                || self.target.is_some() && current.is_none()
                || self.target.is_none() && self.search.isOnEvent(now))
        {
            current = m.sparrow_target(p, party, apcs, None, factory, range[0], self.first_weight);
            if current.is_some() || self.target.is_some() {
                let near =
                    current.is_some_and(|(_, pos, _)| crate::global::motion::GetDistanceObject(m.position(), pos, false) < 150);
                self.approach(current.map(|v| v.0), near, m.position(), now);
                m.state_changed = true;
                return Ok(());
            }
        }
        let (to, height) = match current {
            Some((_, to, h)) => (to, to[2] + h + 50),
            None if self.target.is_none() => (factory, factory[2] + 150),
            None => return Ok(()),
        };
        match self.phase {
            FlightPhase::Appear => self.heading = (p.runtime.damage.random_value() % 360) as i32,
            FlightPhase::Approach { near, travel } => {
                let distance = crate::global::motion::GetDistanceObject(self.origin, to, false);
                let travel = if let Some(t) = travel {
                    t
                } else {
                    let rate = m.movement_rate();
                    anyhow::ensure!(
                        self.velocity > 0 && rate > 0,
                        "invalid Sparrow flight speed"
                    );
                    let t = (i64::from(if near { distance } else { distance - 150 }) * 1_000_000
                        / i64::from(self.velocity)
                        / i64::from(rate)) as i32;
                    self.phase = FlightPhase::Approach {
                        near,
                        travel: Some(t),
                    };
                    self.orient(m, bearing(self.origin, to), now)?;
                    self.height = Some(height);
                    t
                };
                let mut goal = to;
                if !near {
                    for i in 0..2 {
                        goal[i] = lerp(self.origin[i], to[i], distance - 150, distance);
                    }
                }
                goal[2] = self.height.unwrap();
                m.set_attack_position(std::array::from_fn(|i| {
                    lerp(self.origin[i], goal[i], elapsed, travel)
                }));
                if elapsed < travel || !party.controller {
                    return Ok(());
                }
            }
            FlightPhase::Circle {
                base,
                turn,
                start,
                end,
            } => {
                let (angle, r, z, yaw) = if elapsed <= start {
                    let from = if start == truncate_i32(f64::from(self.cycle) * f64::from(0.7_f32))
                    {
                        -150
                    } else {
                        0
                    };
                    (base, lerp(from, 150, elapsed, start), self.origin[2], base)
                } else {
                    if self.height.is_none() {
                        self.height = Some(height);
                        m.native.sounds.push("STINGER_DROP");
                    }
                    let t = elapsed - start;
                    let duration = end - start;
                    let half = duration / 2;
                    let lift = if t <= half {
                        interpolate_curve(0., 50., t, half, true)
                    } else {
                        interpolate_curve(50., 0., t - half, half, false)
                    };
                    (
                        base + lerp(0, turn, t, duration),
                        150 + truncate_i32(lift),
                        lerp(self.origin[2], self.height.unwrap(), t, duration),
                        lerp(base, base + turn + 180 * turn.signum(), t, duration),
                    )
                };
                m.set_attack_position(radial(to, angle, r, z));
                let slot = self.orient(m, yaw, now)?;
                if self.fire.isOnEvent(elapsed) {
                    if self.fire.count() == 1 {
                        m.native_layer(6 + slot, 1, [0; 2], now)?;
                    }
                    m.native.sounds.push("R_SPARROW_ATK");
                    let (pos, yaw) = muzzle(m.position(), self.heading, m.right);
                    m.fire_air(p, party, now, gun, pos, [yaw, pitch], damage)?;
                }
                if elapsed < end || !party.controller {
                    return Ok(());
                }
            }
        }
        let step = (p.runtime.damage.random_value() % 10) as i32 + 20;
        let turn = if p.runtime.damage.random_value() % 2 != 0 {
            -step
        } else {
            step
        };
        self.circle(self.heading, turn, m.position(), now);
        m.state_changed = true;
        Ok(())
    }
}

/// 逐度与原 7CE2C0 的完整分档比对。另比对 7CF630 中 29% 的纵深修正和左右枪口。
#[test]
fn gunner_mechanic_air_sparrow_sector() -> Result<()> {
    let data: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../docs/pvf-script/evidence/gunner-mechanic-air.json"
    ))?;
    let sample = &data["sparrow"];
    let mut sectors = vec![];
    for angle in 0..360 {
        let (right, slot) = sector(angle);
        if angle == 0 || sector(angle - 1) != (right, slot) {
            sectors.push([angle, i32::from(right), slot as i32]);
        }
    }
    assert_eq!(serde_json::to_value(sectors)?, sample["sectors"]);
    let bearings: Vec<[i32; 3]> = serde_json::from_value(sample["bearings"].clone())?;
    for [x, y, expected] in bearings {
        assert_eq!(bearing([0; 3], [x, y, 0]), expected);
    }
    assert_eq!(muzzle([227, 310, 100], 180, false), ([207, 310, 98], 0));
    assert_eq!(muzzle([227, 310, 100], 0, true), ([247, 310, 98], 0));
    Ok(())
}
