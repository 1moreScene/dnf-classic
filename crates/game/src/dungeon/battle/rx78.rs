//! CNRobotRX78 7BAAA0，怪物来源的 60002 沿用 7CC150 初值，碰撞和伤害由 22214 独立处理。
use super::*;
use crate::{
    particle_scene::{GraphicSource, ParticleScene},
    passive_object::{EffectClip, ObjectDefinition},
    physics::BASE_GRAVITY,
};
use dnf_protocol::peer::{ObjectMessage, StationaryObjectPacket};

const EXPLOSION: u16 = 22214;
const CREATION: [u8; 4] = [100, 0, 0, 0];

pub(super) struct Parameters {
    explosion: Arc<ObjectDefinition>,
    quake: EffectClip,
    debris: Arc<GraphicSource>,
}

impl Parameters {
    /// 7CD001、7CD09A 与 7CD158 分别指定两种演出和唯一的伤害物件，四只召唤物共用资源。
    pub(super) fn load(pvf: &Archive) -> Result<Self> {
        Ok(Self {
            explosion: Arc::new(ObjectDefinition::load(pvf, EXPLOSION.into())?),
            quake: EffectClip::load(pvf, "passiveobject/common/animation/earthquake.ani")?,
            debris: GraphicSource::load(pvf, "monster/gunner/robot/particle/rx78_boom.ptl")?,
        })
    }
}

pub(super) struct Instance {
    data: Arc<Parameters>,
    child: Option<[u16; 2]>,
    loops: bool,
    moving: bool,
}

impl Instance {
    /// 7CC150 初始化引爆标志。工作声和移动声在各自的入口启动。
    pub(super) fn new(data: Arc<Parameters>) -> Box<Self> {
        Box::new(Self {
            data,
            child: None,
            loops: false,
            moving: false,
        })
    }
}

impl Monster {
    /// 7CBCF0 在普通模式更新后选择前进或追击。7CBCD0 清除跟随来源，不改变召唤归属。
    pub(super) fn rx78_mode(&mut self, now: i32) -> Result<()> {
        if self.rx78_detonated() {
            return Ok(());
        }
        let target = self.control.target.is_some();
        self.advance_native_ai_mode_base(target, now)?;
        match self.native_ai_mode.mode {
            0 => {
                self.change_native_ai_mode(23, now)?;
                self.native.sound_groups.extend([
                    (16, Some("ROBOT_WORK_LOOP")),
                    (18, Some("SPRING_UNWINDS_LOOP")),
                ]);
                self.rx78.as_mut().unwrap().loops = true;
                Ok(())
            }
            21 => Ok(()),
            5 if target => Ok(()),
            _ => self.change_native_ai_mode(if target { 5 } else { 23 }, now),
        }
    }

    /// 7CD2A5、7CD8E8 按原状态零切换声音。7CD71A…7CD834 在攻击首帧挂附层并写入跳跃轴。
    pub(super) fn enter_rx78(&mut self, previous: State, now: i32) -> Result<()> {
        let moving = matches!(self.state, State::Waiting | State::Moving);
        let r = self.rx78.as_mut().unwrap();
        if moving && !r.moving {
            self.native.sound_groups.push((17, Some("ROBOT_MOVE_LOOP")));
            r.moving = true;
        } else if !moving
            && matches!(previous, State::Waiting | State::Moving)
            && std::mem::take(&mut r.moving)
        {
            self.native.sound_groups.push((17, None));
        }
        if matches!(self.state, State::Attack(_)) {
            self.native_layer(0, 1000, [0; 2], now)?;
            self.native
                .sounds
                .extend(["ROBOT_EX_SET", "ROBOT_EX_READY"]);
            let gravity = BASE_GRAVITY + self.reaction.map_adjustment;
            let mut motion = self.attack_physics();
            motion.set_acceleration(2, gravity)?;
            motion.set_velocity(0, if self.right { 225. } else { -225. })?;
            // 522BB0 取 AD6F00 返回的前三帧总时长的一半，以重力反推初速。
            if let Some(v) = crate::physics::control::vertical_time_velocity(
                gravity,
                self.animation.frame_time_ms(3) / 2,
            ) {
                motion.set_velocity(2, v)?;
            }
            self.attack_motion.axes = Some(motion.axes);
        }
        Ok(())
    }

    /// 7CC7CE 撤销三个对象声音组，重复查询注销对象不会重复发停止命令。
    pub(super) fn stop_rx78_sound(&mut self) {
        let Some(r) = &mut self.rx78 else { return };
        if std::mem::take(&mut r.loops) {
            self.native.sound_groups.extend([(16, None), (18, None)]);
        }
        if std::mem::take(&mut r.moving) {
            self.native.sound_groups.push((17, None));
        }
    }

    /// 7CD133 在伤害对象存续期禁止再次移动、受击或创建爆炸。
    pub(super) fn rx78_detonated(&self) -> bool {
        self.rx78.as_ref().is_some_and(|r| r.child.is_some())
    }

    /// 7CCF10 两端只播放一次震地和碎片。7CBEA0 把引爆后的本体移出房间。
    fn rx78_effect(
        &mut self,
        particles: &mut ParticleScene,
        id: [u16; 2],
        pos: [i32; 3],
        now: i32,
    ) -> Result<()> {
        let r = self.rx78.as_mut().unwrap();
        r.child = Some(id);
        self.native.sounds.push("ROBOT_EX_01");
        let [x, y, z] = pos;
        r.data
            .quake
            .emit(particles, [x, y + 1, z], self.right, None, now)?;
        // 7CD0EC 的 +28 覆盖发射原点。93BE5B 对默认方向 4 取机器人的 +CC。
        particles.emit_at_position(&r.data.debris, pos, self.right, now);
        self.set_attack_position([-10000, -10000, 0]);
        Ok(())
    }

    /// 7CDB90 在第三帧停止平移，动画结束后由 4A8E70 选出的控制端执行 4FA3A0。
    pub(super) fn advance_rx78(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
        dt: i32,
    ) -> Result<()> {
        if !matches!(self.state, State::Attack(_)) || self.rx78_detonated() {
            return Ok(());
        }
        if party.controller {
            // 大帧跨越第 3 帧时只让前一段保持平移，后半段继续积分高度。
            let elapsed = now.wrapping_sub(self.attack_motion.started).max(0);
            let dt = dt.min(elapsed);
            let stop = self.animation.frame_time_ms(3);
            let moving = (stop - (elapsed - dt)).clamp(0, dt);
            if moving > 0 {
                self.fly(map, moving)?;
            }
            if elapsed >= stop
                && let Some(axes) = &mut self.attack_motion.axes
            {
                axes[0].velocity = 0.;
            }
            if dt > moving {
                self.fly(map, dt - moving)?;
            }
        }
        if !self.animation.finished || !party.controller {
            return Ok(());
        }
        let [x, y, z] = self.position();
        let pos = [x + if self.right { 38 } else { -38 }, y, z + 20];
        let def = self.rx78.as_ref().unwrap().data.explosion.clone();
        let direction = self.right.into();
        let (_, id) = self.bind_stationary(
            player,
            party.summons,
            party.seat,
            now,
            def,
            pos,
            direction,
            0,
        )?;
        self.objects
            .instances
            .last_mut()
            .unwrap()
            .apply_creation_data(&CREATION)?;
        if !party.others.is_empty() {
            party.summons.created.push(
                StationaryObjectPacket {
                    owner: Some(self.identity()),
                    identity: id,
                    index: EXPLOSION,
                    parameter: 0,
                    position: pos.map(|v| v as i16),
                    direction,
                    data: CREATION,
                }
                .message(),
            );
        }
        self.rx78_effect(&mut player.particles, id, pos, now)
    }

    /// 7CC7FE 只响应本体所建 CNFireExplosion 的移除，沿用召唤物独立的 17 通知。
    pub(super) fn finish_rx78(&mut self, party: &mut PartyFrame<'_>, now: i32) -> Result<()> {
        let child = self.rx78.as_ref().unwrap().child;
        if !self.acknowledged
            && !self
                .objects
                .instances
                .iter()
                .any(|o| o.peer_id == child && !o.dead)
        {
            if !party.others.is_empty() {
                party
                    .summons
                    .removed
                    .push(ObjectMessage::Destroy(self.identity()).message()?);
            }
            self.retire_immediately(now)?;
        }
        Ok(())
    }
}

impl Battle {
    /// 944F0D 同时核对来源、实际控制席、攻击方向和两字附加数据，观察端不派发第二个伤害物件。
    pub fn receive_rx78_explosion(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<4>,
        particles: &mut ParticleScene,
        now: i32,
    ) -> Result<bool> {
        if p.index != EXPLOSION
            || p.parameter != 0
            || p.data != CREATION
            || !self.accepts_stationary(sender, p)
        {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.master() == Some(sender)
                && m.rx78.is_some()
                && !m.rx78_detonated()
                && m.hp > 0
                && !m.acknowledged
                && matches!(m.state, State::Attack(_))
        }) else {
            return Ok(false);
        };
        let pos = p.position.map(i32::from);
        let [x, y, _] = m.position();
        // 04 可能仍在起跳位置，横向差额至多为本次起跳至第三帧的行程。
        let offset = pos[0] - if m.right { 38 } else { -38 };
        let travel = (225 * m.animation.frame_time_ms(3) + 999) / 1000;
        if p.direction != m.right.into()
            || pos[1] != y
            || pos[2] != 20
            || (offset - x).abs() > travel
        {
            return Ok(false);
        }
        let def = m.rx78.as_ref().unwrap().data.explosion.clone();
        m.install_stationary(p, def, now)?;
        m.objects
            .instances
            .last_mut()
            .unwrap()
            .apply_creation_data(&p.data)?;
        m.rx78_effect(particles, p.identity, pos, now)?;
        Ok(true)
    }
}
