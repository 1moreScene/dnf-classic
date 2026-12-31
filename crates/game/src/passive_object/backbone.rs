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
mod tests {
    use super::*;
    use crate::world::CNRDMap;
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, MAP_OBJECT_NETWORK};

    /// 核对同版原始 OBJ、附层和 ATK，构造真实模板。
    fn archive() -> Result<Archive> {
        Ok(Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?)
    }

    /// 每块 TIL 14 列，以 1120 宽的房间核对两端的边界。
    fn room() -> CNRDMap {
        CNRDMap {
            tiles: vec![vec![[0; 14]; 40]; 5],
            extended_tiles: vec![],
            virtual_movable_area: vec![],
            passive_objects: vec![],
        }
    }

    /// 两个普通 MAP 行，一个特殊行，分别创建控制端或接收端。
    fn fields(a: &Archive, index: u32, remote: bool) -> Result<(ObjectWorld, ObjectWorld)> {
        let mut map = ObjectWorld::default();
        let mut actor = ObjectWorld::default();
        map.install_map_control(Arc::from([]), remote);
        actor.install_scene([0x111, 11], remote, Arc::from([]));
        for (i, x) in [(0, 310), (1, 950), (2, 1080)] {
            map.create_stationary(
                ObjectDefinition::load_map(a, index, i == 2)?.into(),
                [x, 190, 0],
                true,
                0,
                0,
                (MAP_OBJECT_NETWORK, Some(i)),
            )?;
        }
        map.advance_on_map(0, [0; 3], true, Some(&room()))?;
        assert!(map.instances[0].device_attack() && map.instances[0].target_controlled_field());
        assert!(!map.instances[0].attack_box_slice().is_empty());
        assert!(!map.instances[2].target_controlled_field());
        Ok((map, actor))
    }

    /// 搜索恰好等于门限或比门限小一的种子，避免依赖本机时钟。
    fn seed(outcome: u32) -> u32 {
        (0..)
            .find(|seed| SeededRandom { seed: *seed }.next_value() % 100 == outcome)
            .unwrap()
    }

    /// 6331C0 读首槽、附层与退出边界，第二段仍要保留第一段的附层进度。
    #[test]
    fn sweeping_leg() -> Result<()> {
        let a = archive()?;
        for (index, right, start, dx) in [(1025, true, -50, 105), (1072, false, 1170, -105)] {
            let mut w = ObjectWorld::default();
            w.install_scene([0x111, 11], false, Arc::from([]));
            crate::global::projectile::SendCreatePassiveObjectPacketFromPassivePos(&mut w,
                [MAP_OBJECT_NETWORK, 8],
                passive_network(0),
                ObjectSpawn {
                    definition: ObjectDefinition::load(&a, index)?.into(),
                    level: 1,
                    master: Some(Key::Passive(None, 8)),
                },
                [400, 191, 0],
                dnf_protocol::peer::ObjectDirection::Neutral,
                0,
            )?;
            w.advance_on_map(0, [0; 3], true, Some(&room()))?;
            let o = &w.instances[0];
            assert_eq!(
                (o.position(), o.motion.right, o.team),
                ([start, 191, 0], right, Some(100))
            );
            assert!(o.device_attack() && o.stage.looping && o.target_controlled_field());
            assert_eq!(o.attached.len(), 1);
            assert_eq!(o.attached[0].layer, 100);
            assert_eq!(o.attack_box_slice().len(), 7);
            w.advance_on_map(210, [0; 3], true, Some(&room()))?;
            let o = &w.instances[0];
            assert_eq!(o.position()[0], start + dx);
            assert_eq!(o.attached[0].clock.frame, Some(3));
            assert_eq!(o.animation.as_ref().unwrap().frame, Some(0));
            for t in 2..=14 {
                w.advance_on_map(t * 210, [0; 3], true, Some(&room()))?;
                let x = start + dx * t;
                let active = if right { x <= 1220 } else { x >= 100 };
                assert_eq!(
                    w.instances.iter().any(|o| !o.dead),
                    active,
                    "{index} at {x}"
                );
            }
            assert_eq!(
                w.take_messages()
                    .into_iter()
                    .filter(|m| m.opcode == DESTROY_OBJECT)
                    .count(),
                1
            );
        }
        Ok(())
    }

    /// 633420 触发器只在未锁定时抽取，回放不读取时钟或重投，15 在 17 前。
    #[test]
    fn sweep_trigger() -> Result<()> {
        let a = archive()?;
        let (mut host, mut actor) = fields(&a, 1032, false)?;
        let (mut guest, mut peer) = fields(&a, 1032, true)?;
        host.map_random_seed = 151;
        let clock = seed(49).wrapping_sub(host.map_random_seed + 310 + 190);
        for o in &mut host.instances[..2] {
            o.complete_hit(false, true)?;
        }
        host.update_backbone(&a, 0, &mut actor, 1, || clock)?;
        assert!(host.instances[0].dead && !host.instances[1].dead);
        let messages = host.take_messages();
        assert_eq!(
            messages.iter().map(|m| m.opcode).collect::<Vec<_>>(),
            [CREATE_PASSIVE_OBJECT, DESTROY_OBJECT]
        );
        let mut p = StationaryObjectPacket::<0>::decode_body(&messages[0].body)?;
        assert_eq!(
            (p.owner, p.index, p.parameter, p.position),
            (Some([MAP_OBJECT_NETWORK, 0]), 1025, 0xffff, [0, 0, 1000])
        );
        p.position[1] = 190;
        assert_eq!(
            guest.receive_factory_child(&a, &p, &mut peer, 1)?,
            Some(false)
        );
        p.position[1] = 0;
        assert_eq!(
            guest.receive_factory_child(&a, &p, &mut peer, 1)?,
            Some(true)
        );
        assert_eq!(
            guest.receive_factory_child(&a, &p, &mut peer, 1)?,
            Some(false)
        );
        guest.receive_destroy(p.owner.unwrap())?;
        for w in [&mut actor, &mut peer] {
            w.advance_on_map(1, [0; 3], true, Some(&room()))?;
            assert_eq!(w.instances[0].position(), [-50, 190, 0]);
            assert!(w.take_messages().is_empty());
        }
        actor.instances[0].destroy()?;
        host.instances[1].complete_hit(false, true)?;
        let clock = seed(50).wrapping_sub(host.map_random_seed + 1 + 950 + 190);
        host.update_backbone(&a, 0, &mut actor, 2, || clock)?;
        let messages = host.take_messages();
        assert_eq!(
            messages.iter().map(|m| m.opcode).collect::<Vec<_>>(),
            [DESTROY_OBJECT]
        );
        Ok(())
    }

    /// 54D240 切换重力不改速度，固定模式保留受击修正，显式轴在技能结束前保持原值。
    #[test]
    fn gravity_actor() -> Result<()> {
        use crate::character::state::GravityMode;
        let a = archive()?;
        let mut p =
            crate::jobs::player::PlayerCharacter::load_job(&a, 0, [400., 215., 0.], 0, 0, 35, 0)?;
        let r = &mut p.runtime;
        r.resources.attributes.gravity.actor_adjustment = 100;
        r.resources.attributes.gravity.jump_speed = 120;
        r.resources.attributes.gravity.jump_speed_multiplier = 1.;
        r.physics.axes[2].velocity = 250.;
        for (mode, adjustment, expected) in [
            (GravityMode::Fixed, -600, -2000),
            (GravityMode::WeightAdjusted, 600, -960),
            (GravityMode::Explicit, -600, -777),
        ] {
            r.action
                .SetZAccel(mode, -777, &mut r.physics, &mut r.resources)?;
            r.set_map_gravity(adjustment)?;
            assert_eq!(r.physics.axes[2].acceleration, expected);
            assert_eq!(r.physics.axes[2].velocity, 250.);
        }
        r.leave_room_objects(0)?;
        assert_eq!(r.resources.attributes.gravity.map_adjustment, Some(0));
        Ok(())
    }

    /// 62B0F0 状态重放、同一次插值、音效与云层计时。无效目标不得回收。
    #[test]
    fn gravity_changer() -> Result<()> {
        let a = archive()?;
        let (mut host, mut actor) = fields(&a, 1027, false)?;
        let (mut guest, mut peer) = fields(&a, 1027, true)?;
        let o = &mut host.instances[0];
        assert_eq!(o.gravity_pair(0), [600, 12000]);
        assert_eq!(o.gravity_pair(99), [1000, 8000]);
        o.finish_native_contact(0x11)?;
        host.update_backbone(&a, 0, &mut actor, 0, || unreachable!())?;
        assert!(!host.instances[0].dead);
        for (i, now, state, sign) in [(0, 100, 2, -1), (1, 12100, 3, 1)] {
            let o = &mut host.instances[i];
            o.random.seed = seed(49);
            o.finish_native_contact(0x111)?;
            host.update_backbone(&a, 0, &mut actor, now, || 0)?;
            let messages = host.take_messages();
            assert_eq!(
                messages.iter().map(|m| m.opcode).collect::<Vec<_>>(),
                [SET_STATE, DESTROY_OBJECT]
            );
            let mut p = SetStatePacket::decode_body(&messages[0].body)?;
            assert_eq!(p.state, state);
            let args = p.arguments.clone();
            p.arguments = vec![600, 8000];
            assert!(guest.receive_object_state(&p, now).is_err());
            p.arguments = args.clone();
            guest.receive_object_state(&p, now)?;
            assert!(guest.receive_object_state(&p, now).is_err());
            guest.receive_destroy([MAP_OBJECT_NETWORK, i as u16])?;
            for (m, w) in [(&mut host, &mut actor), (&mut guest, &mut peer)] {
                assert_eq!(m.map_gravity().adjustment, sign * args[0]);
                m.update_backbone(&a, 0, w, now + args[1] - 1, || unreachable!())?;
                assert!(
                    m.instances
                        .iter()
                        .all(|o| o.definition.map_fallback || !o.device_attack())
                );
                m.update_backbone(&a, 0, w, now + args[1], || unreachable!())?;
                assert_eq!(m.map_gravity().adjustment, 0);
                assert_eq!(m.map_gravity().wave_time(1_000_000), 0);
                assert_eq!(
                    m.map_gravity().offset(100, 4),
                    if sign < 0 { 4 } else { 96 }
                );
            }
        }
        Ok(())
    }
}
