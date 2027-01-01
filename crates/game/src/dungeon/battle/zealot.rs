//! 623150 只广播给同队存活的 CNZealot。目标使用钟声响起时的位置。
use crate::global::animation::{CreateAnimation, ProcAnimation};
use crate::global::object::IsMyControlObject;
use crate::global::status::{IsValidActiveStatus, sendSetActiveStatusPacket};
use super::*;
mod ai;
pub(super) mod aura;

pub(super) struct Destination {
    point: [i32; 3],
    origin: [i32; 3],
    entered: i32,
}

impl Battle {
    /// 7C2FD5 的编号表与 7B9840 的派生构造器。队伍来自 6234E0 的 +1CC，不能用距离替代。
    pub fn ring_bell(&mut self, team: i32, point: [i32; 3], now: i32) {
        for m in &mut self.monsters {
            if m.hp <= 0
                || m.acknowledged
                || i32::from(m.team()) != team
                || !believer(m.info.monster_index)
            {
                continue;
            }
            // 501050 先重写目标和起点，再调用 832DF0。锁定期间再次敲钟不重置计时。
            let entered = m
                .bell
                .as_ref()
                .filter(|d| now.wrapping_sub(d.entered) < 5000)
                .map_or(now, |d| d.entered);
            m.bell = Some(Destination {
                point,
                origin: m.position(),
                entered,
            });
            m.control.heading = None;
        }
    }
}
impl Monster {
    /// 509027 用登记时的起点裁掉距离不超过十的轴，832DF0 在五秒内拒绝切换普通行动。
    pub(super) fn bell_destination(&mut self, now: i32) -> Option<[i32; 3]> {
        let d = self.bell.as_ref()?;
        if now.wrapping_sub(d.entered) >= 5000 {
            self.bell = None;
            self.route = super::apc::movement::Route::new(now);
            self.next_destination = now;
            return None;
        }
        let mut point = d.point;
        for (i, p) in point[..2].iter_mut().enumerate() {
            if d.origin[i].abs_diff(*p) <= 10 {
                *p = self.position()[i];
            }
        }
        Some(point)
    }
}

/// 工厂表只按原编号识别信徒，普通怪物不加载附加动作。
pub(super) fn believer(id: u16) -> bool {
    native_rtti::zealot_friendship(id)
}
/// E2131C、E21A2C 的 +6F0 和 +5F8 均指向 8350B0、834160，两套 MOB 均有牺牲动作零。
pub(super) fn can_sacrifice(id: u16) -> bool {
    matches!(id, 260 | 264 | 60102)
}
/// 83594F 传入的等级取自施法结束前的状态 0Ah。
pub(super) const TOMBSTONE_LEVEL: i32 = 10;
pub(super) struct Native {
    pub end_of_casting: Option<crate::passive_object::EffectClip>,
    pub fire: Option<Arc<crate::particle_scene::GraphicSource>>,
    pub drake: Option<Arc<drake::Parameters>>,
    pub hall: Option<city_hall::Parameters>,
    pub rain: Option<crate::passive_object::tombstone::Rain>,
    pub extra: BTreeMap<usize, Motion>,
    pub parameter: Option<i32>,
    pub keep_distance: i32,
    pub vehicle: Option<vehicle::Effects>,
    pub lasers: BTreeMap<usize, Arc<crate::passive_object::ObjectDefinition>>,
}
#[derive(Default)]
pub(super) struct Instance {
    pub(super) king:Option<Box<summoner::King>>,
    /// 83C3C2 的 +3012 属于怪物生命周期，不能随动作的发射记录清空。
    pub departure_markers:usize,
    pub fire_pending: Vec<[u16;2]>,
    pub fire_notify: Vec<[u16;2]>,
    pub aura: Option<Box<aura::Instance>>,
    pub battle_aura: bool,
    tint_since: Option<i32>,
    assists: u8,
    pub(super) summoned: bool,
    summon_finished: bool,
    pub(super) spirit_circle: Option<([i16;3],bool)>,
    pub(super) follow: Option<[u16; 2]>,
    pub spirit_started: bool,
    pub spirit_loop: bool,
    pub(super) wisp_light_used: bool,
    pub wisp_warp: Option<[i32;2]>,
    pub spirit_bonus: i32,
    pub sound_groups: Vec<(i32,Option<&'static str>)>,
    pub first_target_sound: Option<&'static str>,
    pub hall: Option<Box<city_hall::Instance>>,
    pub leaving_seal: bool,
    pub shower: Option<crate::passive_object::tombstone::Shower>,
    casting: bool,
    received_rain: bool,
    pub barrier: u8,
    pub berserk: bool,
    pub armor: bool,
    pub sacrifice: bool,
    pub sacrifice_rows: u8,
    pub thunder: Option<[i32; 2]>,
    pub markers: Vec<[i32; 2]>,
    pub lotus: Vec<WarningData>,
    pub starfish: Vec<(u16, [i32; 3])>,
    pub mind: Vec<i32>,
    pub disenchant: Option<[i32; 3]>,
    pub(super) received_warning: u8,
    pub kinol_events: usize,
    pub keraha_loop: bool,
    repairs: u8,
    last_repair: i32,
    pub repair: Option<([u16; 2], i32)>,
    casts: u8,
    pending: Vec<Ritual>,
    pub sounds: Vec<&'static str>,
    pub fired: bool,
    pub guide: Option<u32>,
    pub thrown: Option<thrown::Throw>,
    pub aim: Option<(crate::action::Key, i16, i32)>,
    pub received_laser: u8,
    pub eye_cycle: Option<i32>,
    pub eye_pending: bool,
    pub eye_pulse: Option<i32>,
    pub flame: Option<crate::particle::Emitter>,
    pub audio: Vec<Option<&'static str>>,
    pub trail_emitted: bool,
}
impl Instance {
    /// 80012A 与 831140 均按动作重置本次发射和接收记录。
    pub(super) fn reset_shots(&mut self) {
        self.fired = false;
        self.received_laser = 0;
        self.received_warning = 0;
        self.kinol_events = 0;
        self.markers.clear();
        self.lotus.clear();
        self.starfish.clear();
        self.mind.clear();
    }
}
/// 834100、834419。05 的参数保持网络域与对象号分离。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ritual {
    DrakeWait,
    DrakeCommand,
    TombStoneRain,
    Sacrifice,
    Repair([u16; 2]),
    Summon,
    Berserk([u16; 2]),
    Barrier([u16; 2]),
}
impl Ritual {
    /// 选择 MOB 原始的附加动作槽。
    pub(super) fn motion(self) -> usize {
        match self {
            Self::Sacrifice => 0,
            Self::Repair(_) => 1,
            _ => 2,
        }
    }
    /// 835180、835350、8354C0 按原次序写入目标。
    pub(super) fn encode(self) -> (u8, Vec<i32>) {
        match self {
            Self::DrakeWait | Self::Sacrifice => (0x11, vec![]),
            Self::DrakeCommand => (0x12, vec![]),
            Self::Repair(id) => (0x12, id.map(i32::from).to_vec()),
            Self::TombStoneRain => (10, vec![3]),
            Self::Summon => (10, vec![0]),
            Self::Berserk([a, b]) => (10, vec![1, a.into(), b.into()]),
            Self::Barrier([a, b]) => (10, vec![2, a.into(), b.into()]),
        }
    }
}
impl Monster {
    /// 83483D、8348E4、835A5B 将 ETC 2 的原时长交给 4BACF0。读条与主体一起暂停。
    pub(super) fn ritual_gauge(&self) -> Option<i32> {
        if !self.native.casting {
            return None;
        }
        let elapsed = self.animation.frame_start_ms + self.animation.frame_elapsed_ms();
        Some(crate::character::casting::gauge_width(
            elapsed,
            self.animation.clip.duration_ms(),
        ))
    }

    /// 4C2948 达到满宽后只登记一次 EndOfCasting。提前退出由 +580 停表，不产生完成效果。
    pub(super) fn advance_ritual_gauge(&mut self, now: i32) -> Result<()> {
        if self.ritual_gauge().is_some_and(|w| w >= crate::character::casting::GAUGE_WIDTH) {
            self.native.casting = false;
            let clip = self.data.native.as_ref()
                .and_then(|n| n.end_of_casting.as_ref())
                .context("missing EndOfCasting")?;
            self.objects.effects.push(clip.AddDrawOnlyAniFromParent(
                now,
                self.position(),
                crate::character::casting::completion_offset(self.hit_height()),
                true,
            )?);
        }
        Ok(())
    }

    /// 833E80 施法期间的防御和回避共用施法状态，不保留被打断的加成。
    pub(super) fn praying(&self) -> bool {
        matches!(
            self.state,
            State::Ritual(Ritual::Summon | Ritual::TombStoneRain)
        )
    }
    /// 只有实际声明对应槽的派生对象才可重放专属状态。
    pub(super) fn ritual(&self, state: u8, args: &[i32]) -> Option<Ritual> {
        let n = self.data.native.as_ref()?;
        let r = match (self.info.monster_index, state, args) {
            (1010, 17, []) => Ritual::DrakeWait,
            (1010, 18, []) => Ritual::DrakeCommand,
            (50012 | 56417, 10, [3]) => Ritual::TombStoneRain,
            (id, 17, []) if can_sacrifice(id) => Ritual::Sacrifice,
            (263 | 55008, 18, &[a, b]) if self.native.repairs < 3 => Ritual::Repair([a.try_into().ok()?, b.try_into().ok()?]),
            (id, 10, [0]) if (native_rtti::zealot_father(id) || native_rtti::zealot_pope(id)) && self.native.casts < 3 => Ritual::Summon,
            (id, 10, &[1, a, b]) if native_rtti::zealot_pope(id) && self.native.assists < 3 => {
                Ritual::Berserk([a.try_into().ok()?, b.try_into().ok()?])
            }
            (id, 10, &[2, a, b]) if native_rtti::zealot_father(id) && self.native.assists < 3 => {
                Ritual::Barrier([a.try_into().ok()?, b.try_into().ok()?])
            }
            _ => return None,
        };
        n.extra.contains_key(&r.motion()).then_some(r)
    }
    /// 与主体共用朝向、缩放和遮挡顺序，附件独立计时。
    pub(super) fn native_layer(
        &mut self,
        slot: usize,
        layer: i32,
        offset: [i32; 2],
        now: i32,
    ) -> Result<()> {
        if let Some(m) = self.data.extra_motion(slot) {
            let rate = self.instance_scale();
            Self::attach_scaled_layer(&mut self.attached, m, layer, offset, now, 100., rate)?;
        }
        Ok(())
    }

    /// 7ABAA0 和本地怪物类均经 +104 挂接，按原层号插入并重启动画。
    pub(super) fn attach_layer(
        layers: &mut AttachedLayers,
        m: &Motion,
        layer: i32,
        offset: [i32; 2],
        now: i32,
    ) -> Result<()> {
        Self::attach_layer_at_speed(layers, m, layer, offset, now, 100.)
    }

    /// 4BBD80 末参为一时在首帧计时前套用当前动作速度，其他附层保留独立原速。
    pub(super) fn attach_layer_at_speed(
        layers: &mut AttachedLayers,
        m: &Motion,
        layer: i32,
        offset: [i32; 2],
        now: i32,
        speed: f32,
    ) -> Result<()> {
        Self::attach_scaled_layer(layers, m, layer, offset, now, speed, 1.)
    }

    /// +3B0 返回的是来源怪物动作表里的动画。即使 +104 挂到另一受体也不改用受体体型。
    fn attach_scaled_layer(
        layers: &mut AttachedLayers,
        m: &Motion,
        layer: i32,
        offset: [i32; 2],
        now: i32,
        speed: f32,
        instance_scale: f32,
    ) -> Result<()> {
        let mut clock = CreateAnimation(m.clip.clone(), now)?;
        clock.set_speed(speed)?;
        ProcAnimation(&mut clock, now)?;
        layers.push((
            crate::passive_object::AttachedAnimation {
                offset: [0; 2],
                scale: m.motion_scale * instance_scale,
                ground: false,
                path: m.body.clone(),
                clock,
                layer,
            },
            offset,
        ));
        layers.sort_by_key(|(a, _)| a.layer);
        Ok(())
    }
    /// 维修在入态时开始，施法只在回到站立时提交，受击打断不产生召唤。
    pub(super) fn enter_native(&mut self, previous: State, now: i32) -> Result<()> {
        self.native.reset_shots();
        if self.drake.is_some() {return self.enter_drake(previous,now)}
        self.native.casting = false;
        // 8358F0…835931 在检查控制权之前通知，两端均消费。15h 的创建仍只由控制端发起。
        if previous == State::Ritual(Ritual::TombStoneRain)
            && matches!(self.state, State::Waiting | State::Moving)
        {
            self.enter_timed_mode_16(now, 4000)?;
        }
        if self.state == State::Ritual(Ritual::TombStoneRain) {
            self.native.received_rain = false;
        }
        if self.hall().is_some() {
            return self.city_hall_state(previous, now);
        }
        if vehicle::vehicle(self.info.monster_index) {
            return self.vehicle_state(previous, now);
        }
        self.native.armor = self.native.berserk && matches!(self.state, State::Attack(_));
        if matches!(self.state, State::Attack(i) if self.data.skills[i].index <= 2) {
            self.native.sounds.push("BELIEVER_ATK");
        }
        if let State::Ritual(r @ (Ritual::Summon | Ritual::Berserk(_) | Ritual::Barrier(_))) =
            previous
            && matches!(self.state, State::Waiting | State::Moving)
        {
            if r == Ritual::Summon {
                self.native.summon_finished = true;
                self.native.casts = self.native.casts.saturating_add(1);
                // 8344DD 在切回站立时排入 48024，本帧的统一召唤处理只在控制端登记。
                if self.hp>0 && self.accepts_spirit_circle() {
                    let (id,level,_)=self.spirit_child().context("unknown zealot summon")?;
                    let [x,y,_]=self.position();
                    self.queue_native_summon(id,level,true,[x,y,0])?;
                }
            } else {
                self.native.pending.push(r);
            }
        }
        match self.state {
            State::Knockback(_) | State::Damage => self.bell = None,
            State::Ritual(Ritual::Repair(id)) => {
                self.native.last_repair = now.wrapping_sub(self.created);
                self.native.repairs = self.native.repairs.saturating_add(1);
                self.native.repair = Some((id, now));
                self.native.sounds.push("REPAIR_OBJECT");
            }
            State::Ritual(Ritual::Sacrifice) => {
                self.native.sacrifice = false;
                self.native.sacrifice_rows = 0;
                self.native.summoned = false;
                self.request_speech(24, Some(0), false);
            }
            State::Ritual(r) => {
                self.native.casting = true;
                self.native.sounds.push("BELIEVER_PRAY");
                // 8347BB 的父类请求返回后，8359DA 再向 +118 提交一次同名 RANDOM。
                if r == Ritual::TombStoneRain {
                    self.native.sounds.push("BELIEVER_PRAY");
                }
                if self.praying() {
                    self.native.sounds.push("SHIELD_FLASH");
                    self.native.summon_finished = false;
                    self.native.summoned = false;
                } else if matches!(r, Ritual::Barrier(_) | Ritual::Berserk(_)) {
                    // 8348F3 在入态时计次，受击打断同样消耗一次。
                    self.native.assists = self.native.assists.saturating_add(1);
                }
                self.native_layers(now)?;
            }
            _ => {}
        }
        Ok(())
    }
    /// 施法和狂暴共用三层 ANI 排序。
    fn native_layers(&mut self, now: i32) -> Result<()> {
        for (i, layer) in [(4, -100), (5, 100), (6, 200)] {
            self.native_layer(i, layer, [0; 2], now)?;
        }
        Ok(())
    }
    /// 501967 的攻击时钟独立于派生 AI，先检查攻击，再执行当前移动模式。
    pub(super) fn native_decision(
        &mut self,
        map: &CNRDMap,
        dt: i32,
        now: i32,
        target: [i32; 3],
        candidates: Option<Vec<(usize, Option<f32>, f32)>>,
        mut roll: impl FnMut() -> u32,
    ) -> Result<()> {
        let id = self.info.monster_index;
        if let Some(i) = candidates.and_then(|rows| vehicle::choose_attack(rows, &mut roll)) {
            self.right = self.data.direction(if vehicle::vehicle(id) {
                target[0] > self.position()[0]
            } else {
                target[0] >= self.position()[0]
            });
            // 835830 原攻击槽 3 在进入状态 8 前改为施法，05 直接写入 0A 和参数 3。
            if matches!(id, 50012 | 56417) && self.data.skills[i].index == 3 {
                self.switch(State::Ritual(Ritual::TombStoneRain), now)?;
            } else {
                self.switch(State::Attack(i), now)?;
            }
            return Ok(());
        }
        let point = if believer(id) || vehicle::vehicle(id) {
            self.native_mode_walk(map, Some(target), now, roll)?
        } else {
            self.native_destination(map, target, now, roll)
        };
        self.move_to(map, point, dt, now)
    }

    /// 501948…50195D 仅在超过 +2440 后重新选方向。攻击检查与走停抽取各有自己的时钟。
    pub(super) fn native_destination(
        &mut self,
        map: &CNRDMap,
        target: [i32; 3],
        now: i32,
        mut roll: impl FnMut() -> u32,
    ) -> Walk {
        use walking::Mode;
        if let Some(walk) = self.pending_walk(now) {
            return walk;
        }
        // 只有未接入独立思考时钟的龙类走此处。信徒和车辆由 +60C 选择模式。
        let mode = match self.control.heading.map(|h| h.mode) {
            Some(Mode::Approach) if roll() % 100 < 10 => Mode::Pursue,
            Some(Mode::Pursue) if roll() % 100 >= 1 => {
                Mode::Pursue
            }
            _ => Mode::Approach,
        };
        let x = self.position()[0];
        let edge = map.columns() as i32 * 16 - 80;
        let step = if mode == Mode::Approach && roll() % 100 >= 80 {
            [0; 2]
        } else if mode == Mode::Approach && (x < 80 || x > edge) {
            // 501A10 在地图两侧优先往内移动。
            [(x.clamp(80, edge.max(80)) - x).signum(), 0]
        } else {
            let step = self.approach_direction(map, target);
            if mode == Mode::Approach { self.approach_step(4, step, &mut roll) } else { step }
        };
        self.choose_walk(mode, step, now, roll)
    }
}
impl Battle {
    /// 83456F 在动作开始时挂接目标的恢复时钟。05 到达后即登记，避免首个长帧或 06 交接丢失进度。
    pub(super) fn start_repair(&mut self, team: u16, id: [u16; 2], start: i32) {
        if let Some(v) = self.monsters.iter_mut().find(|v| {
            v.identity() == id
                && v.hp > 0
                && !v.acknowledged
                && v.team() == team
                && vehicle::vehicle(v.info.monster_index)
        }) {
            let amount = (v.max_hp() as f32 * 0.3) as i32;
            v.sync.delayed.push((
                crate::character::equipment_effects::Restore::new(
                    true, false, amount, 0, 5000, start,
                ),
                None,
            ));
        }
    }
    /// 83456F 的恢复量由被修复对象控制者逐帧结算。16 只由施法者控制端提交。
    pub fn resolve_zealots(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        self.resolve_drake_command(player,now)?;
        use dnf_protocol::peer::{SummonMonster, SummonPacket};
        let local = self.local_actor();
        for i in 0..self.monsters.len() {
            let m = &mut self.monsters[i];
            if let Some(point) = m.native.thunder.take() {
                m.native.markers.push(point);
            }
            if (!m.native.markers.is_empty() || !m.native.lotus.is_empty())
                && m.master() == Some(local)
            {
                let markers = std::mem::take(&mut m.native.markers)
                    .into_iter()
                    .map(|[x, y]| (x, y, None));
                let lotus = std::mem::take(&mut m.native.lotus).into_iter().map(|data| {
                    (
                        i32::from(data.position[0]),
                        i32::from(data.position[1]),
                        Some(data),
                    )
                });
                for (x, y, data) in markers.chain(lotus) {
                    if !m.warning_in_bounds(map, x, y) {
                        continue;
                    }
                    let seat = self
                        .roster
                        .members
                        .iter()
                        .position(|v| *v == Some(local))
                        .context("missing monster controller")?;
                    let uid = summon::allocate(player, &Default::default())?;
                    let id = [dnf_protocol::peer::passive_network(seat as u8), uid];
                    let owner = m.identity();
                    let p = if let Some(data) = data.filter(|_| m.data.avalanche.is_some()) {
                        ridge::falling_warning(owner, id, data, m.right)
                    } else if let Some(data) = data.filter(|_|m.cold.is_some()) {
                        m.cold_warning(data,m.right,owner,id)
                    } else if let Some(data)=data.filter(|_|matches!(m.info.monster_index,902|904)) {
                        m.contract_marker(id,data)
                    } else if let Some(data) = data {
                        if data.direction == 4 {
                            thunder_warning((data.index,data.level,data.speed),owner,id,data.position,m.right)
                        } else {
                            lotus_warning(owner, id, data)
                        }
                    } else {
                        thunder_warning(
                            m.warning_template().context("missing thunder template")?,
                            owner,
                            id,
                            [x as i16, y as i16, 0],
                            m.right,
                        )
                    };
                    let extra = data.and_then(|d| m.higher_spirit_data(d.index));
                    let publish = self.roster.members.iter().flatten().any(|&v| v != local);
                    let message = if let (Some(data), Some(extra)) = (data, extra) {
                        // 4FAB37 取创建者 +CC 作标记方向，内层的方向一单独保留。
                        let p = StationaryObjectPacket { direction: m.right.into(), ..p };
                        let message = publish.then(|| p.message_with_additional_data(&data.with_additional_data(None, &extra)));
                        m.objects.monster_warning_with_data(pvf, owner, &p, extra, false, now)?;
                        message
                    } else {
                        m.objects.monster_warning(pvf, owner, &p, false, now)?;
                        publish.then(|| p.message())
                    };
                    m.objects.published.insert(id);
                    self.summons.shots.insert(id);
                    player.objects.summon_ids.insert(uid);
                    if let Some(message) = message {
                        self.summons.created.push(message);
                    }
                }
            }
            if !m.native.starfish.is_empty() {
                let requests = std::mem::take(&mut m.native.starfish);
                for (index, point) in requests {
                    let source = &self.monsters[i];
                    if source.master() == Some(local)
                        && source.hp > 0
                        && (0..map.columns() as i32 * 16).contains(&point[0])
                        && (0..map.rows() as i32 * 12).contains(&point[1])
                    {
                        let packet = source.starfish_packet(index, point, [u16::MAX; 2]);
                        self.summon(pvf, map, player, packet, now)?;
                    }
                }
            }
            let m = &mut self.monsters[i];
            if let Some((id, start)) = m.native.repair.take() {
                let team = m.team();
                self.start_repair(team, id, start);
            }
            let m = &mut self.monsters[i];
            if !m.native.sacrifice && m.native.pending.is_empty() {
                continue;
            }
            if m.native.sacrifice && m.master()==Some(local) && !m.native.summoned {
                if m.state == State::Ritual(Ritual::Sacrifice) && m.hp > 0 {
                    // 835146 先切状态五并传入动作五，+300D 保留到死亡淡出完成。
                    // 50B9CF 读取 +22D8。4C1650 初始化 FFFF，50166F 只由最后有效的角色归属写入。
                    m.killer = Some(m.control.attacker.unwrap_or(u16::MAX));
                    m.hp = 0;
                    m.switch(State::Down, now)?;
                    if let Some(d) = &mut m.death { d.action = 5; }
                } else if m.hp == 0 && m.death_ready() && m.native.sacrifice_rows == 0
                    && m.death.as_ref().is_some_and(|d|d.action==5) && !m.acknowledged
                {
                    // 50B958 → 834160 在 +5F8 读取标志，只有控制端生成。换主不重复已经开始的批次。
                    m.native.pending.push(Ritual::Sacrifice);
                }
            }
            for r in std::mem::take(&mut m.native.pending) {
                let m = &self.monsters[i];
                let team = m.team();
                match r {
                    Ritual::Barrier(id) | Ritual::Berserk(id) => {
                        if matches!(r, Ritual::Berserk(_)) {
                            self.monsters[i].native.sounds.push("BELIEVER_COMMAND");
                        }
                        let Some(v) = self.monsters.iter_mut().find(|v| {
                            v.identity() == id && v.hp > 0 && !v.acknowledged
                        }) else {
                            continue;
                        };
                        if matches!(v.info.monster_index, 260 | 263 | 55008 | 264) {
                            if matches!(r, Ritual::Berserk(_)) {
                                if !v.native.berserk {
                                    v.native.berserk = true;
                                    v.condition_warlike = 100;
                                    v.native.tint_since = Some(now);
                                    v.native.sounds.push("BELIEVER_COMMAND");
                                    v.native_layers(now)?;
                                }
                            } else {
                                v.native.barrier = 5;
                                v.native.tint_since = Some(now);
                            }
                        }
                    }
                    Ritual::Sacrifice if m.master()==Some(local) && m.hp==0 && !m.native.summoned => {
                        let mut random = |n: u32| player.runtime.damage.random_value() % n;
                        let count = 2 + random(2);
                        let source = m.identity();
                        let inherited = m.inheritance();
                        let mut rows = Vec::with_capacity(count as usize);
                        for _ in 0..count {
                            let mut p = m.position();
                            let data = summon::starfish_launch(&mut random);
                            p[2] += 20;
                            p[1] = (p[1] + random(20) as i32 - 10)
                                .clamp(0, map.rows() as i32 * 12 - 1);
                            p[0] = (p[0] + random(40) as i32 - 20)
                                .clamp(0, map.columns() as i32 * 16 - 1);
                            let index = [250, 252][random(2) as usize];
                            rows.push(SummonMonster {
                                index, action:1, data,
                                level: m.info.monster_level,
                                identity: [u16::MAX; 2],
                                direction: u8::from(m.right),
                                position: p.map(|x| x as i16),
                                parameters: None,
                                factory_argument: 0,
                                field_2d50: 0,
                            });
                        }
                        // 833970 对每一只分别调用 4FAB70。4FAC9E…4FAD5C 每次写一个 16h、数量一。
                        for row in rows {
                            let packet = SummonPacket {
                                channel: false, source, inherited, team, monsters: vec![row],
                            };
                            self.summon(pvf, map, player, packet, now)?;
                        }
                        self.monsters[i].native.summoned = true;
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

use dnf_protocol::peer::{StationaryObjectPacket, WarningChild, WarningData};
impl Monster {
    /// 8398F0、839A10 的四点围绕合法目标展开，最外侧预警允许越过地图边缘。
    pub(super) fn warning_in_bounds(&self, map: &CNRDMap, x: i32, y: i32) -> bool {
        let [dx, dy] = match self.state {
            _ if self.info.monster_index==502 => [100,0],
            _ if self.info.monster_index==50007 => [25,25],
            _ if native_rtti::keraha(self.info.monster_index) && !matches!(self.state, State::Attack(_)) => [100, 100],
            State::Waiting | State::Moving if self.data.attack_motion.kinol.is_some() => [25, 25],
            State::Attack(i) if self.info.monster_index == 3002 => {
                match self.data.skills[i].index {
                    13 => [71, 51],
                    14 => [40, 30],
                    _ => [0, 0],
                }
            }
            State::Attack(i) if native_rtti::keraha(self.info.monster_index) => {
                match self.data.skills[i].index {
                    1 => [200, 0],
                    2 => [60, 50],
                    _ => [0, 0],
                }
            }
            _ => [0, 0],
        };
        (-dx..map.columns() as i32 * 16 + dx).contains(&x)
            && (-dy..map.rows() as i32 * 12 + dy).contains(&y)
    }

    /// 7FFA84 在攻击三进入第五帧绑定当前目标，不经过命中抽取。
    fn warning_template(&self) -> Option<(u16, i32, i16)> {
        if self.info.monster_index==50007 {return Some(sius::THUNDER)}
        if self.lord.is_some() && self.state==State::Custom(0) {return Some(lord_of_light::THUNDER)}
        if let Some((level, speed)) = self.data.attack_motion.kinol {
            return Some((30070, level, speed));
        }
        if native_rtti::keraha(self.info.monster_index) {
            return Some((30059, self.info.monster_level.into(), 100));
        }
        if self.info.monster_index == 17 {
            return match self.state {
                State::Attack(i) if self.data.skills[i].index == 2 => Some((30303,10,100)),
                _ => Some((30070,10,200)),
            };
        }
        if native_rtti::evil_eye(self.info.monster_index) {
            Some((30303, 10, 100))
        } else {
            self.thunder().map(|(id, level, _)| (id, level, 100))
        }
    }
    /// E22F5C、E23D7C 的 +268 分别经 833990、833B30 选择落雷模板、等级与百分比。
    pub(super) fn thunder(&self) -> Option<(u16, i32, u32)> {
        match self.info.monster_index {
            id if native_rtti::pope_thunder(id) => Some((30073, 3, 50)),
            id if native_rtti::light_thunder(id) => Some((30074, 10, 30)),
            _ => None,
        }
    }
    /// 833990、833B30 只认状态八的原始攻击槽零。
    pub(super) fn contact_thunder(&self) -> Option<u32> {
        let State::Attack(i) = self.state else { return None };
        if self.data.skills[i].index != 0 { return None }
        self.thunder().map(|(_,_,chance)|chance)
    }
    /// +268 在 507FA0 之前逐目标判定。即使 STUCK 也按被碰撞对象的坐标生成预警。
    pub(super) fn roll_thunder(&mut self, [x,y,_]:[i32;3], roll:impl FnOnce()->u32) {
        if self.contact_thunder().is_some_and(|chance|roll()%100 < chance) {
            self.native.markers.push([x,y]);
        }
    }
}
/// 8339E7 和 833B87 在命中点地面建立模式 1 的预警，结束后按派生类选择落雷。
fn thunder_warning(
    (index, level, speed): (u16, i32, i16),
    owner: [u16; 2],
    identity: [u16; 2],
    position: [i16; 3],
    right: bool,
) -> StationaryObjectPacket<24> {
    StationaryObjectPacket {
        owner: Some(owner),
        identity,
        index: 48012,
        parameter: 1,
        position,
        direction: right.into(),
        data: WarningData {
            index,
            level,
            position,
            direction: 4,
            speed,
        }
        .encode(),
    }
}
impl Battle {
    /// 回放控制端发出的预警。按原攻击槽和标记数据核对，不能重复施放。
    pub fn receive_monster_warning(
        &mut self,
        pvf: &Archive,
        sender: u16,
        p: &StationaryObjectPacket<24>,
        map: &CNRDMap,
        now: i32,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        let [x, y, z] = p.position.map(i32::from);
        if sender == self.local_actor()
            || p.identity[0] != dnf_protocol::peer::passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || z != 0
        {
            return Ok(false);
        }
        for m in &mut self.monsters {
            if let Some(accepted)=m.objects.receive_cloud_warning(p,now)? {return Ok(accepted);}
            if let Some(accepted)=m.objects.receive_bone_warning(p,now)? {return Ok(accepted);}
        }
        let monster_count = self.monsters.len();
        let members = self.roster.members.iter().flatten().count();
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && (m.cold.is_some() || m.avalanche.is_some() || m.tree.is_some() || m.warning_template().is_some() || m.info.monster_index == 3002 || m.data.flower.is_some() || m.info.monster_index==902)
                && m.master() == Some(sender)
                && m.hp > 0
                && !m.acknowledged
        }) else {
            return Ok(false);
        };
        if m.info.monster_index==902 {
            return m.receive_contract_marker(pvf,p.identity,[x,y],&p.message().body,map,now)
        }
        if m.cold.is_some() {
            let Ok(data)=WarningData::header(&p.data) else {return Ok(false)};
            if !m.warning_in_bounds(map,x,y)
                || !m.accepts_cold_warning(data,members+self.apcs.len())
                || *p!=m.cold_warning(data,m.right,m.identity(),p.identity) {return Ok(false)}
            m.objects.monster_warning(pvf,m.identity(),p,true,now)?;
            m.receive_cold_warning(data.index);
            return Ok(true);
        }
        if m.avalanche.is_some() {
            if !m.warning_in_bounds(map,x,y) {return Ok(false);}
            return m.receive_avalanche(pvf,p,members,now);
        }
        if m.tree.is_some() {
            let Ok(data)=WarningData::header(&p.data) else {return Ok(false)};
            if !m.warning_in_bounds(map,x,y) || *p!=lotus_warning(m.identity(),p.identity,data)
                || !m.accept_tree_warning(data,now) {return Ok(false)}
            m.objects.monster_warning(pvf,m.identity(),p,true,now)?;
            return Ok(true);
        }
        // 842CF0 的最后几组雷可能晚于咆哮动作，按各自的预警正文和次数验收。
        if m.info.monster_index==17 {
            let Ok(data)=WarningData::header(&p.data) else{return Ok(false)};
            let laser=data.index==30303;
            let template=if laser {(30303,10,100)}else{(30070,10,200)};
            let limit=m.metacow_warning_count();
            let v=m.vilmark.as_mut().unwrap();
            if (if laser {v.received_laser}else{v.received_thunder>=limit})
                || *p!=thunder_warning(template,m.identity(),p.identity,p.position,p.direction.initial_right())
                || !m.warning_in_bounds(map,x,y) {return Ok(false)}
            m.objects.monster_warning(pvf,m.identity(),p,true,now)?;
            let v=m.vilmark.as_mut().unwrap();
            if laser {v.received_laser=true;v.feedback=true;}else{v.received_thunder+=1;}
            return Ok(true);
        }
        // 7D3E40 的根刺也走 4FAA40；15 可先于 05 到达，不能要求观察者已经换到攻击一。
        if m.data.flower.is_some() {
            let Ok(data) = WarningData::header(&p.data) else { return Ok(false) };
            if data.index != 30351 || data.level != 0 || data.position[2] != 0
                || data.direction > 1 || data.speed != 100 || !m.warning_in_bounds(map,x,y)
                || *p != lotus_warning(m.identity(),p.identity,data)
            { return Ok(false) }
            m.objects.install_native_scene(m.identity(),m.objects.snapshot());
            m.objects.monster_warning(pvf,m.identity(),p,true,now)?;
            return Ok(true);
        }
        // 852D03 在状态 17 只播放提示。每条事件只允许一个普通 48012，不改变当前动作。
        if m.native.kinol_events > 0
            && let Some((level, speed)) = m.data.attack_motion.kinol
        {
            let center = m.position();
            if !m.warning_in_bounds(map, x, y)
                || (x - center[0]).abs() > 325
                || (y - center[1]).abs() > 325
                || *p
                    != thunder_warning(
                        (30070, level, speed),
                        m.identity(),
                        p.identity,
                        p.position,
                        p.direction.initial_right(),
                    )
            {
                return Ok(false);
            }
            m.objects.monster_warning(pvf, m.identity(), p, true, now)?;
            m.native.kinol_events -= 1;
            return Ok(true);
        }
        if native_rtti::keraha(m.info.monster_index) && m.warning_in_bounds(map, x, y) {
            let speed = if m.low_health_condition() { 130 } else { 100 };
            let (level, owner) = (m.info.monster_level.into(), m.identity());
            let valid = |speed| *p == thunder_warning((30059, level, speed),
                owner, p.identity, p.position, p.direction.initial_right());
            let [cx, cy, _] = m.position();
            let cross = sorceress::cross([cx, cy]).iter().position(|&pos| pos == [x, y]);
            if let Some(caster) = &mut m.sorceress {
                if let Some(bit) = cross
                    && speed == 130 && valid(100)
                    && now.wrapping_sub(caster.hit.unwrap_or(m.created)) > 10_000
                    && caster.received_cross & (1 << bit) == 0 {
                    caster.received_cross |= 1 << bit;
                    m.objects.monster_warning(pvf, m.identity(), p, true, now)?;
                    return Ok(true);
                }
                if caster.receive_spike && valid(speed) {
                    caster.receive_spike = false;
                    m.objects.monster_warning(pvf, m.identity(), p, true, now)?;
                    return Ok(true);
                }
            }
        }
        if m.info.monster_index==50007 {
            if !m.warning_in_bounds(map,x,y) || *p!=thunder_warning(sius::THUNDER,m.identity(),p.identity,p.position,p.direction.initial_right()) {
                return Ok(false);
            }
            m.objects.monster_warning(pvf,m.identity(),p,true,now)?;
            return Ok(true);
        }
        if m.lord.is_some() {
            let [cx,cy,_]=m.position();
            if !(-201..199).contains(&(x-cx)) || !(-51..49).contains(&(y-cy)) {return Ok(false)}
        }
        if m.eye_closed() || m.lord.is_some() {
            // 7FF6CA 严格大于 500 ms，每轮至多十个预警，不能沿用槽三的单发上限。
            if m.native.received_warning >= 10 || !m.warning_in_bounds(map, x, y)
                || *p != thunder_warning(m.warning_template().unwrap(),m.identity(),p.identity,p.position,p.direction.initial_right()) {
                return Ok(false);
            }
            m.objects.monster_warning(pvf,m.identity(),p,true,now)?;
            m.native.received_warning += 1;
            return Ok(true);
        }
        let State::Attack(i) = m.state else {
            return Ok(false);
        };
        if m.info.monster_index == 3002 {
            let Ok(data) = WarningData::header(&p.data) else {
                return Ok(false);
            };
            let level = i32::from(m.identity()[1]);
            let limit = match (
                m.data.skills[i].index,
                data.index,
                data.speed,
                data.position[2],
            ) {
                (12, 30028, 200, 450) if data.level == level && data.direction <= 1 => 1,
                (13, 30029, 200, 399..=598) if data.level == level && data.direction <= 1 => 4,
                (14, 1029, 130, 300..) if (0..5).contains(&data.level) && data.direction <= 1 => 5,
                _ => return Ok(false),
            };
            // 820C8E 的 11h 包含非角色的活动对象，收包端不按本帧视野重新筛选。
            if usize::from(m.native.received_warning)
                >= (limit * (members + self.apcs.len() + monster_count.saturating_sub(1))).min(usize::from(u8::MAX))
                || !m.warning_in_bounds(map, x, y)
                || *p != lotus_warning(m.identity(), p.identity, data)
            {
                return Ok(false);
            }
            m.objects.monster_warning(pvf, m.identity(), p, true, now)?;
            m.native.received_warning += 1;
            m.attack_motion.emitted = 1;
            return Ok(true);
        }
        let count = match (m.info.monster_index, m.data.skills[i].index) {
            (_, 2) if m.data.attack_motion.kinol.is_some() => 8,
            (_, 1) if m.data.attack_motion.kinol.is_some() => 4,
            (id, 1 | 2) if native_rtti::keraha(id) => 4,
            (id, 3) if native_rtti::evil_eye(id) => 1,
            (_, 0) if m.thunder().is_some() => (self.roster.members.iter().flatten().count()
                + self.apcs.len() + monster_count.saturating_sub(1)).min(usize::from(u8::MAX)) as u8,
            _ => return Ok(false),
        };
        if !m.warning_in_bounds(map, x, y)
            || m.native.received_warning >= count
            || *p
                != thunder_warning(
                    m.warning_template().context("missing thunder template")?,
                    m.identity(),
                    p.identity,
                    p.position,
                    p.direction.initial_right(),
                )
        {
            return Ok(false);
        }
        m.objects.monster_warning(pvf, m.identity(), p, true, now)?;
        m.native.received_warning += 1;
        // 7FFAA5 普通槽三只消费一次。闭眼阶段的间隔另由 7FF6AC 在控制端更新。
        if native_rtti::evil_eye(m.info.monster_index) {
            m.native.fired = true;
            m.native.sounds.extend(["EYE_APPEAR", "BEFORE_THUNDER"]);
        }
        Ok(true)
    }
    /// 6CBDD9 的方向由预警决定，校验父对象和标记中保存的目标、等级与位置。
    pub fn receive_monster_warning_child(
        &mut self,
        sender: u16,
        packet: &WarningChild,
        now: i32,
    ) -> Result<bool> {
        let (owner, identity) = match packet {
            WarningChild::Stationary(p) | WarningChild::Additional(p, _) => (p.owner, p.identity),
            WarningChild::Moving(p) if p.secondary == [u16::MAX, 0] => (Some(p.owner), p.identity),
            _ => return Ok(false),
        };
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        if sender == self.local_actor()
            || identity[0] != dnf_protocol::peer::passive_network(seat as u8)
            || identity[1] == u16::MAX
            || self.has_object(identity)
        {
            return Ok(false);
        }
        // 原生黑云保存为实际 OBJ 直接来源，不能用外层怪物重写其 +198。
        if let Some(m) = self.monsters.iter_mut().find(|m| {
            owner.is_some_and(|id| id != m.identity() && m.objects.has_warning_owner(id))
        }) {
            let previous = std::mem::replace(&mut m.objects.remote, true);
            let received = m.objects.receive_warning_child(packet, now);
            m.objects.remote = previous;
            return received;
        }
        // 由 receive_warning_child 核对实际已登记的预警、创建者和子对象参数。
        let Some(m) = self.monsters.iter_mut().find(|m| Some(m.identity()) == owner) else {
            return Ok(false);
        };
        let accepted = m.objects.receive_warning_child(packet, now)?;
        if accepted {
            // 4AA360：延迟创建仍继承实际怪物的攻击属性，与本地 publish_impacts 使用同一入口。
            let attack = m.attack_values();
            let owner = m.identity();
            let team=m.team();
            let o = m.objects.instances.iter_mut().find(|o|o.local_identity()==identity).context("missing monster warning child")?;
            o.team=Some(team.into());
            o.inherit_monster(&attack);
            o.set_monster_creator(owner);
        }
        Ok(accepted)
    }
}

use crate::passive_object::tombstone::Shower;
impl Monster {
    /// 835934 仅在 0A(3) 正常返回站立时由控制端创建一次。15 在同帧的站立通知之前发出。
    pub(super) fn start_shower(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        let def = self
            .data
            .native
            .as_ref()
            .and_then(|n| n.rain.as_ref())
            .context("missing rain")?
            .emitter
            .clone();
        let pos = self.position();
        let id = self.native_stationary(
            player,
            party,
            now,
            self.identity(),
            def,
            pos,
            self.right.into(),
            TOMBSTONE_LEVEL,
            false,
        )?;
        self.native.shower = Some(Shower::new(id, pos, now));
        Ok(())
    }
    /// 649280、43EE00 沿 +198 取根创建者。雨区与投下的墓碑均使用传教士的身份。
    pub(super) fn advance_shower(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        let team = self.team();
        let Some(s) = self.native.shower.as_mut() else {
            return Ok(());
        };
        if !self
            .objects
            .instances
            .iter()
            .any(|o| o.id == s.id && !o.dead)
        {
            self.native.shower = None;
            return Ok(());
        }
        let def = self
            .data
            .native
            .as_ref()
            .and_then(|n| n.rain.as_ref())
            .context("missing tombstone")?;
        let (next, end) = if party.controller {
            s.advance(def, now, map, team, || player.runtime.damage.random_value())
        } else {
            (None, s.advance_remote(def, now))
        };
        if let Some((position, right)) = next {
            self.native_stationary(
                player,
                party,
                now,
                self.identity(),
                def.stone.clone(),
                position,
                right.into(),
                TOMBSTONE_LEVEL,
                false,
            )?;
        }
        if end
            && let Some(s) = self.native.shower.take()
            && let Some(o) = self.objects.instances.iter_mut().find(|o| o.id == s.id)
        {
            o.destroy()?;
        }
        Ok(())
    }
}
impl Battle {
    /// 944F0D 只允许施法控制者创建雨区。校验子对象等级、雨区范围及最大生成数，远端不再抽位置。
    pub fn receive_tombstone(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        use dnf_protocol::peer::passive_network;
        let Some(seat) = self.roster.members.iter().position(|s| *s == Some(sender)) else {
            return Ok(false);
        };
        if self.local_actor() == sender
            || p.identity[0] != passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || p.parameter != TOMBSTONE_LEVEL
            || !p.direction.horizontal()
            || self.has_object(p.identity)
            || self.summons.shots.contains(&p.identity)
        {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner && !m.acknowledged && m.master() == Some(sender)
        }) else {
            return Ok(false);
        };
        let Some(def) = m.data.native.as_ref().and_then(|n| n.rain.as_ref()) else {
            return Ok(false);
        };
        let pos = p.position.map(i32::from);
        let template = match p.index {
            20014
                if !m.native.received_rain
                    && m.hp > 0
                    && m.state == State::Ritual(Ritual::TombStoneRain)
                    && pos == m.position() =>
            {
                def.emitter.clone()
            }
            20015
                if m.native.shower.as_mut().is_some_and(|s| {
                    crate::global::object::IsExistObject(&m.objects, s.id)
                        && s.accept(def, pos)
                }) =>
            {
                def.stone.clone()
            }
            _ => return Ok(false),
        };
        let id = m.install_stationary(p, template, now)?;
        if p.index == 20014 {
            m.native.received_rain = true;
            m.native.shower = Some(Shower::new(id, pos, now));
        }
        self.summons.shots.insert(p.identity);
        Ok(true)
    }
}

/// 81F77D、81F8A4、81FA5E 地面预警与实际物件共用 XY，物件的 Z 仅写进 24 字节头。
pub(super) fn lotus_warning(
    owner: [u16; 2],
    identity: [u16; 2],
    data: WarningData,
) -> StationaryObjectPacket<24> {
    let [x, y, _] = data.position;
    StationaryObjectPacket {
        owner: Some(owner),
        identity,
        index: 48012,
        parameter: 1,
        position: [x, y, 0],
        direction: (data.direction == 1).into(),
        data: data.encode(),
    }
}

impl Monster {
    /// 820C54、81F5D0。按敌方活动对象顺序抽取，控制端整轮未抽中才重试。
    pub(super) fn lotus_attack(
        &mut self,
        slot: usize,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        targets: &[([u16;2], [i32;3])],
        now: i32,
    ) -> Result<()> {
        let owner = self.identity();
        // 408880 读取来源对象号，供触手注销时找到巢穴。
        let level = i32::from(owner[1]);
        self.attack_motion.emitted = 1;
        let starfish = if slot == 14 {
            self.starfish_count(party)
        } else {
            0
        };
        for _ in 0..1000 {
            let mut fired = false;
            for &(_, [x, y, z]) in targets {
                let mut draw = |n: u32| (player.runtime.damage.random_value() % n) as i32;
                if slot != 14 && draw(100) >= 75 {
                    continue;
                }
                if slot == 15 {
                    self.native_stationary(
                        player,
                        party,
                        now,
                        owner,
                        self.data.attack_motion.stationary[&1025].clone(),
                        [0, y, 500],
                        false.into(),
                        level,
                        false,
                    )?;
                    fired = true;
                    continue;
                }
                let count = match slot {
                    13 => 2 + draw(3),
                    14 => 5,
                    _ => 1,
                };
                for _ in 0..count {
                    let (index, level, position, speed, direction) = match slot {
                        12 => (30028, level, [x, y, 450], 200, u8::from(draw(2) == 0)),
                        13 => (
                            30029,
                            level,
                            [x + draw(140) - 71, y + draw(100) - 51, 399 + draw(200)],
                            200,
                            u8::from(self.right),
                        ),
                        14 if draw(100) < 75 => (
                            1029,
                            draw(5),
                            [x + draw(81) - 40, y + draw(61) - 30, z + 300 + draw(200)],
                            130,
                            u8::from(self.right),
                        ),
                        _ => continue,
                    };
                    self.native.lotus.push(WarningData {
                        index,
                        level,
                        position: position.map(|v| v as i16),
                        direction,
                        speed,
                    });
                    fired = true;
                }
                if slot == 14 {
                    fired |=
                        self.draw_starfish([x, y, z], starfish + self.native.starfish.len(), draw);
                    // 81FC7A 每个目标检查本轮发射标志。只有控制端会在 81FA5E 或 81FC6D 置位。
                    if fired {
                        self.objects.outputs.push((0, self.position(), self.right, crate::action::Command::Shake([3,2000])));
                    }
                } else if matches!(slot, 12 | 13) {
                    // 81F795、81F8C5 每个选中目标创建完整组预警后只发一次 18。
                    use dnf_protocol::peer::{ObjectMessage, SetStatePacket};
                    self.native.sounds.push("TRAP_OCTOPUS_READY");
                    if !party.others.is_empty() {
                        let packet = SetStatePacket {
                            network_id: owner[0],
                            object_id: owner[1],
                            state: 18,
                            arguments: vec![],
                        };
                        party.summons.created.push(ObjectMessage::State(packet).message()?);
                    }
                }
            }
            if fired {
                break;
            }
        }
        Ok(())
    }
}

impl Monster {
    /// 820460、8205E7 按网络号、实例号、异常编号写入三元组，尾项只有 FFFF。
    pub(super) fn send_lotus_mind(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
    ) -> Result<()> {
        use dnf_protocol::peer::{ObjectMessage, SetStatePacket};
        let mut args = vec![];
        for ([network, id], _) in self.visible_active_enemies(player, party, apcs) {
            let status = lotus::MIND[(player.runtime.damage.random_value() % 3) as usize] as i32;
            args.extend([i32::from(network), i32::from(id), status]);
        }
        if args.is_empty() {
            return Ok(());
        }
        args.push(0xffff);
        if !party.others.is_empty() {
            let [network_id, object_id] = self.identity();
            let packet = SetStatePacket {
                network_id,
                object_id,
                state: 19,
                arguments: args.clone(),
            };
            party
                .summons
                .created
                .push(ObjectMessage::State(packet).message()?);
        }
        self.native.mind = args;
        Ok(())
    }

    /// 81FD31、81FF40 状态 19 是一次性事件，主体仍为原攻击 16。拒绝截断及重复的席位。
    pub(super) fn receive_lotus_mind(&mut self, args: Vec<i32>) -> bool {
        if !matches!(self.state,State::Attack(i) if self.data.skills[i].index==16)
            || self.hp <= 0
            || self.attack_motion.emitted != 0
            || args.last() != Some(&0xffff)
            || args.len() < 4
            || args.len() % 3 != 1
        {
            return false;
        }
        let mut ids = std::collections::BTreeSet::new();
        if !args.chunks_exact(3).all(|t| {
            if !matches!(t, [0..=65534, 0..=65534, 15 | 8 | 3]) {return false}
            let id = [t[0] as u16, t[1] as u16];
            ids.insert(id) && id != self.identity() && (id[0] == 0x111
                || self.target_order.contains_key(&crate::action::Key::Character(id))
                || self.target_order.contains_key(&crate::action::Key::Monster(id)))
        }) {
            return false;
        }
        self.native.mind = args;
        self.attack_motion.emitted = 1;
        true
    }

    /// 81FD80 既有混乱、睡眠、眩晕互斥。81FDBC 查询部位 17 的 CNEquipmentHyperJammer。
    /// 81FDFF 取异常等级 8，目标控制端走 4BFADF 的公共请求，副本等目标的异常包。
    pub(super) fn apply_lotus_mind(&self, player: &mut PlayerCharacter, local: bool) -> Result<()> {
        use crate::character::active_status::ActiveStatus;
        if local && Self::hyper_jammer(player) { return Ok(()); }
        let r = &mut player.runtime;
        let Some(id) = r.network_identity else {
            return Ok(());
        };
        if !IsMyControlObject(r)
            || r.hp.dead
            || lotus::MIND.iter().any(|&s| IsValidActiveStatus(r, s))
        {
            return Ok(());
        }
        if let Some(t) = self.native.mind.chunks_exact(3).find(|t| t[..2] == id.map(i32::from)) {
            let kind = ActiveStatus::from_id(t[2])?;
            let slot = kind.parameters(&r.resources.statuses.table, 8, r.queue.object_flags);
            sendSetActiveStatusPacket(r, &slot, self.status_source())?;
        }
        Ok(())
    }
}

impl Monster {
    /// 852600 经 +2C、+1D0 和 +51C 选敌，每个通过的对象独立抽取两轴落点和一次提示。
    pub(super) fn kinol_targets(
        &mut self,
        targets: &[events::AttackTarget],
        party: &mut PartyFrame<'_>,
        mut draw: impl FnMut() -> u32,
    ) -> Result<()> {
        use dnf_protocol::peer::{ObjectMessage, SetStatePacket};
        let [network_id, object_id] = self.identity();
        for t in targets.iter().chain(party.map_targets) {
            if self.team() == t.team
                || crate::global::motion::GetDistanceObject(self.position(), t.position, false) > 300
                || draw() % 100 < 50
            {
                continue;
            }
            let [x, y, _] = t.position;
            self.native
                .markers
                .push([x + (draw() % 50) as i32 - 25, y + (draw() % 50) as i32 - 25]);
            self.native.sounds.push("BEFORE_THUNDER");
            if !party.others.is_empty() {
                let p = SetStatePacket {
                    network_id,
                    object_id,
                    state: 17,
                    arguments: vec![],
                };
                party
                    .summons
                    .created
                    .push(ObjectMessage::State(p).message()?);
            }
        }
        Ok(())
    }
}
