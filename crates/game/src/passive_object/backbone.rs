//! 62B0F0、633420 控制端按命中结果触发。地图持有重力和横扫互斥信息，创建物仍归原控制席。
use crate::global::animation::{IsEnd, ProcAnimation, Rewind};
use crate::global::object::{GetXPos, GetYPos};
use super::*;
use crate::random::{interpolate_range, next_time_random};
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};

#[derive(Default)]
pub(super) struct Room {
    pub(super) active: bool,
    gravity: MapGravity,
    sweep: Option<Key>,
}

/// 54D240 的上一次重力、当前重力、切换起点及持续时间。云层和活动对象读取同一份状态。
#[derive(Default, Clone, Copy)]
pub struct MapGravity {
    pub adjustment: i32,
    previous: i32,
    since: Option<i32>,
    duration: i32,
    now: i32,
    wave_at_start: Option<u64>,
}

impl MapGravity {
    /// 550363 在到时帧也通过 54D240 恢复，保存本次符号，空闲云层从零重新计时。
    fn advance(&mut self, now: i32) {
        self.now = now;
        if self.adjustment != 0 && self.elapsed() >= self.duration {
            self.previous = self.adjustment;
            self.adjustment = 0;
            self.since = Some(now);
            self.duration = 0;
        }
    }

    /// 62B190 仅检查上一次非空调整的符号。
    fn next_state(self) -> u8 {
        if self.previous < 0 { 3 } else { 2 }
    }

    /// 62AAE0 将同一个正数参数按状态赋予不同符号。
    fn apply(&mut self, state: u8, args: &[i32], now: i32) {
        self.now = now;
        self.wave_at_start = self.since.map(|_| self.elapsed() as u64);
        self.since = Some(now);
        self.adjustment = if state == 2 { -args[0] } else { args[0] };
        self.duration = args[1];
    }

    /// 未发生切换的房间继续用原背景时钟。
    fn elapsed(self) -> i32 {
        self.now.wrapping_sub(self.since.unwrap_or(0)).max(0)
    }

    /// 61D7C0 闲时计算波动；重力生效时固定起点，不能一边插值一边移动起点。
    pub fn wave_time(self, elapsed: u64) -> u64 {
        if self.adjustment != 0 {
            self.wave_at_start
                .unwrap_or_else(|| elapsed.saturating_sub(self.elapsed() as u64))
        } else if self.since.is_some() {
            self.elapsed() as u64
        } else {
            elapsed
        }
    }

    /// 61D9E3..61DAD5 上升和下落交换基准面，闲时波动分别向下、向上。
    pub fn offset(self, height: i32, wave: i32) -> i32 {
        let start = if self.previous < 0 {
            wave
        } else {
            height - wave
        };
        if self.adjustment == 0 {
            return start;
        }
        let end = if self.adjustment < 0 { 0 } else { height };
        interpolate_range(start as f32, end as f32, self.elapsed(), self.duration) as i32
    }
}

impl PassiveObject {
    /// 6331C0 在普通运动与主动画推进后判断，左行界限为正一百。附层独立循环。
    pub(super) fn advance_sweeping_leg(
        &mut self,
        now: i32,
        source_y: i32,
        width: i32,
    ) -> Result<()> {
        let right = self.motion.right;
        if !self.class_emitted {
            self.class_emitted = true;
            self.motion.position[0] = if right { -50. } else { width as f32 + 50. };
            if GetYPos(self) == 0 {
                self.motion.position[1] = source_y as f32;
            }
            self.motion.position[2] = 0.;
            self.motion.velocity[0] = if right { 500. } else { -500. };
            self.start_object_loop("LOTUS_SWEEP_LOOP");
        }
        if self.animation.as_ref().is_some_and(|a| IsEnd(a)) && !self.stage.native.opened {
            let x = GetXPos(self);
            let exit = if right { x > width + 100 } else { x < 100 };
            let shake = if exit { [0, 0] } else { [2, 1000] };
            self.outputs
                .push((self.id, self.position(), right, Command::Shake(shake)));
            if exit {
                self.stage.native.opened = true;
                if !self.remote {
                    self.destroy()?;
                }
            } else if let Some(clock) = &mut self.animation {
                Rewind(clock, now)?;
                ProcAnimation(clock, now)?;
            }
        }
        Ok(())
    }

    /// 62B1A2 同一次百分位决定两个参数，接收端亦据此拒绝任意拼接的数值。
    fn gravity_pair(&self, index: i32) -> [i32; 2] {
        let d = &self.definition.document.int_data;
        [0, 2].map(|i| interpolate_range(d[i] as f32, d[i + 1] as f32, index, 99) as i32)
    }

    /// 62AAE0 的两个状态均由同一份 05 参数控制，声音在两个端点分别播放一次。
    pub(super) fn gravity_state(&mut self, state: u8, args: &[i32]) -> Result<()> {
        ensure!(
            matches!(state, 2 | 3)
                && self.definition.document.int_data.len() >= 5
                && (0..100).any(|i| self.gravity_pair(i) == args),
            "invalid CNGravityChanger state"
        );
        let sounds = if state == 2 {
            ["BEHEMOTH_CRY", "ZOOM_UP"]
        } else {
            ["BEHEMOTH_SCREAM", "SUDDEN_DROP"]
        };
        for name in sounds {
            self.class_sound(name);
        }
        self.stage.native.opened = true;
        Ok(())
    }

    /// 6334F4 仅在 1025 的创建分支按左右半图定向，Y 留给子对象在首次更新时读取。
    fn sweep_spawn(&self, pvf: &Archive) -> Result<ObjectSpawn> {
        Ok(ObjectSpawn {
            definition: ObjectDefinition::load(pvf, 1025)?.into(),
            level: 0xffff,
            master: Some(self.candidate().key),
        })
    }

    /// 63351C 在正中线上仍取朝右。
    fn sweep_right(&self) -> bool {
        GetXPos(self) <= self.stage.native.map_width / 2
    }
}

impl ObjectWorld {
    /// 同一房间内所有重力消费者共享当前值。
    pub fn map_gravity(&self) -> MapGravity {
        self.backbone.gravity
    }

    /// 只有曾经发送过重力切换的房间需要同步活动物件的轴。
    pub fn gravity_changed(&self) -> bool {
        self.backbone.gravity.since.is_some()
    }

    /// 549C3B、54A037 清除切图前的重力状态和已随角色物件表回收的横扫。
    pub fn clear_map_gravity(&mut self) {
        self.backbone.gravity = MapGravity::default();
        self.backbone.sweep = None;
    }

    /// 633060 仅直接由触发器创建的横扫占用互斥位，普通容器陷阱不能解锁另一条横扫。
    fn sweep_busy(&mut self, actor: &Self) -> bool {
        if let Some(key) = self.backbone.sweep {
            if actor.instances.iter().any(|o| {
                !o.dead
                    && o.master == Some(key)
                    && matches!(o.definition.class, factory::Class::SweepingLegOfLotus(_))
            }) {
                return true;
            }
            self.backbone.sweep = None;
        }
        false
    }

    /// 63329A 在父物件销毁前保留直接来源的 Y，线上的 15h 仍是 (0,0,1000)。
    fn bind_sweep(&mut self, source: &PassiveObject) -> Result<()> {
        let child = self.instances.last_mut().context("missing Lotus sweep")?;
        child.advance_sweeping_leg(child.last, GetYPos(source), source.stage.native.map_width)
    }

    /// 命中回调完成时立即消费 13h 登记。空房间和副本均不再次判定或生成。
    pub fn finish_device_contacts(
        &mut self,
        pvf: &Archive,
        seat: u8,
        actor: &mut Self,
        now: i32,
    ) -> Result<bool> {
        if !self.backbone.active
            || self.remote
            || !self
                .instances
                .iter()
                .any(|o| o.stage.native.contacted && !o.dead)
        {
            return Ok(false);
        }
        self.update_backbone(
            pvf,
            seat,
            actor,
            now,
            crate::character::damage::system_milliseconds,
        )?;
        Ok(true)
    }

    /// 633420、62B0F0 只在控制席投掷。生成、换状态、销毁依源调用顺序入队。
    pub(super) fn update_backbone(
        &mut self,
        pvf: &Archive,
        seat: u8,
        actor: &mut Self,
        now: i32,
        mut clock: impl FnMut() -> u32,
    ) -> Result<()> {
        if !self.backbone.active {
            return Ok(());
        }
        self.sweep_busy(actor);
        let room = &mut self.backbone;
        room.gravity.advance(now);
        for o in self
            .instances
            .iter_mut()
            .filter(|o| !o.dead && !o.definition.map_fallback)
        {
            match o.definition.index {
                1032 if std::mem::take(&mut o.stage.native.contacted)
                    && !o.remote
                    && room.sweep.is_none() =>
                {
                    let d = &o.definition.document.int_data;
                    ensure!(d.get(1) == Some(&1025), "invalid Lotus trigger");
                    let [x, y, _] = o.position();
                    // 408880 读的是 51FCD2 登记的 MAP 行号。
                    let seed = self
                        .map_random_seed
                        .wrapping_add(u32::from(o.local_identity()[1]))
                        .wrapping_add(x as u32)
                        .wrapping_add(y as u32)
                        .wrapping_add(clock());
                    if ((SeededRandom { seed }.next_value() % 100) as i32) < d[0] {
                        let n = actor.messages.len();
                        crate::global::projectile::SendCreatePassiveObjectPacketFromPassivePos(actor,
                            o.local_identity(),
                            passive_network(seat),
                            o.sweep_spawn(pvf)?,
                            [0, 0, 1000],
                            o.sweep_right().into(),
                            now,
                        )?;
                        actor.bind_sweep(o)?;
                        o.messages.extend(actor.messages.drain(n..));
                        room.sweep = Some(o.candidate().key);
                    }
                    o.destroy()?;
                }
                1027 if std::mem::take(&mut o.stage.native.contacted) && !o.remote => {
                    let chance = *o
                        .definition
                        .document
                        .int_data
                        .get(4)
                        .context("invalid gravity parameters")?;
                    if room.gravity.adjustment == 0
                        && (crate::global::math::getRandom(0, 99, || next_time_random(None, &mut o.random, &mut clock)))
                            < chance
                    {
                        let ratio =
                            crate::global::math::getRandom(0, 99, || next_time_random(None, &mut o.random, &mut clock));
                        let args = o.gravity_pair(ratio);
                        let state = room.gravity.next_state();
                        o.device_state(state, args.to_vec(), now)?;
                        room.gravity.apply(state, &args, now);
                    }
                    o.destroy()?;
                }
                _ => {}
            }
        }
        for o in &mut self.instances {
            if o.definition.index == 1027 && !o.definition.map_fallback {
                o.attack_enabled = room.gravity.adjustment == 0 && !o.stage.native.opened;
            }
        }
        Ok(())
    }

    /// 942C54 的 05 重放控制端参数。收到 17 前，同一触发器不能再次触发。
    pub(super) fn receive_gravity(&mut self, p: &SetStatePacket, now: i32) -> Result<bool> {
        let Some(o) = self.instances.iter_mut().find(|o| {
            o.peer_id == Some([p.network_id, p.object_id])
                && !o.dead
                && o.remote
                && o.definition.index == 1027
                && !o.definition.map_fallback
        }) else {
            return Ok(false);
        };
        ensure!(!o.stage.native.opened, "duplicate gravity state");
        o.gravity_state(p.state, &p.arguments)?;
        self.backbone.gravity.advance(now);
        self.backbone.gravity.apply(p.state, &p.arguments, now);
        Ok(true)
    }

    /// 944CEE 已核对房主和席位；只接受本房在场触发器对应的单次横扫。
    pub(super) fn receive_sweep(
        &mut self,
        pvf: &Archive,
        p: &StationaryObjectPacket<0>,
        actor: &mut Self,
        now: i32,
    ) -> Result<Option<bool>> {
        if p.index != 1025 {
            return Ok(None);
        }
        let busy = self.sweep_busy(actor);
        let Some(o) = self.instances.iter_mut().find(|o| {
            o.remote
                && !o.dead
                && o.peer_id == p.owner
                && o.definition.index == 1032
                && !o.definition.map_fallback
        }) else {
            return Ok(None);
        };
        if busy
            || !actor.remote
            || o.stage.native.opened
            || p.identity[1] == u16::MAX
            || p.position != [0, 0, 1000]
            || p.parameter != 0xffff
            || p.direction != o.sweep_right().into()
            || actor
                .instances
                .iter()
                .any(|c| c.peer_id == Some(p.identity))
        {
            return Ok(Some(false));
        }
        actor.stationary(
            o.sweep_spawn(pvf)?,
            p.position.map(i32::from),
            p.direction.initial_right(),
            now,
            p.identity[0],
            Some(p.identity[1]),
        )?;
        actor.bind_sweep(o)?;
        self.backbone.sweep = Some(o.candidate().key);
        o.stage.native.opened = true;
        Ok(Some(true))
    }
}

#[cfg(test)]
#[path = "backbone_test.rs"]
mod tests;
