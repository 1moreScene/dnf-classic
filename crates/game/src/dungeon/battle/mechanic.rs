//! CNRobotEz8 与 CNRobotExS 的时钟、附层和炮弹。爆炸交由 rx78 的共有 15h/17h 路径。
use crate::global::animation::{GetAnifRotateAngle, GetFrameStartTime, IsEnd, SetfRotateAngle};
use crate::global::motion::GetUniformVelocity;
use super::*;
use crate::{
    jobs::gunner::mechanic::robots::Model,
    particle_scene::GraphicSource,
    passive_object::{AimCone, AimTarget, EffectClip},
};
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket, passive_network};

/// 机械引爆指定坐标后，定时自爆者用此状态提交跳跃落点。
pub(super) const COUNTDOWN_JUMP: u8 = 18;

/// 5D44A0 的第 18 类附加，两个发射器拥有独立的开始时刻和结束条件。
pub(super) struct Robotics {
    pub(super) source: Option<[u16; 2]>,
    pub(super) value: [i32; 4],
    pub(super) added: bool,
    graphics: [Arc<GraphicSource>; 2],
    clocks: [Option<crate::particle::Emitter>; 2],
}

impl Monster {
    /// 5D4430 比较第一个能力值。相同能力在每帧重新收集时不补 HP、不重启发射器。
    pub(super) fn set_robotics(
        &mut self,
        source: Option<[u16; 2]>,
        value: [i32; 4],
        graphics: &[Arc<GraphicSource>; 2],
        now: i32,
    ) {
        if self.robotics.as_ref().is_some_and(|v| v.source == source && v.value == value) {
            return;
        }
        self.robotics = Some(Box::new(Robotics {
            source,
            value,
            added: true,
            graphics: graphics.clone(),
            clocks: std::array::from_fn(|_| Some(crate::particle::Emitter::new(now))),
        }));
        self.native.sounds.push("POWER_UP");
    }

    /// 5B3E4E…5B3F14 两份 PTL 只创建 ANI，已发出的粒子交给场景自然退场。
    pub(super) fn robotics_graphics(
        &mut self,
        scene: &mut crate::particle_scene::ParticleScene,
        now: i32,
    ) -> Result<()> {
        let pos = self.position();
        let Some(buff) = &mut self.robotics else {
            return Ok(());
        };
        for (source, slot) in buff.graphics.iter().zip(&mut buff.clocks) {
            if let Some(clock) = slot
                && !scene.emit_following(source, clock, pos, now, None)?
            {
                *slot = None;
            }
        }
        Ok(())
    }
}

pub(super) struct Viper {
    shot: Projectile,
    flash: EffectClip,
    pub(super) debris: Arc<GraphicSource>,
}

impl Viper {
    /// 7CA092 的 PTL 只提供弹道，7CA922 才指定实际的攻击物件。
    pub(super) fn load(a: &Archive) -> Result<Self> {
        Ok(Self {
            shot: Projectile::load(a, 22016, "monster/gunner/robot/particle/exs_bullet.ptl")?,
            flash: EffectClip::load(a, "monster/gunner/robot/exs_ani/shoot.ani")?,
            debris: crate::global::particle::CreateParticleCreater(a, "monster/gunner/robot/particle/exs_robotboom.ptl")?,
        })
    }
}

/// 7C9F65 每个实例有独立的连射计数，切到受伤状态不会重置出生时间。
#[derive(Default)]
pub(super) struct Clock {
    started: bool,
    warning: bool,
    remaining: Option<i32>,
    firing: bool,
    next: i32,
    burst: Option<crate::interval_timer::IntervalTimer>,
}

impl Monster {
    /// 7CADB0…7CAF93 只给同队前景绘制倒计时。最后半秒每 150 毫秒切换全零和空白。
    pub fn ez8_display(&self, local_team: u16) -> Option<[i32; 5]> {
        if self.info.monster_index != 60003 || self.team() != local_team || self.rx78_detonated() {
            return None;
        }
        let r = self.rx78.as_ref()?;
        let ms = r.timer.remaining.unwrap_or(r.skill?.lifetime);
        if ms <= 0 || ms < 500 && ms / 150 % 2 == 1 {
            return None;
        }
        let centis = (ms - 500).max(0) / 10;
        Some([
            centis / 1000 % 10,
            centis / 100 % 10,
            10,
            11 + centis / 10 % 10,
            11 + centis % 10,
        ])
    }

    /// 7CA040、7CA3C0 的主体和附层由同一份怪物 ETC 动作表提供。
    pub(super) fn enter_stationary_robot(&mut self, previous: State, now: i32) -> Result<()> {
        if self.info.monster_index == 60004 {
            self.native_layer(7, -1, [0; 2], now)?;
            self.native_layer(8, 2, [0; 2], now)?;
            let attack = matches!(self.state, State::Attack(_));
            if matches!(previous, State::Attack(_)) && !attack {
                self.native_layer(4, 1, [0, -49], now)?;
            }
            let cannon = match self.state {
                State::Attack(_) => 2,
                State::Damage => 3,
                _ => 1,
            };
            self.native_layer(cannon, -1, [0, -49], now)?;
            if attack {
                self.native_layer(5, 1, [0, -49], now)?;
                self.native_layer(6, 1, [0; 2], now)?;
            }
        }
        Ok(())
    }

    /// 7CB900 使用 16、17 声音组。7CBAF8 在剩余 600 毫秒时切到最后一个动作。
    pub(super) fn advance_stationary_robot(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
        remaining: i32,
        model: Model,
        viper: Option<&Viper>,
        clock: &mut Clock,
    ) -> Result<()> {
        match model {
            Model::Countdown { delayed } => {
                clock.remaining = Some(remaining);
                if !clock.started {
                    clock.started = true;
                    self.native
                        .sound_groups
                        .push((17, Some("ROBOT_CLICK_LOOP")));
                    if delayed {
                        self.native.sound_groups.push((16, Some("BOMB_READY_LOOP")));
                    }
                }
                if remaining <= 600 && !clock.warning {
                    clock.warning = true;
                    self.set_extra(1, now, &mut Vec::new())?;
                    self.native.sound_groups.push((17, None));
                    if delayed {
                        self.native.sound_groups.push((16, None));
                    }
                    self.native.sounds.push("ROBOT_CLICK_EX");
                } else if remaining <= 5500 && !clock.firing && !clock.warning {
                    clock.firing = true;
                    self.set_extra(0, now, &mut Vec::new())?;
                }
            }
            Model::Viper {
                bullet,
                interval,
                burst,
                rest,
                angles,
            } => {
                if !party.controller || !matches!(self.state, State::Waiting | State::Attack(_)) {
                    return Ok(());
                }
                // 7CAAAE 到期即进入状态 8，7CA621 没有仇恨目标仍以零俯仰射击。
                if matches!(self.state, State::Waiting) {
                    if clock.started && now.wrapping_sub(clock.next) < 0 {
                        return Ok(());
                    }
                    ensure!(!self.data.skills.is_empty(), "missing Viper attack motion");
                    self.switch(State::Attack(0), now)?;
                    clock.started = true;
                    clock.burst = Some(crate::interval_timer::IntervalTimer::new(
                        interval, burst, false, true,
                    ));
                }
                let timer = clock.burst.get_or_insert_with(|| {
                    crate::interval_timer::IntervalTimer::new(interval, burst, false, true)
                });
                if !timer.isOnEvent(now) {
                    return Ok(());
                }
                let viper = viper.context("missing Ex-S shot")?;
                let [x, y, z] = self.position();
                // 7CA5BF 的炮身俯仰与 4E43F0 的弹道微调分开计算。
                let pitch_deg = self
                    .live_target(player, party, apcs)
                    .map_or(0., |(_, target)| {
                        // E2DE4C + D8 → 4A6130，按两脚底的高度差和 X 轴绝对距离取俯仰。
                        let angle = (crate::global::math::Atan2(f64::from(target[2] - z), f64::from((target[0] - x).abs()))
                            * f64::from(f32::from_bits(0x42654ca3)))
                            as f32;
                        if angle < 45. { 0. } else { angle.min(80.) }
                    });
                let elevation = pitch_deg as i32;
                for (part, offset) in &mut self.attached {
                    if *offset == [0, -49] {
                        SetfRotateAngle(&mut part.clock, crate::global::math::ToRadian(pitch_deg));
                    }
                }
                let point = viper_muzzle([x, y, z], self.right, elevation);
                let pt = viper.shot.parameters();
                let range = pt.axes[0].first[0]
                    * viper.shot.lifetime().context("missing Ex-S PTL lifetime")?
                    / 1000;
                let targets = party
                    .before
                    .iter()
                    .chain(party.after)
                    .filter(|m| m.team() != self.team() && m.object_candidate().is_some())
                    .map(|m| AimTarget::bounds(m.position(), m.data.width, m.hit_height()))
                    .chain(
                        std::iter::once(&*player)
                            .chain(party.others.iter().copied())
                            .filter(|p| {
                                self.enemy_of_character(p, p.runtime.combat_team())
                            })
                            .filter_map(|p| AimTarget::character(&p.runtime)),
                    )
                    .chain(
                        apcs.iter()
                            .filter(|a| {
                                !a.acknowledged
                                    && !a.unsummoning()
                                    && self.enemy_of_character(&a.player, a.team)
                            })
                            .filter_map(|a| AimTarget::character(&a.player.runtime)),
                    )
                    .collect::<Vec<_>>();
                let (_, [yaw, pitch]) = crate::global::projectile::FindShootingTarget(
                    &targets,
                    &AimCone {
                        origin: point,
                        right: self.right,
                        base: [0, elevation],
                        limits: angles,
                        range,
                        size: [32, 20, 32],
                    },
                );
                let mut doc = pt.clone();
                doc.rotation[..2].copy_from_slice(&[yaw, pitch + elevation]);
                let projectile = viper.shot.with_parameters(doc);
                let mut origin = point;
                origin[1] -= 1;
                let handle = self.native_moving(
                    player,
                    party,
                    now,
                    &projectile,
                    origin,
                    self.right,
                    bullet,
                )?;
                let o = self
                    .objects
                    .instances
                    .iter_mut()
                    .find(|o| o.id == handle)
                    .context("missing Viper shot")?;
                o.configure_viper(bullet, doc_angle(yaw, pitch + elevation), now)?;
                self.native.sounds.push("G_MACHINEGUNA");
                let mut flash = viper.flash.CreateDrawOnlyObject(now, point, self.right)?;
                SetfRotateAngle(&mut flash.animation, crate::global::math::ToRadian(pitch_deg));
                self.objects.effects.push(flash);
                // 7CAB7D 数量用尽返回待机，7CA3F7 以最后一发时刻加 S2。
                if burst != -1 && timer.count() >= burst {
                    self.switch(State::Waiting, now)?;
                    clock.next = now.wrapping_add(rest);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// 7CA651…7CA74F 先加上主体坐标再截断，保留向左时非整像素的借位。
fn viper_muzzle([x, y, z]: [i32; 3], right: bool, elevation: i32) -> [i32; 3] {
    use crate::numeric::{degree_sin_cos, truncate_i32};
    let (sin, cos) = degree_sin_cos(elevation);
    let dx = f64::from((55. * cos) as f32) - 17. * sin;
    let world_x = if right {
        f64::from(x) + f64::from(dx as f32)
    } else {
        f64::from(x) - dx
    };
    let world_z = f64::from((f64::from(z + 49) + 17. * cos) as f32) + 55. * sin;
    [truncate_i32(world_x), y, truncate_i32(world_z)]
}

/// 676060 的射向由两轴的角度共同决定，主体和闪光层共用同一个旋转量。
pub(crate) fn doc_angle(yaw: i32, pitch: i32) -> f32 {
    crate::particle::screen_rotation([yaw as f32, pitch as f32])
}

impl Monster {
    /// 94500B 和 944F0D 已核实子弹，临时切换观察席只包住创建，不向本机发布队列回送。
    pub(super) fn receive_machine_projectile(
        &mut self,
        shot: &Projectile,
        p: &PassiveObjectPacket<ParticleMovement>,
        now: i32,
    ) -> Result<&mut crate::passive_object::PassiveObject> {
        let attack = self.attack_values();
        let [yaw, pitch, _] = p.motion.rotation.map(i32::from);
        let remote = std::mem::replace(&mut self.objects.remote, true);
        let result = shot.fire_at_level(
            &mut self.objects, now, p.motion.position, p.motion.right,
            shot.lifetime().unwrap_or(-1), [yaw, pitch], p.parameter,
        );
        let handle = result.map(|o| o.id);
        self.objects.remote = remote;
        let id = handle?;
        let o = self.objects.instances.iter_mut().find(|o| o.id == id)
            .context("missing peer machine projectile")?;
        o.receive_projectile(p.identity);
        o.inherit_monster(&attack);
        o.set_monster_creator(p.owner);
        Ok(o)
    }
}

impl Battle {
    /// 944F0D 只查找本席以外的原发射者。不同机体的自爆状态和枪口条件由对应调用方判断。
    pub(super) fn machine_shooter(
        &mut self, sender: u16, p: &PassiveObjectPacket<ParticleMovement>,
    ) -> Option<&mut Monster> {
        let seat = self.roster.members.iter().position(|v| *v == Some(sender))?;
        if sender == self.local_actor()
            || p.identity[0] != passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || self.summons.retired.contains(&p.identity)
            || p.secondary != [u16::MAX, 0]
            || !p.data.is_empty()
        {
            return None;
        }
        self.monsters.iter_mut().find(|m| {
            m.identity() == p.owner && m.master() == Some(sender) && !m.acknowledged && m.hp > 0
        })
    }

    /// 93CDB0 只覆盖对应 PTL 的平面角与俯仰角，逐项核对传入的运动参数。
    pub(super) fn machine_projectile(
        gun: &Projectile, p: &PassiveObjectPacket<ParticleMovement>,
    ) -> Result<Option<Projectile>> {
        let mut doc = gun.parameters().clone();
        let [yaw, pitch, _] = p.motion.rotation.map(i32::from);
        doc.rotation[..2].copy_from_slice(&[yaw, pitch]);
        let shot = gun.with_parameters(doc);
        let motion = shot.movement(p.motion.position, p.motion.right, shot.initial_yaw()?)?;
        Ok((motion == p.motion).then_some(shot))
    }

    /// 944F0D 用直接来源和发射席重放 15h 的完整 PTL，不再执行自动寻敌和发射。
    pub fn receive_viper(
        &mut self,
        sender: u16,
        p: &PassiveObjectPacket<ParticleMovement>,
        now: i32,
    ) -> Result<bool> {
        if p.index != 22016 {
            return Ok(false);
        }
        let Some(m) = self.machine_shooter(sender, p).filter(|m| !m.rx78_detonated()) else {
            return Ok(false);
        };
        let Some((v, Model::Viper { bullet, angles, .. })) = m.viper_shot() else {
            return Ok(false);
        };
        let [yaw, pitch, _] = p.motion.rotation.map(i32::from);
        let [x, y, z] = m.position();
        let [px, py, pz] = p.motion.position;
        if p.parameter != bullet
            || yaw.abs() > angles[0]
            || !(-angles[1]..=80 + angles[1]).contains(&pitch)
            || m.right != p.motion.right
            || x.abs_diff(px) > 55
            || py != y - 1
            || z.abs_diff(pz) > 49 + 55 + 17
        {
            return Ok(false);
        }
        let Some(elevation) = ((pitch - angles[1]).max(0)..=(pitch + angles[1]).min(80))
            .find(|&v| (v == 0 || v >= 45) && viper_muzzle([x, y, z], m.right, v) == [px, y, pz])
        else {
            return Ok(false);
        };
        let Some(shot) = Self::machine_projectile(&v.shot, p)? else {
            return Ok(false);
        };
        let mut flash = v.flash.CreateDrawOnlyObject(now, [px, py + 1, pz], m.right)?;
        SetfRotateAngle(&mut flash.animation, crate::global::math::ToRadian(elevation as f32));
        for (part, offset) in &mut m.attached {
            if *offset == [0, -49] {
                SetfRotateAngle(&mut part.clock, GetAnifRotateAngle(&flash.animation));
            }
        }
        let o = m.receive_machine_projectile(&shot, p, now)?;
        o.configure_viper(bullet, doc_angle(yaw, pitch), now)?;
        m.objects.effects.push(flash);
        m.native.sounds.push("G_MACHINEGUNA");
        Ok(true)
    }
}

/// 7086E0 的普通引爆、7CC070 的指定追击和 7CB4A0 的指定跳跃共享一次指令。
#[derive(Clone, Copy)]
pub(super) enum GroundOrder {
    Now,
    Run {
        point: [i32; 2],
        rate: i32,
    },
    Leap {
        point: [i32; 2],
        origin: [i32; 3],
        start: i32,
    },
}

impl GroundOrder {
    /// 7CB980 两席根据同一对起点和落点计算高度，包括原版的整数截断。
    fn leap_height(distance: i32) -> i32 {
        GetUniformVelocity(30., 150., distance.abs(), 320)
    }

    /// 7CC101 用 27 S0 缩放 +230 的现值，普通引爆不改移动倍率。
    pub(super) fn runner(point: [i32; 2], rate: i32) -> Self {
        if point.contains(&0xffff) {
            Self::Now
        } else {
            Self::Run { point, rate }
        }
    }

    /// 7CDEF6 按平面距离检查三十像素；7CB980 依次取第一、二、三帧前累计时间。
    pub(super) fn arrived(
        self,
        m: &mut Monster,
        map: &CNRDMap,
        now: i32,
        dt: i32,
        controller: bool,
    ) -> Result<bool> {
        use crate::{
            numeric::truncate_i32,
            random::interpolate_curve,
        };
        Ok(match self {
            Self::Now => true,
            Self::Run {
                point: [x, y],
                rate,
            } => {
                let to = [x, y, 0];
                if controller && crate::global::motion::GetDistanceObject(m.position(), to, true) > 30 {
                    let [px, py, _] = m.position();
                    let step = m.native_ai_mode.destination_step([px, py]);
                    m.move_to(
                        map,
                        Walk::Unobstructed {
                            step,
                            percent: rate,
                        },
                        dt,
                        now,
                    )?;
                }
                crate::global::motion::GetDistanceObject(m.position(), to, true) <= 30
            }
            Self::Leap {
                point: [x, y],
                origin: [ox, oy, _],
                start,
            } => {
                let [a, b, c] = [1, 2, 3].map(|i| GetFrameStartTime(&m.animation, i));
                let elapsed = now.wrapping_sub(start);
                if elapsed >= a && elapsed < c {
                    let height = Self::leap_height(x - ox);
                    let z = if elapsed < b {
                        interpolate_curve(0., height as f32, elapsed - a, b - a, true)
                    } else {
                        interpolate_curve(height as f32, 0., elapsed - b, c - b, false)
                    };
                    let delta = |v| GetUniformVelocity(0., v as f32, elapsed - a, c - a);
                    m.set_attack_position([
                        ox + delta(x - ox),
                        oy + delta(y - oy),
                        truncate_i32(z),
                    ]);
                } else if elapsed >= c {
                    m.set_attack_position([x, y, 0]);
                }
                IsEnd(&m.animation)
            }
        })
    }
}

impl Monster {
    /// 7CB980 的 04 校正限于 05 已登记的动作和本次抛物线最高点，不能让固定炮台升空。
    pub(super) fn countdown_height(&self, z: f32) -> bool {
        let Some(GroundOrder::Leap { point, origin, .. }) =
            self.rx78.as_ref().and_then(|r| r.order)
        else {
            return false;
        };
        let max = GroundOrder::leap_height(point[0] - origin[0]) as f32;
        !self.rx78_detonated() && (0.0..=max).contains(&z)
    }

    /// 7CB193 从 05 的状态十八读目标，在两端切换同一套 ETC 动作与方向。
    pub(super) fn begin_countdown_jump(
        &mut self,
        point: [i32; 2],
        now: i32,
        send: bool,
    ) -> Result<bool> {
        if self.info.monster_index != 60003
            || self.hp <= 0
            || self.rx78_detonated()
            || self.rx78.as_ref().is_none_or(|r| r.order.is_some())
        {
            return Ok(false);
        }
        let origin = self.position();
        self.right = point[0] > origin[0];
        self.set_extra(1, now, &mut Vec::new())?;
        self.rx78.as_mut().unwrap().order = Some(GroundOrder::Leap {
            point,
            origin,
            start: now,
        });
        self.state_changed = send;
        Ok(true)
    }

    /// 7086E0 校验所有者后，7CB4BE 仅让控制席为 Ez-8 选择落点并发送状态。
    pub(super) fn command_ground_robot(
        &mut self,
        point: [i32; 2],
        rate: i32,
        now: i32,
        controller: bool,
    ) -> Result<()> {
        if self.rx78_detonated() || self.rx78.as_ref().is_none_or(|r| r.order.is_some()) {
            return Ok(());
        }
        match self.info.monster_index {
            60002 => {
                if !point.contains(&0xffff) {
                    self.set_native_ai_destination(point, now)?;
                }
                self.rx78.as_mut().unwrap().order = Some(GroundOrder::runner(point, rate));
            }
            60003 if point.contains(&0xffff) => {
                self.rx78.as_mut().unwrap().order = Some(GroundOrder::Now)
            }
            60003 if controller => {
                self.begin_countdown_jump(point, now, true)?;
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
include!("mechanic_test.rs");
