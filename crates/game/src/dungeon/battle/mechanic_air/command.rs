//! 7087D9、708863。两类升空机械的指向引爆分别进入 18 和 20。
use super::*;
use dnf_protocol::peer::SetStatePacket;

// 05 的同号状态按机械类别分派，风暴的警告与僚机登场独立。
const TEMPESTER_WARNING: u8 = FIRST_CUSTOM_STATE;
const TEMPESTER_DASH: u8 = 18;
const DROP_HEAL: u8 = 19;

pub(super) struct Strike {
    origin: [i32; 3],
    target: [i32; 3],
    start: i32,
    travel: i32,
    delay: i32,
    state: u8,
}
impl Strike {
    /// 7D0350、7D03B6 三轴各取距离除以速度，最长一轴决定总时长，下限一百毫秒。
    pub(super) fn tempester(
        origin: [i32; 3],
        target: [i32; 3],
        now: i32,
        speed: i32,
    ) -> Result<Self> {
        let rates = [speed, (f64::from(speed) * 0.7) as i32, speed];
        anyhow::ensure!(rates.iter().all(|&v| v > 0), "invalid Tempester velocity");
        let travel = (0..3).fold(100, |t, i| {
            t.max((target[i] - origin[i]).abs() * 1000 / rates[i])
        });
        Ok(Self {
            origin,
            target,
            start: now,
            travel,
            delay: 0,
            state: TEMPESTER_DASH,
        })
    }
    /// 7CEE24 取 4A6CE0 平面距离，读取 gunner.sd 后再除移动能力值。第四项只加到到达时刻。
    pub(super) fn sparrow(
        origin: [i32; 3],
        target: [i32; 3],
        now: i32,
        speed: i32,
        rate: i32,
        delay: i32,
    ) -> Result<Self> {
        anyhow::ensure!(speed > 0 && rate > 0, "invalid Sparrow velocity");
        let travel = (i64::from(crate::global::motion::GetDistanceObject(origin, target, false)) * 1_000_000
            / i64::from(speed)
            / i64::from(rate)) as i32;
        Ok(Self {
            origin,
            target,
            start: now,
            travel,
            delay,
            state: sparrow::STRIKE,
        })
    }
    /// 7D1BA5 和 7CF43D 只在飞行时间结束后交给 15h 发布者。
    pub(super) fn advance(&self, m: &mut Monster, now: i32) -> bool {
        let age = now.wrapping_sub(self.start).max(0);
        // 7CE850 以含散布延迟的 +308C 为插值分母。
        let total = self.travel + self.delay;
        let elapsed = age.min(total);
        let point = if total == 0 {
            self.target
        } else {
            std::array::from_fn(|i| {
                let delta = i64::from(self.target[i] - self.origin[i]);
                self.origin[i] + (delta * i64::from(elapsed) / i64::from(total)) as i32
            })
        };
        m.right = self.target[0] >= self.origin[0];
        m.set_attack_position(point);
        age >= self.travel + self.delay
    }
}
impl Monster {
    /// 7087BA 与 708819 之前已核实来源。未提供目标时两类飞行器都不执行原地引爆。
    pub(in crate::dungeon::battle) fn command_air_unit(
        &mut self,
        point: [i32; 2],
        sparrows: &mut i32,
        now: i32,
        mut draw: impl FnMut() -> u32,
        controller: bool,
    ) -> Result<bool> {
        if self.hp <= 0 || self.acknowledged || point.contains(&65535) {
            return Ok(false);
        }
        let Some(machine) = self.air_machine.as_deref() else {
            return Ok(false);
        };
        if machine.child.is_some() || machine.strike.is_some() {
            return Ok(false);
        }
        match &machine.body {
            Body::Tempester { .. } => {
                // 7CF6F0 两端都写 +30E0 和 +30E4，7D1C18 对任一轴为零的指令不发动冲刺。
                if let Body::Tempester { order, .. } = &mut self.air_machine.as_mut().unwrap().body
                {
                    *order = (!point.contains(&0)).then_some(point);
                }
            }
            Body::Sparrow { speed, .. } if *sparrows > 0 => {
                // 708840 与 708868 在 7CF060 之外。控制席独占的只有坐标散布和状态二十。
                let delay = (draw() % 500) as i32;
                *sparrows -= 1;
                if !controller {
                    return Ok(true);
                }
                let target = [
                    point[0] + (draw() % 30) as i32 - 15,
                    point[1] + (draw() % 20) as i32 - 10,
                    10,
                ];
                self.start_air_strike(
                    Strike::sparrow(
                        self.position(),
                        target,
                        now,
                        *speed,
                        self.movement_rate(),
                        delay,
                    )?,
                    now,
                )?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    /// 7D1C0E 在本体还未执行指定坐标的冲刺时消费两轴。控制者发生变化时沿用已登记的坐标。
    pub(super) fn dispatch_tempester_order(&mut self, now: i32) -> Result<()> {
        let Some(machine) = self.air_machine.as_deref() else {
            return Ok(());
        };
        if machine.child.is_some() || machine.strike.is_some() {
            return Ok(());
        }
        if let Body::Tempester {
            order: Some([x, y]),
            skill,
            ..
        } = &machine.body
        {
            let strike = Strike::tempester(self.position(), [*x, *y, 0], now, skill.distance)?;
            self.start_air_strike(strike, now)?;
        }
        Ok(())
    }

    /// 7D1C41、7CF10D 的状态由对象自身发送，拦截机只在控制端抽取散布。
    fn start_air_strike(&mut self, strike: Strike, now: i32) -> Result<()> {
        if strike.state == TEMPESTER_DASH {
            self.tempester_rush(now)?;
            if let Body::Tempester { rush, .. } = &mut self.air_machine.as_mut().unwrap().body {
                rush.phase = Phase::Dash;
            }
        }
        self.air_machine.as_mut().unwrap().strike = Some(strike);
        self.state_changed = true;
        Ok(())
    }
    /// 05 的状态十八没有额外参数。状态二十保留经散布的目标坐标和延迟，控制权移交也不再抽签。
    pub(in crate::dungeon::battle) fn air_state(&self) -> Option<SetStatePacket> {
        let m = self.air_machine.as_ref()?;
        if self.hp <= 0 || m.child.is_some() {
            return None;
        }
        if let Body::Tempester { rush, .. } = &m.body
            && let Phase::Warning(_) = rush.phase
        {
            let [network_id, object_id] = self.identity();
            return Some(SetStatePacket {
                network_id,
                object_id,
                state: TEMPESTER_WARNING,
                arguments: vec![],
            });
        }
        if matches!(
            &m.body,
            Body::Dropped {
                extra: super::drop::Extra::Heal { casting: true, .. },
                ..
            }
        ) {
            let [network_id, object_id] = self.identity();
            return Some(SetStatePacket {
                network_id,
                object_id,
                state: DROP_HEAL,
                arguments: vec![],
            });
        }
        if let Body::Sparrow { patrol, .. } = &m.body
            && m.strike.is_none()
        {
            return Some(patrol.packet(self.identity()));
        }
        let s = m.strike.as_ref()?;
        let [network_id, object_id] = self.identity();
        let arguments = if s.state == sparrow::STRIKE {
            vec![s.target[0], s.target[1], s.target[2], s.delay]
        } else {
            vec![]
        };
        Some(SetStatePacket {
            network_id,
            object_id,
            state: s.state,
            arguments,
        })
    }
    /// 944F0D 只读来源匹配且四项完整的僚机指令，风暴另由同一房间的 04 校正运动。
    pub(in crate::dungeon::battle) fn receive_air_state(
        &mut self,
        p: &SetStatePacket,
        map: &CNRDMap,
        now: i32,
    ) -> Result<Option<bool>> {
        let Some(machine) = self.air_machine.as_deref() else {
            return Ok(None);
        };
        if matches!(&machine.body, Body::Sparrow { .. }) && (sparrow::APPEAR..=sparrow::CIRCLE).contains(&p.state) {
            if self.hp <= 0 || machine.strike.is_some() || machine.child.is_some() {
                return Ok(Some(false));
            }
            let pos = self.position();
            if let Body::Sparrow { patrol, .. } = &mut self.air_machine.as_mut().unwrap().body {
                return Ok(Some(patrol.receive(p, pos, now)));
            }
            return Ok(Some(false));
        }
        let strike = match (&machine.body, p.state, p.arguments.as_slice()) {
            (
                Body::Dropped {
                    extra: super::drop::Extra::Heal { casting: false, .. },
                    ..
                },
                DROP_HEAL,
                [],
            ) if self.hp > 0 => {
                self.set_extra(4, now, &mut vec![])?;
                if let Body::Dropped {
                    extra: super::drop::Extra::Heal { casting, .. },
                    ..
                } = &mut self.air_machine.as_mut().unwrap().body
                {
                    *casting = true;
                }
                return Ok(Some(true));
            }
            (Body::Dropped { .. }, DROP_HEAL, _) => return Ok(Some(false)),
            (Body::Sparrow { speed, .. }, sparrow::STRIKE, &[x, y, z, delay])
                if (-15..map.columns() as i32 * 16 + 15).contains(&x)
                    && (-10..map.rows() as i32 * 12 + 10).contains(&y)
                    && (0..=i32::from(i16::MAX)).contains(&z)
                    && (0..500).contains(&delay)
                    && self.hp > 0
                    && machine.strike.is_none() =>
            {
                Strike::sparrow(
                    self.position(),
                    [x, y, z],
                    now,
                    *speed,
                    self.movement_rate(),
                    delay,
                )?
            }
            (Body::Sparrow { .. }, sparrow::STRIKE, _) => return Ok(Some(false)),
            (Body::Tempester { rush, .. }, TEMPESTER_WARNING | TEMPESTER_DASH, [])
                if self.hp > 0 && machine.child.is_none() =>
            {
                let next = match (rush.phase, p.state) {
                    (Phase::Active, TEMPESTER_WARNING) => {
                        self.tempester_warning(now)?;
                        Phase::Warning(now)
                    }
                    (Phase::Active | Phase::Warning(_), TEMPESTER_DASH) => {
                        self.tempester_rush(now)?;
                        Phase::Dash
                    }
                    _ => return Ok(Some(false)),
                };
                if let Body::Tempester { rush, .. } = &mut self.air_machine.as_mut().unwrap().body {
                    rush.phase = next;
                }
                return Ok(Some(true));
            }
            (Body::Tempester { .. }, TEMPESTER_WARNING | TEMPESTER_DASH, _) => return Ok(Some(false)),
            _ => return Ok(None),
        };
        self.start_air_strike(strike, now)?;
        Ok(Some(true))
    }
}

impl Monster {
    /// 708717 和 708724 按 CNRobotRx78 的实际继承关系处理空投的五种机器人，共用 27 的速度修正。
    pub(in crate::dungeon::battle) fn command_drop(
        &mut self,
        point: [i32; 2],
        rate: i32,
        now: i32,
        _controller: bool,
    ) -> Result<()> {
        if self.hp > 0
            && !self.air_detonated()
            && let Some(machine) = self.air_machine.as_deref_mut()
            && let Body::Dropped { order, .. } = &mut machine.body
            && order.is_none()
        {
            *order = Some(mechanic::GroundOrder::runner(point, rate));
            if !point.contains(&0xffff) {
                self.set_native_ai_destination(point, now)?;
            }
        }
        Ok(())
    }
}
