//! 623150 只广播给同队存活的 CNZealot。目标使用钟声响起时的位置。
use super::*;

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
            m.native.movement = None;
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
    matches!(id,260..=266|50009..=50012|55008|55024|60102|61433|61434|56414..=56417)
}
/// 83594F 传入的等级取自施法结束前的状态 0Ah。
pub(super) const TOMBSTONE_LEVEL: i32 = 10;
pub(super) struct Native {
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
    pub hall: Option<Box<city_hall::Instance>>,
    pub shower: Option<crate::passive_object::tombstone::Shower>,
    received_rain: bool,
    pub barrier: u8,
    pub berserk: bool,
    pub sacrifice: bool,
    pub thunder: Option<[i32; 2]>,
    received_warning: bool,
    repairs: u8,
    last_repair: i32,
    pub repair: Option<([u16; 2], i32)>,
    casts: u8,
    pending: Vec<Ritual>,
    pub sounds: Vec<&'static str>,
    pub fired: bool,
    pub guide: Option<u32>,
    pub received_laser: u8,
    pub flame: Option<crate::particle::Emitter>,
    pub audio: Vec<Option<&'static str>>,
    pub fragments: bool,
    pub damage: bool,
    pub trail_emitted: bool,
    pub movement: Option<(u8, [i32; 3])>,
}
/// 834100、834419。05 的参数保持网络域与对象号分离。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ritual {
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
            Self::Sacrifice => (0x11, vec![]),
            Self::Repair(id) => (0x12, id.map(i32::from).to_vec()),
            Self::TombStoneRain => (10, vec![3]),
            Self::Summon => (10, vec![0]),
            Self::Berserk([a, b]) => (10, vec![1, a.into(), b.into()]),
            Self::Barrier([a, b]) => (10, vec![2, a.into(), b.into()]),
        }
    }
}
impl Monster {
    /// 833E80 施法期间的防御和回避共用施法状态，不保留被打断的加成。
    pub(super) fn praying(&self) -> bool {
        matches!(
            self.state,
            State::Ritual(
                Ritual::Summon | Ritual::TombStoneRain | Ritual::Barrier(_) | Ritual::Berserk(_)
            )
        )
    }
    /// 只有实际声明对应槽的派生对象才可重放专属状态。
    pub(super) fn ritual(&self, state: u8, args: &[i32]) -> Option<Ritual> {
        let n = self.data.native.as_ref()?;
        let r = match (self.info.monster_index, state, args) {
            (50012 | 56417, 10, [3]) => Ritual::TombStoneRain,
            (260 | 264 | 60102, 17, []) => Ritual::Sacrifice,
            (263 | 55008, 18, &[a, b]) => Ritual::Repair([a.try_into().ok()?, b.try_into().ok()?]),
            (261 | 262 | 265 | 266 | 55024 | 61433 | 61434, 10, [0]) => Ritual::Summon,
            (262 | 266 | 61434, 10, &[1, a, b]) => {
                Ritual::Berserk([a.try_into().ok()?, b.try_into().ok()?])
            }
            (261 | 265 | 55024 | 61433, 10, &[2, a, b]) => {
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
        if let Some(m) = self.data.native.as_ref().and_then(|n| n.extra.get(&slot)) {
            let mut clock = CNRDAnimation::new(m.clip.clone(), now)?;
            clock.advance(now)?;
            self.attached.push((
                crate::passive_object::AttachedAnimation {
                    offset: [0; 2],
                    scale: 1.,
                    ground: false,
                    path: m.body.clone(),
                    clock,
                    layer,
                },
                offset,
            ));
            self.attached.sort_by_key(|(a, _)| a.layer);
        }
        Ok(())
    }
    /// 维修在入态时开始，施法只在回到站立时提交，受击打断不产生召唤。
    pub(super) fn enter_native(&mut self, previous: State, now: i32) -> Result<()> {
        self.native.fired = false;
        self.native.received_laser = 0;
        if self.state == State::Ritual(Ritual::TombStoneRain) {
            self.native.received_rain = false;
        }
        self.native.received_warning = false;
        if self.hall().is_some() {
            return self.city_hall_state(previous, now);
        }
        if vehicle::vehicle(self.info.monster_index) {
            return self.vehicle_state(previous, now);
        }
        if let State::Ritual(r @ (Ritual::Summon | Ritual::Berserk(_) | Ritual::Barrier(_))) =
            previous
            && matches!(self.state, State::Waiting | State::Moving)
        {
            if r == Ritual::Summon {
                self.native.casts = self.native.casts.saturating_add(1);
            }
            self.native.pending.push(r);
        }
        match self.state {
            State::Knockback(_) | State::Damage => self.bell = None,
            State::Ritual(Ritual::Repair(id)) => {
                self.native.last_repair = now;
                self.native.repairs = self.native.repairs.saturating_add(1);
                self.native.repair = Some((id, now));
                self.native.sounds.push("REPAIR_OBJECT");
            }
            State::Ritual(Ritual::Sacrifice) => {}
            State::Ritual(_) => {
                self.native.sounds.push("BELIEVER_PRAY");
                self.native_layers(now)?;
            }
            _ if self.native.berserk => self.native_layers(now)?,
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
    /// 8356D0 与 8356F0 系列先检查同队候选，走到维修范围后使用 12h。
    pub(super) fn native_decision(
        &mut self,
        map: &CNRDMap,
        party: &PartyFrame<'_>,
        dt: i32,
        now: i32,
        target: [i32; 3],
        candidates: Option<Vec<(usize, Option<f32>, f32)>>,
        mut roll: impl FnMut() -> u32,
    ) -> Result<()> {
        let id = self.info.monster_index;
        let team = self.team();
        let peers = party
            .before
            .iter()
            .chain(party.after)
            .filter(|m| m.hp > 0 && !m.acknowledged && m.team() == team && m.visible());
        let ready = !self.native.berserk && self.native.barrier == 0;
        let ritual = match id {
            260 | 264 | 60102 if self.low_health_condition() && ready && roll() % 300 < 5 => {
                Some(Ritual::Sacrifice)
            }
            263 | 55008
                if self.native.repairs < 3 && now.wrapping_sub(self.native.last_repair) >= 7000 =>
            {
                if let Some(v) = peers
                    .filter(|m| vehicle::vehicle(m.info.monster_index))
                    .min_by_key(|m| m.hp)
                    && (v.hp as f32) < v.max_hp() as f32 * 0.3
                {
                    if object_distance(self.position(), v.position()) > 100 {
                        self.move_to(map, v.position(), dt, now)?;
                        return Ok(());
                    }
                    Some(Ritual::Repair(v.identity()))
                } else {
                    None
                }
            }
            261 | 262 | 265 | 266 | 55024 | 61433 | 61434 => {
                if matches!(self.condition, Some([0, _] | [2, 0]))
                    && self.native.casts < 3
                    && peers
                        .clone()
                        .filter(|m| {
                            m.summon
                                .as_ref()
                                .is_some_and(|s| s.source == Some(self.identity()))
                        })
                        .count()
                        < 2
                    && roll() % 300 < 20
                {
                    Some(Ritual::Summon)
                } else if matches!(self.condition, Some([0, _] | [2, 1])) && roll() % 300 < 20 {
                    let pope = matches!(id, 262 | 266 | 61434);
                    peers
                        .filter(|m| matches!(m.info.monster_index, 260 | 263 | 55008 | 264))
                        .find(|m| !m.native.berserk && m.native.barrier == 0)
                        .map(|m| {
                            if pope {
                                Ritual::Berserk(m.identity())
                            } else {
                                Ritual::Barrier(m.identity())
                            }
                        })
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(r) = ritual
            && self
                .data
                .native
                .as_ref()
                .is_some_and(|n| n.extra.contains_key(&r.motion()))
        {
            self.switch(State::Ritual(r), now)?;
            return Ok(());
        }

        if let Some(i) = candidates.and_then(|rows| vehicle::choose_attack(rows, &mut roll)) {
            self.right = target[0] >= self.position()[0];
            // 835830 原攻击槽 3 在进入状态 8 前改为施法，05 直接写入 0A 和参数 3。
            if matches!(id, 50012 | 56417) && self.data.skills[i].index == 3 {
                self.switch(State::Ritual(Ritual::TombStoneRain), now)?;
            } else {
                self.switch(State::Attack(i), now)?;
            }
            return Ok(());
        }
        let point = self.native_destination(map, target, now, roll);
        self.move_to(map, point, dt, now)
    }

    /// 501948…50195D 仅在超过 +2440 后重新选方向。攻击检查与走停抽取各有自己的时钟。
    pub(super) fn native_destination(
        &mut self,
        map: &CNRDMap,
        target: [i32; 3],
        now: i32,
        mut roll: impl FnMut() -> u32,
    ) -> [i32; 3] {
        if let Some((_, point)) = self.native.movement
            && now.wrapping_sub(self.next_destination) <= 0
        {
            return point;
        }
        // 8311B0、832CD0 在发现目标后进入 4，随后以各派生类的概率切换 4 和 5。
        let id = self.info.monster_index;
        let mode = match self.native.movement {
            Some((4, _)) if roll() % 100 < 10 => 5,
            Some((5, _)) if roll() % 100 >= if vehicle::vehicle(id) { 2 } else { 1 } => 5,
            _ => 4,
        };
        let mut point = self.native_point(map, target, mode, &mut roll);
        let origin = self.position();
        // 501D15…501DD1 先按原始方向取 D2A768 的间隔，再按 D2A948 的两列阈值舍弃方向。
        let stopped = point[..2] == origin[..2];
        let (base, span, thresholds) = match (mode, stopped) {
            (4, false) => (1000, 1000, [0, 30]),
            (4, true) => (300, 3000, [0, 30]),
            (_, false) => (400, 200, [0, 0]),
            (_, true) => (1000, 1000, [0, 0]),
        };
        self.next_destination = now.wrapping_add(base + (roll() % span) as i32);
        for (axis, threshold) in thresholds.into_iter().enumerate() {
            if roll() % 100 < threshold {
                point[axis] = origin[axis];
            }
        }
        self.native.movement = Some((mode, point));
        point
    }

    /// 选取本次方向对应的落点，保持原先靠近边界和攻击范围时的停轴规则。
    fn native_point(
        &self, map: &CNRDMap, target: [i32; 3], mode: u8, mut roll: impl FnMut() -> u32,
    ) -> [i32; 3] {
        let [x, y, _] = self.position();
        let mut point = target;
        if mode == 4 {
            if roll() % 100 >= 80 {
                return self.position();
            }
            // 501A10 在地图两侧优先往内移动。
            let edge = map.columns() as i32 * 16 - 80;
            if x < 80 || x > edge {
                return [x.clamp(80, edge.max(80)), y, 0];
            }
        }
        // 505E20 先用原表首行的 +28、+48、+58 乘 D2B018，再分别计算两轴。
        if let Some(k) = self.data.attack_kinds.first() {
            if (x - target[0]).abs() as f32 <= k.ranges[0][0] as f32 * 0.75 {
                point[0] = x;
            }
            let side = if y > target[1] { 2 } else { 3 };
            if (y - target[1]).abs() as f32 <= k.ranges[side][0] as f32 * 0.75 {
                point[1] = y;
            }
        }
        point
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
        use dnf_protocol::peer::{SummonMonster, SummonPacket};
        let local = self.local_actor();
        for i in 0..self.monsters.len() {
            let m = &mut self.monsters[i];
            if let Some([x, y]) = m.native.thunder.take()
                && m.master() == Some(local)
            {
                let seat = self
                    .roster
                    .members
                    .iter()
                    .position(|v| *v == Some(local))
                    .context("missing monster controller")?;
                let uid = summon::allocate(player, &Default::default())?;
                let id = [dnf_protocol::peer::passive_network(seat as u8), uid];
                let owner = m.identity();
                let p = thunder_warning(
                    m.thunder().context("missing thunder template")?,
                    owner,
                    id,
                    [x as i16, y as i16, 0],
                    m.right,
                );
                m.objects.monster_warning(pvf, owner, &p, false, now)?;
                m.objects.published.insert(id);
                self.summons.shots.insert(id);
                player.objects.summon_ids.insert(uid);
                if self.roster.members.iter().flatten().any(|&v| v != local) {
                    self.summons.created.push(p.message());
                }
            }
            if let Some((id, start)) = m.native.repair.take() {
                let team = m.team();
                self.start_repair(team, id, start);
            }
            let m = &mut self.monsters[i];
            if !m.native.sacrifice && m.native.pending.is_empty() {
                continue;
            }
            if m.native.sacrifice {
                m.native.sacrifice = false;
                m.native.pending.push(Ritual::Sacrifice);
            }
            for r in std::mem::take(&mut m.native.pending) {
                let m = &self.monsters[i];
                let team = m.team();
                match r {
                    Ritual::Barrier(id) | Ritual::Berserk(id) => {
                        let Some(v) = self.monsters.iter_mut().find(|v| {
                            v.identity() == id && v.hp > 0 && !v.acknowledged && v.team() == team
                        }) else {
                            continue;
                        };
                        if matches!(v.info.monster_index, 260 | 263 | 55008 | 264) {
                            if matches!(r, Ritual::Berserk(_)) {
                                if !v.native.berserk {
                                    v.native.berserk = true;
                                    v.native_layers(now)?;
                                }
                            } else {
                                v.native.barrier = 5;
                            }
                        }
                    }
                    Ritual::Summon | Ritual::Sacrifice if m.master() == Some(local) && m.hp > 0 => {
                        let sacrifice = r == Ritual::Sacrifice;
                        let mut random = |n: u32| player.runtime.damage.random_value() % n;
                        let count = if sacrifice { 2 + random(2) } else { 1 };
                        let mut packet = SummonPacket {
                            channel: false,
                            source: m.identity(),
                            inherited: 0,
                            team,
                            monsters: Vec::new(),
                        };
                        for _ in 0..count {
                            let mut p = m.position();
                            let (index, action, data) = if sacrifice {
                                let vx = 100 + random(200);
                                let vy = 50 + random(100);
                                let axes = [1 - random(2) as u8, 3 - random(2) as u8];
                                let vz = 40 + random(60);
                                let mut data: Vec<_> = [vx, vy, vz]
                                    .into_iter()
                                    .flat_map(|v| (v as u16).to_le_bytes())
                                    .collect();
                                data.extend(axes);
                                p[2] += 20;
                                p[1] = (p[1] + random(20) as i32 - 10)
                                    .clamp(0, map.rows() as i32 * 12 - 1);
                                p[0] = (p[0] + random(40) as i32 - 20)
                                    .clamp(0, map.columns() as i32 * 16 - 1);
                                ([250, 252][random(2) as usize], 1, data)
                            } else {
                                let id = m
                                    .data
                                    .native
                                    .as_ref()
                                    .and_then(|n| n.parameter)
                                    .context("missing summon index")?;
                                let value = match id {
                                    600 => 2,
                                    601 => 1,
                                    602 => 3,
                                    603 => 4,
                                    _ => anyhow::bail!("unknown zealot summon {id}"),
                                };
                                (id as u16, 2, vec![value])
                            };
                            packet.monsters.push(SummonMonster {
                                index,
                                action,
                                data,
                                level: m.info.monster_level,
                                identity: [u16::MAX; 2],
                                direction: u8::from(m.right),
                                position: p.map(|x| x as i16),
                                parameters: None,
                                factory_argument: 0,
                                field_2d50: 0,
                            });
                        }
                        self.summon(pvf, map, player, packet, now)?;
                        if sacrifice {
                            let m = &mut self.monsters[i];
                            m.killer = Some(local);
                            m.hp = 0;
                            m.switch(State::Down, now)?;
                            if let Some(d) = &mut m.death {
                                d.action = 5;
                            }
                        }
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
    /// E22F5C、E23D7C 的 +268 分别经 833990、833B30 选择落雷模板、等级与百分比。
    pub(super) fn thunder(&self) -> Option<(u16, i32, u32)> {
        match self.info.monster_index {
            262 | 266 | 61434 => Some((30073, 3, 50)),
            50010 | 56415 => Some((30074, 10, 30)),
            _ => None,
        }
    }
}
/// 8339E7 和 833B87 在命中点地面建立模式 1 的预警，结束后按派生类选择落雷。
fn thunder_warning(
    (index, level, _): (u16, i32, u32),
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
            speed: 100,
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
            || !(0..map.columns() as i32 * 16).contains(&x)
            || !(0..map.rows() as i32 * 12).contains(&y)
        {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.thunder().is_some()
                && m.master() == Some(sender)
                && m.hp > 0
                && !m.acknowledged
        }) else {
            return Ok(false);
        };
        if !matches!(m.state,State::Attack(i) if m.data.skills[i].index==0)
            || m.native.received_warning
            || *p
                != thunder_warning(
                    m.thunder().context("missing thunder template")?,
                    m.identity(),
                    p.identity,
                    p.position,
                    p.direction.initial_right(),
                )
        {
            return Ok(false);
        }
        m.objects.monster_warning(pvf, m.identity(), p, true, now)?;
        m.native.received_warning = true;
        Ok(true)
    }
    /// 6CBDD9 的方向由预警决定，校验父对象和标记中保存的目标、等级与位置。
    pub fn receive_monster_warning_child(
        &mut self,
        sender: u16,
        packet: &WarningChild,
        now: i32,
    ) -> Result<bool> {
        let WarningChild::Stationary(p) = packet else {
            return Ok(false);
        };
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        if sender == self.local_actor()
            || p.identity[0] != dnf_protocol::peer::passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
        {
            return Ok(false);
        }
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| Some(m.identity()) == p.owner && m.thunder().is_some())
        else {
            return Ok(false);
        };
        m.objects.receive_warning_child(packet, now)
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
        if !party.controller {
            return Ok(());
        }
        let def = self
            .data
            .native
            .as_ref()
            .and_then(|n| n.rain.as_ref())
            .context("missing tombstone")?;
        let (next, end) = s.advance(def, now, map, team, || player.runtime.damage.random_value());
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
                    m.objects.instances.iter().any(|o| o.id == s.id && !o.dead)
                        && s.accept(def, pos)
                }) =>
            {
                def.stone.clone()
            }
            _ => return Ok(false),
        };
        let id = m.objects.create_at_level(
            template,
            pos.map(|v| v as f32),
            p.direction.initial_right(),
            now,
            p.parameter,
        )?;
        m.objects
            .instances
            .last_mut()
            .context("missing tombstone")?
            .peer_id = Some(p.identity);
        if p.index == 20014 {
            m.native.received_rain = true;
            m.native.shower = Some(Shower::new(id, pos, now));
        }
        self.summons.shots.insert(p.identity);
        Ok(true)
    }
}
