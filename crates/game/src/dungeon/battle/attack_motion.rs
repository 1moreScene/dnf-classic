//! 怪物在原攻击槽内换主体或定位帧。控制端负责速度和状态，接收端跟随 04 的高度、速度和 05。
use super::*;
use crate::physics::{AxisMotionState, BASE_GRAVITY, MotionAxis, control::PhysicsControlState};

/// 847AFB 的投石在第 2 帧之后。83832C 的眼球只在第 6 帧创建，方向差见 837B42。
pub(super) fn projectiles(
    pvf: &Archive,
    id: u16,
    index: usize,
    throws: &mut Vec<Throw>,
) -> Result<()> {
    let (object, path, offset, after_frame) = match (id, index) {
        // 84831C…84833E 初始化 30075，7B5925 在派生构造器覆盖为 30076。
        (6 | 50004, 0) => (
            if id == 6 { 30075 } else { 30076 },
            "monster/goblin/particle/fastthrowstone.ptl",
            [20, 0, 60],
            2,
        ),
        (211, 2) => (
            30004,
            "monster/zombie/particle/zombieeye.ptl",
            [30, 0, 50],
            5,
        ),
        _ => return Ok(()),
    };
    let object = Projectile::load(pvf, object, path)?;
    let life = object.lifetime().context("missing projectile lifetime")?;
    throws.push(Throw {
        object,
        life,
        offset,
        after_frame,
        yaw: 0,
    });
    Ok(())
}

#[derive(Clone, Copy)]
enum Landing {
    Frame(i32),
    Roll { slot: usize, up: i32, down: i32 },
    Jump,
}

#[derive(Clone, Copy)]
struct Leap {
    start: usize,
    horizontal: [f32; 2],
    vertical: f32,
    gravity: i32,
    landing: Landing,
}

#[derive(Default)]
pub(super) struct AttackMotion {
    pub(super) axes: Option<[MotionAxis; 3]>,
    extra: Option<usize>,
    landed: bool,
    started: i32,
    shots: usize,
    dash_end: Option<i32>,
    bite: Option<([u16; 2], i32)>,
    releasing: bool,
}

#[derive(Clone, Copy)]
struct JumpAttack {
    start: usize,
    end: i32,
    speed: f32,
    rate: f32,
    limits: [f32; 2],
}

#[derive(Clone, Copy)]
struct Dash {
    first: usize,
    ready: i32,
    duration: i32,
    speed: i32,
    diagonal: bool,
}

impl AttackMotion {
    /// 附加动作的帧事件和绘制使用同一份模板。
    pub(super) fn body<'a>(&self, data: &'a Template, state: State) -> &'a Motion {
        self.extra
            .and_then(|i| data.attack_motion.extra.get(&i))
            .unwrap_or_else(|| data.motion(state))
    }
}

pub(super) struct Parameters {
    jumps: BTreeMap<usize, JumpAttack>,
    dashes: BTreeMap<usize, Dash>,
    extra: BTreeMap<usize, Motion>,
    jump: Option<(i32, i32)>,
    bites: i32,
    bite_attacks: BTreeMap<usize, AttackInfo>,
    pub(super) eye_level: Option<i32>,
}

/// 派生类的 +268 成功命中回调，原攻击下标与数组中的紧凑下标分开。
fn bite_slot(id: u16, index: usize) -> bool {
    match id {
        210..=212 | 50001 => index == 1,
        5001..=5004 | 50000 => index == 3,
        250 | 251 | 253 => matches!(index, 0 | 2 | 6),
        _ => false,
    }
}

impl Parameters {
    /// 接收 17 前先区分有抓咬能力的派生类与其他状态表。
    pub(super) fn can_bite(&self) -> bool {
        self.bites > 0
    }

    /// 按 +194 和 +238 使用的附加槽装入主体，缺失的空槽保持原下标。
    pub(super) fn load(
        info: &MapMonster,
        mob: &Doc,
        pvf: &Archive,
        path: &str,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
    ) -> Result<Self> {
        let id = info.monster_index;
        let slots: &[usize] = match id {
            210..=212 | 50001 | 5001..=5004 | 50000 | 253 | 50095 => &[0, 1],
            250 | 252 => &[0, 1, 2, 3],
            251 => &[0, 1, 2, 3, 6],
            420 | 422 => &[1, 2],
            _ => &[],
        };
        let mut extra = BTreeMap::new();
        for &slot in slots {
            if let Some(m) = motion("[etc motion]", slot)? {
                extra.insert(slot, m);
            }
        }
        let level = info.monster_level.into();
        let mut jumps = BTreeMap::new();
        let mut dashes = BTreeMap::new();
        if mob.last("[jump attack]").is_some() || mob.last("[dash attack]").is_some() {
            use dnf_pvf::monster::additional::{Argument, Field};
            for row in mob.additional() {
                let (row, Field::Special { fields, .. }) = row? else {
                    continue;
                };
                if !matches!(row.tag.as_str(), "[jump attack]" | "[dash attack]") {
                    continue;
                }
                let value = |tag: &str| {
                    fields
                        .iter()
                        .find_map(|(name, v)| match v {
                            Argument::Value(n) if *name == tag => Some(*n),
                            _ => None,
                        })
                        .with_context(|| format!("missing {} {tag}", row.tag))
                };
                let index = usize::try_from(value("[attack index]")?)?;
                if row.tag == "[jump attack]" {
                    if value("[jump type]")? != 0 {
                        continue;
                    }
                    let rate = fields
                        .iter()
                        .find_map(|(_, v)| {
                            if let Argument::Rate(r) = v {
                                Some(*r)
                            } else {
                                None
                            }
                        })
                        .context("missing jump rate")?;
                    let speed = value("[jump speed]")? as f32;
                    let limits = [
                        value("[limited x cood]")? as f32,
                        value("[limited y cood]")? as f32,
                    ];
                    ensure!(
                        speed > 0. && limits.iter().all(|x| *x >= 0.),
                        "invalid jump attack"
                    );
                    jumps.insert(
                        index,
                        JumpAttack {
                            start: usize::try_from(value("[start frame index]")?)?,
                            end: value("[end frame index]")?,
                            speed,
                            rate,
                            limits,
                        },
                    );
                } else {
                    let first = usize::try_from(value("[animation first index]")?)?;
                    let [min, max] = mob
                        .last("[level]")
                        .context("missing dash levels")?
                        .numbers()?;
                    let speed = crate::random::interpolate_range(
                        value("[first speed]")? as f32,
                        value("[last speed]")? as f32,
                        level - min,
                        max - min,
                    ) as i32;
                    for slot in first..=first + 2 {
                        let mut body =
                            motion("[etc motion]", slot)?.context("missing dash motion")?;
                        // 7AF4DC、7AF88F 设置准备与碰壁的循环，7AF7C1 重启冲刺动作。
                        if !body.clip.looping {
                            Arc::make_mut(&mut body.clip).looping = true;
                        }
                        extra.insert(slot, body);
                    }
                    dashes.insert(
                        index,
                        Dash {
                            first,
                            speed,
                            ready: value("[dash ready time]")?,
                            duration: value("[dash time]")?,
                            diagonal: value("[function index]")? == 1,
                        },
                    );
                }
            }
        }
        let jump = if matches!(id, 201 | 202) {
            Some((
                mob.scaled("[jump power]", level)?,
                mob.scaled("[jump speed]", level)?,
            ))
        } else {
            None
        };
        // 83859F、85C254、82ED48 取前两列 int data，838C27 另取后两列作为眼球参数。
        let scaled = |n| -> Result<i32> {
            let values = mob.last("[int data]").context("missing bite parameters")?;
            let [min, max] = mob
                .last("[level]")
                .context("missing monster levels")?
                .numbers()?;
            Ok(crate::random::interpolate_range(
                values.integer(n)? as f32,
                values.integer(n + 1)? as f32,
                level - min,
                max - min,
            ) as i32)
        };
        let mut bite_attacks = BTreeMap::new();
        let eye_level = (id == 211).then(|| scaled(2)).transpose()?;
        let bites = if (0..=3).any(|i| bite_slot(id, i)) {
            for (slot, index) in [(0, 0), (6, 2)] {
                if extra.contains_key(&slot)
                    && let Some(owner) = mob.resource(path, "[etc attack info]", index)?
                {
                    bite_attacks.insert(slot, AttackInfo::from_script(&pvf.read(&owner)?)?);
                }
            }
            scaled(0)?
        } else {
            0
        };
        Ok(Self {
            extra,
            jump,
            bites,
            bite_attacks,
            eye_level,
            jumps,
            dashes,
        })
    }
}

impl Monster {
    /// 85BDE0、853AC0、85F400、85D300 的飞扑与 82FAA0、7F18A0、7F07B0、81C980 的滚动共用物理轴。
    fn leap(&self, index: usize, target: [i32; 3]) -> Result<Option<Leap>> {
        let id = self.info.monster_index;
        let [x, y, _] = self.position();
        let delta = [(target[0] - x) as f32, (target[1] - y) as f32];
        let sign = if self.right { 1. } else { -1. };
        let mut height = 0;
        let mut jump = Leap {
            start: 1,
            horizontal: [0.; 2],
            vertical: 0.,
            gravity: BASE_GRAVITY,
            landing: Landing::Frame(0),
        };
        match (id, index) {
            (5001..=5004 | 50000, 1..=3) | (5004, 4) => {
                jump.start = 4;
                jump.landing = Landing::Frame(if index <= 2 { 9 } else { 5 });
                let [dx, dy] = [
                    (delta[0] * 1.2).clamp(-200., 200.),
                    (delta[1] * 1.2).clamp(-100., 100.),
                ];
                if matches!(index, 2 | 4) {
                    // 85B960 按向量长度求时长，85BF31 取至少 300 毫秒的一半交给 522BB0。
                    let time = dx.hypot(dy) * 1000. / 400.;
                    if time > 0. {
                        jump.horizontal = [dx, dy].map(|n| (n * 1000. / time).trunc());
                    }
                    jump.vertical =
                        (-BASE_GRAVITY * (time.trunc().max(300.) * 0.5) as i32) as f32 * 0.001;
                } else {
                    jump.horizontal = [dx.trunc(), dy.trunc()];
                    height = if index == 1 { 120 } else { 90 };
                }
            }
            (201 | 202, 1) => {
                // 81D2DE 的起跳、下落、落地为 1、3、5，81D430 进入普通跳跃。
                let (power, speed) = self.data.attack_motion.jump.unwrap();
                jump.gravity = BASE_GRAVITY * speed / 100;
                jump.vertical =
                    crate::physics::compute_lift_velocity(self.equipment_value(8, power), self.data.weight, speed)?;
                jump.horizontal = [delta[0].signum() * 114., delta[1].signum() * 57.];
                jump.landing = Landing::Jump;
            }
            (250 | 251, 0 | 6) | (253, 2) => {
                height = 120;
                jump.horizontal[0] = sign * 200.;
                jump.landing = Landing::Frame(15);
            }
            (250..=252, 1) => {
                height = 150;
                jump.horizontal[0] = sign * 80.;
                jump.landing = Landing::Roll {
                    slot: 2,
                    up: 130,
                    down: 15,
                };
            }
            (420, 0..=2) => {
                if index == 2 {
                    height = 200;
                    jump.horizontal[0] = sign * 30.;
                } else {
                    height = if index == 1 { 160 } else { 320 };
                    jump.horizontal = delta;
                }
                jump.landing = Landing::Roll {
                    slot: 1,
                    up: [170, 60, 20][index],
                    down: 20,
                };
            }
            (422, 2 | 5) | (50095, 5) => {
                height = 320;
                jump.horizontal = delta;
                jump.landing = Landing::Roll {
                    slot: usize::from(id == 422),
                    up: if id == 50095 {
                        100
                    } else if index == 2 {
                        20
                    } else {
                        -32
                    },
                    down: 100,
                };
            }
            _ => {
                // 507712 → 500310，先按距离倍率限幅，再归一化。Y 轴的速度减半。
                let Some(p) = self.data.attack_motion.jumps.get(&index) else {
                    return Ok(None);
                };
                jump.start = p.start;
                jump.landing = Landing::Frame(p.end);
                let [dx, dy] =
                    std::array::from_fn(|i| (delta[i] * p.rate).clamp(-p.limits[i], p.limits[i]));
                let ms = dx.hypot(dy) * 1000. / p.speed;
                if ms > 0. {
                    jump.horizontal = [(dx * 1000. / ms).trunc(), (dy * 500. / ms).trunc()];
                }
                height = (ms.max(100.) * 0.5) as i32;
            }
        }
        if height > 0 {
            let mut physics = self.attack_physics();
            physics.set_acceleration(2, BASE_GRAVITY)?;
            physics.set_vertical_distance_velocity(height)?;
            jump.vertical = physics.axes[2].velocity;
        }
        Ok(Some(jump))
    }

    /// 522130、522B60 与受击使用同一份物理控制记录。
    fn attack_physics(&self) -> PhysicsControlState {
        PhysicsControlState {
            axes: self.position.map(|position| MotionAxis {
                position,
                velocity: 0.,
                acceleration: 0,
                acceleration_remaining_ms: 0,
            }),
            owner_attached: true,
            locally_controlled: true,
            synchronization_needed: 0,
        }
    }

    /// 50FA84 和 7AF490 在安装状态八时直接用附加动作替换冲刺的占位主体。
    pub(super) fn initial_attack_body(&mut self, state: State) -> &Motion {
        if let Some(changed) = &self.changed_motion {
            return changed;
        }
        if let State::Attack(i) = state
            && let Some(p) = self
                .data
                .attack_motion
                .dashes
                .get(&self.data.skills[i].index)
        {
            self.attack_motion.extra = Some(p.first);
            return &self.data.attack_motion.extra[&p.first];
        }
        self.data.motion(state)
    }

    /// 7AF740、7AF8C0 的定时器 10、11、12。碰壁只登记一次，原有结束定时器继续运行。
    fn advance_dash(
        &mut self,
        p: Dash,
        map: &CNRDMap,
        now: i32,
        dt: i32,
        entered: &mut Vec<usize>,
        controller: bool,
        random: &mut crate::random::SeededRandom,
    ) -> Result<bool> {
        let sign = if self.right { 1 } else { -1 };
        let elapsed = now.wrapping_sub(self.attack_motion.started);
        if controller
            && self
                .attack_motion
                .dash_end
                .is_some_and(|end| elapsed >= end)
        {
            self.switch(State::Waiting, now)?;
            return Ok(true);
        }
        // 接管已经进入冲刺段的副本时，按收到的速度继续，不能无限循环等待原控制端的 05。
        if controller
            && self.attack_motion.extra == Some(p.first + 1)
            && self.attack_motion.dash_end.is_none()
        {
            self.attack_motion.dash_end =
                Some(p.ready + p.duration + (random.next_value() % 300) as i32);
        }
        if self.attack_motion.extra == Some(p.first + 2) {
            return Ok(false);
        }
        if self.attack_motion.extra == Some(p.first) && elapsed >= p.ready {
            self.set_extra(p.first + 1, now, entered)?;
            if controller {
                let mut physics = self.attack_physics();
                physics.set_velocity(0, (sign * p.speed) as f32)?;
                if p.diagonal {
                    let dy = if random.next_value() % 2 == 0 { -1 } else { 1 };
                    physics.set_velocity(1, (dy * (p.speed / 10)) as f32)?;
                }
                self.attack_motion.axes = Some(physics.axes);
                self.attack_motion.dash_end =
                    Some(elapsed + p.duration + (random.next_value() % 300) as i32);
            }
        } else if controller && self.attack_motion.axes.is_some() {
            self.fly(map, dt)?;
        }
        let mut foot = self.footprint();
        foot.position[0] += sign;
        if !map.can_place_instance(&foot, self.data.floating_height, &[], &self.passage) {
            self.set_extra(p.first + 2, now, entered)?;
            self.attack_motion.axes = None;
            let end = elapsed + 4000;
            self.attack_motion.dash_end = Some(self.attack_motion.dash_end.unwrap_or(end).min(end));
        }
        Ok(false)
    }

    /// 主体、附层和实际攻击框必须同时切到当前阶段的 ANI。
    pub(super) fn attack_body(&self) -> &Motion {
        self.changed_motion
            .as_deref()
            .unwrap_or_else(|| self.attack_motion.body(&self.data, self.state))
    }

    /// +3B0 取得附加动作，+FC 换主体。原招的命中记录、冷却和原序号保持不变。
    fn set_extra(&mut self, slot: usize, now: i32, entered: &mut Vec<usize>) -> Result<()> {
        let clip = self
            .data
            .attack_motion
            .extra
            .get(&slot)
            .context("missing monster attack motion")?
            .clip
            .clone();
        self.attack_motion.extra = Some(slot);
        self.animation = CNRDAnimation::new(clip, now)?;
        self.attached.clear();
        self.next_attachment = 0;
        *entered = self.animation.advance(now)?;
        self.enter_triggers(entered, now, true)
    }

    /// 起跳后逐轴通过地图碰撞。只在下降触地时停止水平移动，不因撞墙提前结束浮空。
    fn fly(&mut self, map: &CNRDMap, dt: i32) -> Result<()> {
        let mut foot = self.footprint();
        let Some(axes) = &mut self.attack_motion.axes else {
            return Ok(());
        };
        axes[2].advance(dt, None)?;
        axes[2].position = axes[2].position.max(0.);
        foot.position[2] = axes[2].position as i32;
        for (i, a) in axes[..2].iter_mut().enumerate() {
            if a.advance(
                dt,
                Some(&mut |v| {
                    foot.position[i] = v;
                    map.can_place_instance(&foot, self.data.floating_height, &[], &self.passage)
                }),
            )? == AxisMotionState::Blocked
            {
                a.velocity = 0.;
            }
            foot.position[i] = crate::physics::round_coordinate(a.position);
        }
        self.position = axes.map(|a| a.position);
        Ok(())
    }

    /// 普通地面攻击不能借由运动校正改变高度。
    pub(super) fn attack_can_fly(&self) -> Result<bool> {
        let State::Attack(i) = self.state else {
            return Ok(false);
        };
        Ok(self.act_movement.is_some()
            || self.bite_packet().is_some()
            || self
                .leap(self.data.skills[i].index, self.position())?
                .is_some())
    }

    /// 远端以 04 的速度与高度恢复同一跳跃，不重复选择目标或重置攻击时钟。
    pub(super) fn receive_flight(&mut self, p: &dnf_protocol::peer::MotionPacket) -> Result<()> {
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        if self.attack_motion.bite.is_some() {
            return Ok(());
        }
        if self
            .data
            .attack_motion
            .dashes
            .contains_key(&self.data.skills[i].index)
            && p.velocity[0] != 0.
        {
            self.attack_motion.axes = Some(self.attack_physics().axes);
        }
        if self.attack_motion.axes.is_none()
            && (p.position[2] > 0. || p.velocity[2] > 0.)
            && self
                .leap(self.data.skills[i].index, self.position())?
                .is_some()
        {
            self.attack_motion.axes = Some(self.attack_physics().axes);
        }
        if let Some(axes) = &mut self.attack_motion.axes {
            for (i, a) in axes.iter_mut().enumerate() {
                a.position = p.position[i];
                a.velocity = p.velocity[i];
                a.acceleration = p.acceleration[i];
                a.acceleration_remaining_ms = p.remaining[i];
            }
        }
        Ok(())
    }

    /// 每次切入攻击独立计数。05 负责退出，04 负责飞行中接管。
    pub(super) fn start_attack_motion(&mut self, now: i32) {
        self.attack_motion = AttackMotion {
            started: now,
            ..Default::default()
        };
    }

    /// 仅由当前攻击的物理事件或原派生类的计数条件推进主体，不修改 ANI 中的声明延迟。
    pub(super) fn advance_attack_motion(
        &mut self,
        map: &CNRDMap,
        now: i32,
        dt: i32,
        entered: &mut Vec<usize>,
        controller: bool,
        target: [i32; 3],
        random: &mut crate::random::SeededRandom,
    ) -> Result<bool> {
        let State::Attack(i) = self.state else {
            return Ok(false);
        };
        let index = self.data.skills[i].index;
        let id = self.info.monster_index;
        let elapsed = now.wrapping_sub(self.attack_motion.started);
        if self.attack_motion.bite.is_some() || self.attack_motion.releasing {
            return self.advance_bite(map, now, dt, entered, controller);
        }
        if let Some(&dash) = self.data.attack_motion.dashes.get(&index) {
            return self.advance_dash(dash, map, now, dt, entered, controller, random);
        }
        // 8365F0、8369B0 在进入第 1 帧时用自增前的值与 8374CE 安装的次数比较。
        if id == 281 && index <= 1 {
            self.attack_motion.shots += entered.iter().filter(|&&f| f == 1).count();
        }
        let stop = match (id, index) {
            (281, 0 | 1) => self.attack_motion.shots > 20,
            (253, 3) => elapsed > 1000,   // 82D05E
            (251, 5) => elapsed >= 10000, // 8306EB
            (50084, 4) => true,           // 879785 召唤分支返回站立
            _ => false,
        };
        if stop && controller {
            self.switch(State::Waiting, now)?;
            return Ok(true);
        }
        if self.attack_motion.landed {
            return Ok(false);
        }
        let Some(jump) = self.leap(index, target)? else {
            return Ok(false);
        };
        if self.attack_motion.axes.is_none() {
            if !controller || !self.animation.frame.is_some_and(|f| f >= jump.start) {
                return Ok(false);
            }
            let mut physics = self.attack_physics();
            physics.set_acceleration(2, jump.gravity)?;
            for (i, v) in jump
                .horizontal
                .into_iter()
                .chain([jump.vertical])
                .enumerate()
            {
                physics.set_velocity(i, v)?;
            }
            self.attack_motion.axes = Some(physics.axes);
            return Ok(false);
        }
        if controller {
            self.fly(map, dt)?;
        }
        let z = self.position[2];
        let vz = self.attack_motion.axes.unwrap()[2].velocity;
        let ground = z <= 0. && vz <= 0.;
        match jump.landing {
            Landing::Frame(frame) if ground => self.seek_attack_frame(frame, now, entered)?,
            Landing::Jump if ground => self.seek_attack_frame(5, now, entered)?,
            Landing::Jump if vz <= 0. && self.animation.frame.is_some_and(|f| f < 3) => {
                self.seek_attack_frame(3, now, entered)?
            }
            Landing::Roll { slot, up, down } => {
                if vz > 0. && z > up as f32 && self.attack_motion.extra.is_none() {
                    self.set_extra(slot, now, entered)?;
                } else if vz <= 0. && z < down as f32 && self.attack_motion.extra != Some(slot + 1)
                {
                    self.set_extra(slot + 1, now, entered)?;
                }
            }
            _ => {}
        }
        if ground {
            self.attack_motion.axes = None;
            self.attack_motion.landed = true;
        }
        Ok(false)
    }
}

impl Monster {
    /// 839040、85C600、82FF50 只在控制端有效命中且目标可抓时请求 17，参数为目标网络号和对象号。
    pub(super) fn try_bite(
        &mut self,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<bool> {
        let State::Attack(i) = self.state else {
            return Ok(false);
        };
        let id = self.info.monster_index;
        if !bite_slot(id, self.data.skills[i].index)
            || self.attack_motion.bite.is_some()
            || self.attack_motion.releasing
        {
            return Ok(false);
        }
        let Some(target) = player.runtime.network_identity else {
            return Ok(false);
        };
        if player.runtime.action.state == crate::character::state::CharacterState::Down
            || !crate::character::grab::Grab::can_grab(player, self.identity()[1].into())?
        {
            return Ok(false);
        }
        let position = self.bite_position(player.runtime.position(), player.skill_environment.job);
        let mut foot = self.footprint();
        foot.position = position.map(crate::physics::round_coordinate);
        if map.can_place_instance(&foot, self.data.floating_height, &[], &self.passage) {
            self.position = position;
        }
        self.start_bite(target, now)?;
        Ok(true)
    }

    /// 838480、85C132 以受击者为锚点。位置由控制端写回运动包。
    fn bite_position(&self, target: [i32; 3], job: i32) -> [f32; 3] {
        let [x, y, z] = target;
        let (dx, dz) = match self.info.monster_index {
            210..=212 | 50001 => (40, 0),
            5001..=5004 | 50000 => (30, 40),
            // 82D440 按角色职业取头部位置。
            250 | 251 => match job {
                0 => (5, 75),
                1 => (20, 70),
                2 => (7, 100),
                3 | 4 => (10, 70),
                5 => (7, 75),
                _ => return self.position,
            },
            _ => return self.position,
        };
        [
            (x + if self.right { -dx } else { dx }) as f32,
            (y + 1) as f32,
            (z + dz) as f32,
        ]
    }

    /// 角色的物件约束汇总时一并检查存活的抓咬来源，打断、死亡和卸房都能解除状态九。
    pub fn biting(&self, id: [u16; 2]) -> bool {
        self.hp > 0
            && !self.acknowledged
            && self.attack_motion.bite.is_some_and(|(key, _)| key == id)
    }

    /// 17 保存受害者身份，18 只使用已登记的本次抓咬。
    pub(super) fn bite_packet(&self) -> Option<(u8, Vec<i32>)> {
        if let Some(([a, b], _)) = self.attack_motion.bite {
            Some((17, vec![a.into(), b.into()]))
        } else if self.attack_motion.releasing {
            Some((18, vec![]))
        } else {
            None
        }
    }

    /// 接管同一次动作时不重置已走完的撕咬次数；其他派生类不能借用此状态。
    pub(super) fn receive_bite(&mut self, state: u8, args: &[i32], now: i32) -> Result<bool> {
        let id = self.info.monster_index;
        let Some(slot) = self.data.skills.iter().position(|s| bite_slot(id, s.index)) else {
            return Ok(false);
        };
        match (state, args) {
            (17, &[a, b]) => {
                let (Ok(a), Ok(b)) = (u16::try_from(a), u16::try_from(b)) else {
                    return Ok(false);
                };
                if a != 0x111 {
                    return Ok(false);
                }
                if !self.biting([a, b]) {
                    if !matches!(self.state,State::Attack(i) if bite_slot(id,self.data.skills[i].index))
                    {
                        self.switch(State::Attack(slot), now)?;
                    }
                    self.start_bite([a, b], now)?;
                }
            }
            (18, []) if self.attack_motion.bite.is_some() => self.release_bite(now)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 8383E0、85C090 安装附加动作零，停止扑击，不沿用旧受击框和速度。
    fn start_bite(&mut self, target: [u16; 2], now: i32) -> Result<()> {
        self.act_vertical = None;
        self.start_attack_motion(now);
        self.attack_motion.bite = Some((target, 0));
        self.state_changed = true;
        self.consumed = true;
        let rolling = matches!(self.state,State::Attack(i) if self.data.skills[i].index==6);
        self.set_extra(if rolling { 6 } else { 0 }, now, &mut vec![])
    }

    /// 8395DD 直接播放松口。85B722 和 82D19A 的后退跳落地才定位到第 1 帧。
    fn release_bite(&mut self, now: i32) -> Result<()> {
        self.attack_motion.bite = None;
        self.attack_motion.releasing = true;
        self.state_changed = true;
        self.set_extra(1, now, &mut vec![])?;
        if matches!(self.info.monster_index, 210..=212 | 50001) && self.position[2] > 0. {
            self.act_vertical = Some(0.);
        } else if !matches!(self.info.monster_index, 210..=212 | 50001) {
            let mut physics = self.attack_physics();
            physics.set_acceleration(2, BASE_GRAVITY)?;
            physics.set_vertical_distance_velocity(10)?;
            physics.set_velocity(0, if self.right { -200. } else { 200. })?;
            self.attack_motion.axes = Some(physics.axes);
        }
        Ok(())
    }

    /// 8381BE、85BCA5、82F206 在每轮动画末尾按目标身份直接提交一次命中，不重扫周围角色。
    pub(super) fn bite_hit(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
        now: i32,
    ) -> Result<bool> {
        let Some((target, count)) = self.attack_motion.bite else {
            return Ok(false);
        };
        let local = Some(target) == player.runtime.network_identity;
        if party.controller
            && (if local {
                player.runtime.hp.dead
            } else {
                !party
                    .others
                    .iter()
                    .any(|p| p.runtime.network_identity == Some(target) && !p.runtime.hp.dead)
            })
        {
            self.release_bite(now)?;
            return Ok(true);
        }
        if !local || !self.animation.finished {
            return Ok(false);
        }
        if count >= self.bite_count() {
            return Ok(false);
        }
        let slot = self.attack_motion.extra.context("missing bite body")?;
        let Some(attack) = self.data.attack_motion.bite_attacks.get(&slot) else {
            return Ok(false);
        };
        let [x, y, z] = self.position();
        let sign = if self.right { 1 } else { -1 };
        let center = match self.info.monster_index {
            210..=212 | 50001 => [x + sign * 40, y, z + player.runtime.height / 2],
            5001..=5004 | 50000 => [x + sign * 15, y, z + 45],
            _ => self
                .bite_position(player.runtime.position(), player.skill_environment.job)
                .map(|x| x as i32),
        };
        let hit = Contact {
            bounds: CollisionBox {
                origin: center.map(|v| v as f32),
                size: [0.; 3],
            },
            direction: HitDirectionContext {
                hit_direction: attack.hit_direction,
                attacker_flags: MONSTER,
                attacker_x: x,
                target_x: player.runtime.position()[0],
                attacker_facing: facing(self.right),
                attacker_horizontal_motion: 0,
            }
            .direction(),
            facing: facing(self.right),
            custom: None,
        };
        Self::strike(
            (&self.data, MONSTER, self.attack_stuck_penalty()),
            &self.attack_values(),
            self.identity(),
            self.position(),
            party.equipment_hits,
            player,
            rules,
            attack,
            (count + 1) as usize,
            hit,
            effects,
        )?;
        Ok(false)
    }

    /// 82F0CB 的滚动抓咬为普通次数的三倍。
    fn bite_count(&self) -> i32 {
        self.data.attack_motion.bites
            * if self.attack_motion.extra == Some(6) {
                3
            } else {
                1
            }
    }

    /// 8381D7、85BCBD 在主体结束才计次，切到松口后不再把撕咬帧交给普通攻击框消费者。
    fn advance_bite(
        &mut self,
        map: &CNRDMap,
        now: i32,
        dt: i32,
        entered: &mut Vec<usize>,
        controller: bool,
    ) -> Result<bool> {
        if let Some((target, count)) = self.attack_motion.bite {
            if self.animation.finished {
                let slot = self.attack_motion.extra.context("missing bite body")?;
                let times = self.bite_count();
                if count + 1 >= times {
                    if controller {
                        self.release_bite(now)?;
                    } else {
                        self.attack_motion.bite = Some((target, times));
                    }
                } else {
                    self.attack_motion.bite = Some((target, count + 1));
                    self.set_extra(slot, now, entered)?;
                }
            }
            return Ok(true);
        }
        if self.attack_motion.axes.is_some() {
            if controller {
                self.fly(map, dt)?;
            }
            if self.position[2] <= 0. && self.attack_motion.axes.unwrap()[2].velocity <= 0. {
                self.attack_motion.axes = None;
                self.seek_attack_frame(1, now, entered)?;
            }
        }
        Ok(false)
    }
}
