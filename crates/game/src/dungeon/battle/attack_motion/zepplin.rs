//! EX 多尼尔 837420。机枪附层触发两枚独立 PTL，投弹槽则直接创建三枚 CNKagelBomb。
use super::*;
use crate::character::movement::MovementAxisParameters;
use crate::global::animation::{Rewind, SetAnimationCurrentTimeByFrame, SetfRotateAngle};
use dnf_protocol::peer::{MonsterMessagePacket, ObjectMessage};

// 8374CE 将上限写为 20，836642 和 836A27 用自增前的计数比较。
const LAST_ROUND: u8 = 20;
const MOUNTS: [(i32, [i32; 2]); 2] = [(100, [25, 5]), (-100, [32, -3])];

#[derive(Default)]
pub(super) struct Cannon {
    round: u8,
    latched: bool,
    entered: bool,
    drift: bool,
}

/// 8366A0 的往返步数同时控制 83695B 的转角和 836A01 的发射原点。
fn sweep(slot: usize, round: u8) -> i32 {
    if slot == 1 {
        i32::from(round.min(LAST_ROUND - round))
    } else {
        0
    }
}

/// 836490 复制 PTL 后只改 +50。每次发射分别登记两条，沿用 15h 的参数验证和已发射标记。
pub(in crate::dungeon::battle) fn projectiles(
    pvf: &Archive,
    slot: usize,
    out: &mut Vec<Throw>,
) -> Result<()> {
    let (id, path) = match slot {
        0 | 1 => (30018, "monster/zepplin/particle/bullet.ptl"),
        2 => (30019, "monster/zepplin/particle/bomb.ptl"),
        _ => return Ok(()),
    };
    let object = Projectile::load(pvf, id, path)?;
    let life = object
        .lifetime()
        .context("missing Zepplin particle lifetime")?;
    if slot == 2 {
        // 836540 对三次 +2CC 使用同一份 67h 字节的运动资料和方向 4。
        for x in [55, 0, -55] {
            out.push(Throw {
                reverse: Some(false),
                life,
                object: object.clone(),
                offset: [x, 0, 0],
                after_frame: 0,
                yaw: 0,
            });
        }
    } else {
        for round in 0..=LAST_ROUND {
            let step = sweep(slot, round);
            let mut p = object.parameters().clone();
            p.rotation[1] -= 10 * step;
            for [x, y, z] in [[65, 10, -44], [72, -10, -37]] {
                out.push(Throw {
                    reverse: Some(false),
                    life,
                    object: object.with_parameters(p.clone()),
                    offset: [x - 9 * step, y, z],
                    after_frame: usize::from(round),
                    yaw: 0,
                });
            }
        }
    }
    Ok(())
}

impl Monster {
    /// 83746F 用 MOB 槽号区分两种扫射和投弹；只有前两槽接收 836380 的移动指令。
    pub(in crate::dungeon::battle) fn zepplin_firing(&self) -> bool {
        self.data.zepplin.as_ref().is_some_and(|d| d.cannon)
            && matches!(self.state, State::Attack(i) if self.data.skills[i].index <= 1)
    }

    /// 837510 将火光定位到末帧，8361A0 另换前后炮管。两个同层节点使用不同的动画时钟。
    pub(in crate::dungeon::battle) fn enter_zepplin_cannon(&mut self, now: i32) -> Result<()> {
        if !self.data.zepplin.as_ref().is_some_and(|d| d.cannon) {
            return Ok(());
        }
        let firing = usize::from(self.zepplin_firing());
        for (side, (layer, offset)) in MOUNTS.into_iter().enumerate() {
            for slot in [8 + side, firing + 2 * side] {
                if slot < 4 && self.state == State::Down {
                    continue;
                }
                let m = self
                    .data
                    .extra_motion(slot)
                    .context("missing Zepplin cannon motion")?;
                if self
                    .attached
                    .iter()
                    .any(|(a, _)| Arc::ptr_eq(&a.clock.clip, &m.clip))
                {
                    continue;
                }
                let clip = m.clip.clone();
                self.native_layer(slot, layer, offset, now)?;
                let (a, _) = self
                    .attached
                    .iter_mut()
                    .find(|(a, _)| Arc::ptr_eq(&a.clock.clip, &clip))
                    .unwrap();
                let clock = &mut a.clock;
                clock.setSpeedRate(self.animation.speed_percent, now)?;
                clock.detach_on_finish = false;
                if slot >= 8 {
                    let last = GetAniFrameNumber(clock) as i32 - 1;
                    SetAnimationCurrentTimeByFrame(clock, last, now)?;
                    ProcAnimation(clock, now)?;
                }
            }
        }
        Ok(())
    }

    /// 836380 按两个 BYTE 选择轴及该轴上的方向。收到同帧的 04 时保留其已经积分的运动状态。
    pub(in crate::dungeon::battle) fn receive_zepplin_drift(&mut self, word: i32) -> Result<bool> {
        let Ok(word) = u16::try_from(word) else {
            return Ok(false);
        };
        let [axis, sign] = word.to_le_bytes();
        if axis > 1 || sign > 1 || !self.zepplin_firing() || self.attack_motion.cannon.drift {
            return Ok(false);
        }
        self.attack_motion.cannon.drift = true;
        if self.attack_motion.axes.is_none() {
            let direction = match (axis, sign) {
                (0, 0) => MovementDirection::Left,
                (0, _) => MovementDirection::Right,
                (_, 0) => MovementDirection::Up,
                _ => MovementDirection::Down,
            };
            let motion = MovementAxisParameters {
                straight_speed: 60,
                diagonal_speed: 60,
                acceleration: -12,
            }
            .resolve(direction, false, 1000);
            let mut physics = self.attack_physics();
            let axis = usize::from(axis);
            SetVelocity(&mut physics, axis, motion.velocity)?;
            physics.set_acceleration(axis, motion.acceleration)?;
            physics.stop_acceleration_at_zero_velocity(axis)?;
            self.attack_motion.axes = Some(physics.axes);
        }
        Ok(true)
    }

    /// 836280 只由控制席抽取。远端按 1D 的 0E 子命令恢复同一平移，不重抽方向。
    fn start_zepplin_drift(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
    ) -> Result<()> {
        if !party.controller || player.runtime.damage.random_value() % 100 >= 25 {
            return Ok(());
        }
        let fields = std::array::from_fn(|_| (player.runtime.damage.random_value() % 2) as u8);
        let word = i32::from(u16::from_le_bytes(fields));
        if self.receive_zepplin_drift(word)? && !party.others.is_empty() {
            party.summons.created.push(
                MonsterMessagePacket {
                    object: self.identity(),
                    controller: self.master().context("missing Zepplin controller")?,
                    command: 0x0e,
                    arguments: vec![word],
                }
                .message()?,
            );
        }
        Ok(())
    }

    /// 8368E0 给前后炮管和火光设置同一个弧度。836608、8369CC 只读取前炮管当前帧。
    fn zepplin_cannon_frame(&mut self, slot: usize, controller: bool, now: i32) -> Result<bool> {
        let step = sweep(slot, self.attack_motion.cannon.round);
        // E797A0 是原程序使用的双精度换算因子。
        let angle = (f64::from(-10 * step) * 0.01745328888888889) as f32;
        let front = &self.data.extra_motion(1).unwrap().clip;
        let mut frame = None;
        for (a, _) in &mut self.attached {
            if MOUNTS.iter().any(|&(layer, _)| a.layer == layer) {
                SetfRotateAngle(&mut a.clock, angle);
                if Arc::ptr_eq(&a.clock.clip, front) {
                    frame = GetAnimationFrameIndex(&a.clock);
                }
            }
        }
        let latch = &mut self.attack_motion.cannon.latched;
        let fire = !*latch && frame == Some(1);
        *latch = frame == Some(1);
        if fire {
            self.native.sounds.push("AIRSHIP_SHOOT");
        }
        if fire && controller {
            // 83651B 在两次发射之后重启附层。Rewind 会重置当前旋转，绘制时仍取本轮角度。
            for (a, _) in &mut self.attached {
                if [8, 9].into_iter().any(|s| {
                    self.data
                        .extra_motion(s)
                        .is_some_and(|m| Arc::ptr_eq(&m.clip, &a.clock.clip))
                }) {
                    Rewind(&mut a.clock, now)?;
                    ProcAnimation(&mut a.clock, now)?;
                    SetfRotateAngle(&mut a.clock, angle);
                }
            }
        }
        Ok(fire)
    }

    /// 8365F0、8369B0 按附层的实到帧发射。投弹和最后一轮机枪在归零状态之前交付 15h。
    pub(in crate::dungeon::battle) fn advance_zepplin_cannon(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
        dt: i32,
    ) -> Result<()> {
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        let slot = self.data.skills[i].index;
        if slot == 2 {
            if party.controller {
                if !party.others.is_empty() && self.state_changed {
                    party
                        .summons
                        .created
                        .push(ObjectMessage::State(self.state_packet()).message()?);
                }
                self.throw_at(player, party, i, now, 1)?;
                self.switch(State::Waiting, now)?;
            }
            return Ok(());
        }
        if !std::mem::replace(&mut self.attack_motion.cannon.entered, true) {
            self.start_zepplin_drift(player, party)?;
        }
        if self.attack_motion.axes.is_some() {
            let dt = dt.min(now.wrapping_sub(self.attack_motion.started).max(0));
            self.fly(
                map,
                if party.controller {
                    dt
                } else {
                    self.sync.motion_elapsed(now, dt)
                },
            )?;
        }
        let round = self.attack_motion.cannon.round;
        if round <= LAST_ROUND && self.zepplin_cannon_frame(slot, party.controller, now)? {
            self.attack_motion.cannon.round += 1;
            if party.controller {
                if round == LAST_ROUND && self.attack_motion.axes.is_some() {
                    self.publish_creation_motion(party, now);
                }
                self.throw_at(player, party, i, now, usize::from(round) + 1)?;
                if round == LAST_ROUND {
                    self.switch(State::Waiting, now)?;
                }
            }
        }
        Ok(())
    }
}
