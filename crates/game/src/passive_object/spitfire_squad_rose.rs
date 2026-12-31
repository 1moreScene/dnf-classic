//! 65F1C0、660680、660D70、661220。每一队由一个管理者和四个各有网络身份的 CNBlackRose 组成。
/// 660D70 队员尚未创建时等待，全部身份到齐后才能按管理者的 05 入场。
const ROSE_WAIT: u8 = 0;
/// 管理者和队员共用出场、开火、跟随和退场。
const ROSE_APPEAR: u8 = crate::passive_object::state::FIRST_CUSTOM;
const ROSE_FIRE: u8 = 3;
const ROSE_FOLLOW: u8 = 4;
pub(super) const ROSE_EXIT: u8 = 5;

/// 黑玫瑰榴弹的自定义动作，与队员出场无关。
pub(super) const ROSE_DETONATE: u8 = crate::passive_object::state::FIRST_CUSTOM;

/// DBF12C 的队员模板和对应的管理者。
pub(crate) const ROSE_MANAGER: u16 = 22229;
pub(super) const ROSE_FIRST: u16 = 22230;
pub(crate) const ROSE_LAST: u16 = 22233;
pub(super) const ROSE_GRENADE: u32 = 22236;

use crate::global::animation::{GetAnimationFrameIndex, GetDelaySum, IsEnd, ProcAnimation};
use crate::global::attack::SetCurrentAttackPower;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetZPos, IsMyControlObject};
use super::*;
use crate::character::{movement::MovementDirection, runtime::CharacterRuntime};
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket, StationaryObjectPacket};
use factory::Class;
use std::collections::VecDeque;

type Packet = PassiveObjectPacket<ParticleMovement>;
type Fixed = StationaryObjectPacket<0>;

pub(super) struct Manager {
    members: Vec<Arc<ObjectDefinition>>,
    delay: i32,
    term: i32,
    appear: i32,
    disappear: i32,
    way_point: i32,
    trace: i32,
    cool: i32,
}
impl Manager {
    /// 6606D4、660E2B、660E56、65FF90。时间来自 Gunner.SD，成员索引来自 DBF12C。
    pub(super) fn load(a: &Archive) -> Result<Box<Self>> {
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?;
        let members = (u32::from(ROSE_FIRST)..=u32::from(ROSE_LAST))
            .map(|i| Ok(Arc::new(ObjectDefinition::load(a, i)?)))
            .collect::<Result<_>>()?;
        Ok(Box::new(Self {
            members,
            delay: sd.int("br appear delay")?,
            term: sd.int("br appear term")?,
            appear: sd.int("br appear time")?,
            disappear: sd.int("br disappear time")?,
            way_point: sd.int("br way point term")?,
            trace: sd.int("br trace term")?,
            cool: sd.int("br move cooltime")?,
        }))
    }
}

pub(super) struct Member {
    motions: Vec<AttachedClip>,
    fx: Vec<Option<AttachedClip>>,
    focus: Vec<AttachedClip>,
    emitter: ObjectEmitter,
}
impl Member {
    /// 661150、661410 和 661546。空字符串保留槽位。PTL 只从第五项字符串装入。
    pub(super) fn load(a: &Archive, path: &str, d: &PassiveObjectDocument) -> Result<Box<Self>> {
        ensure!(
            d.motions.len() >= 11 && d.string_data.len() >= 5,
            "incomplete CNBlackRose"
        );
        let motions = d
            .motions
            .iter()
            .zip([0, 0, 0, 0, 0, 2, 3, 2, 3, 2, 3])
            .map(|(s, i)| AttachedClip::load(a, path, s, 0, i))
            .collect::<Result<_>>()?;
        let fx = d.string_data[..4]
            .iter()
            .enumerate()
            .map(|(i, s)| {
                (!s.is_empty())
                    .then(|| AttachedClip::load(a, path, s, 0, 1 + i as i32))
                    .transpose()
            })
            .collect::<Result<_>>()?;
        let focus = (1..=4)
            .map(|i| {
                AttachedClip::load(
                    a,
                    path,
                    &format!("Animation/BlackRoseEffectConcentric{i}.ani"),
                    0,
                    i,
                )
            })
            .collect::<Result<_>>()?;
        let emitter = ObjectEmitter::load(a, &relative(path, &d.string_data[4])?)?;
        Ok(Box::new(Self {
            motions,
            fx,
            focus,
            emitter,
        }))
    }
}

pub(super) struct Grenade {
    motion: [AttachedClip; 2],
    attack: AttackInfo,
}
impl Grenade {
    /// 65FE00 把飞行和爆炸分开，ETC 0 是爆炸主体，ETC 1 只有图形。
    pub(super) fn load(a: &Archive, path: &str, d: &PassiveObjectDocument) -> Result<Box<Self>> {
        ensure!(d.motions.len() >= 2, "missing BlackRose grenade motions");
        let motion = [
            AttachedClip::load(a, path, &d.motions[0], 0, 0)?,
            AttachedClip::load(a, path, &d.motions[1], 0, 1)?,
        ];
        let name = relative(
            path,
            d.attacks.first().context("missing BlackRose bomb ATK")?,
        )?;
        let attack = ResourceCheck::default()
            .attack(a, &name)?
            .context("missing BlackRose bomb ATK")?;
        Ok(Box::new(Self { motion, attack }))
    }
}

#[derive(Default)]
struct Slot {
    id: Option<u32>,
    burst: u8,
    delay: i32,
    speed: u16,
    damage: i32,
    data: Vec<u8>,
    show: i32,
    phase: u8,
    shots: u8,
    spent: bool,
    idle: Option<i32>,
    count: Vec<AttachedAnimation>,
    last_frame: Option<usize>,
    from: [i32; 2],
    path: VecDeque<[i32; 2]>,
    segment: Option<(i32, i32)>,
    moving: bool,
}
pub(super) struct Team {
    slots: [Slot; 4],
    start: i32,
    stop: i32,
    focus_ms: i32,
    phase: u8,
    since: i32,
    focus: bool,
    order: Option<i32>,
    voice: Option<usize>,
    counted: bool,
    last_point: i32,
    speed: i32,
    pending: Vec<(u8, Vec<i32>)>,
}
impl Team {
    /// 65F1C0、65F600。榴弹只传直径，霰弹传眩晕的 FLOAT、WORD、DWORD，步枪没有尾部。
    pub(super) fn read(r: &mut dnf_protocol::Reader<'_>) -> Result<Box<Self>> {
        let mut slots: [Slot; 4] = Default::default();
        for slot in &mut slots {
            slot.burst = r.u8()?;
            slot.delay = r.u32()? as i32;
            slot.speed = r.u16()?;
            slot.damage = r.u32()? as i32;
            ensure!(
                slot.speed > 0 && slot.delay >= 0 && slot.burst > 0,
                "invalid BlackRose burst"
            );
        }
        let start = i32::from(r.u16()?);
        let stop = i32::from(r.u16()?);
        let focus_ms = i32::from(r.u16()?);
        slots[3].data = r.take(2)?.to_vec();
        slots[0].data = r.take(10)?.to_vec();
        Ok(Box::new(Self {
            slots,
            start,
            stop,
            focus_ms,
            phase: ROSE_WAIT,
            since: 0,
            focus: false,
            order: None,
            voice: None,
            counted: false,
            last_point: 0,
            speed: 0,
            pending: vec![],
        }))
    }
    /// 660D70 的通知表。集中开火需要先收到施法者的命令，不能凭空重入。
    fn accepts(&self, state: u8, args: &[i32]) -> bool {
        self.slots.iter().all(|s| s.id.is_some())
            && match (self.phase, state, args) {
                (ROSE_WAIT, ROSE_APPEAR, [_]) | (ROSE_APPEAR | ROSE_FOLLOW, ROSE_FIRE, [0..=3]) | (ROSE_FIRE, ROSE_FOLLOW, []) | (ROSE_APPEAR..=ROSE_FOLLOW, ROSE_EXIT, [0..=3]) => {
                    !self.focus || state == ROSE_EXIT
                }
                (ROSE_FIRE | ROSE_FOLLOW, ROSE_FIRE, [0..=3, 1]) => self.order.is_some() && !self.focus,
                _ => false,
            }
    }
    /// 660E82 每次从剩余位置抽出一个，种子来自管理者的 05。观察端不抽本地随机数。
    fn change(&mut self, def: &Manager, state: u8, args: &[i32], now: i32) -> Result<()> {
        ensure!(
            self.accepts(state, args),
            "invalid CNBlackRoseManager transition"
        );
        self.phase = state;
        self.since = now;
        self.voice = None;
        match state {
            ROSE_APPEAR => {
                let mut rng = SeededRandom {
                    seed: args[0] as u32,
                };
                let mut rest = vec![0usize, 1, 2, 3];
                for i in 0..4 {
                    let index = rest.remove(rng.next_value() as usize % rest.len());
                    self.slots[index].show = now + def.delay + i * def.term;
                }
            }
            ROSE_FIRE => {
                self.focus = args.len() == 2;
                self.voice = Some(args[0] as usize);
                if self.focus {
                    self.order = None;
                }
            }
            ROSE_FOLLOW => {
                self.last_point = now - def.way_point;
            }
            ROSE_EXIT => self.voice = Some(args[0] as usize),
            _ => unreachable!(),
        }
        for s in &mut self.slots {
            s.phase = ROSE_WAIT;
        }
        Ok(())
    }
}

impl PassiveObject {
    /// 65EB90、6611F5 写入方式二。660D53、66189F 在退场前登记直接来源，
    /// 6610F6、65F89E 在状态五解除。四个队员随同实际管理者移交，飞行弹丸无随行方式。
    pub(super) fn register_rose_followers(
        &self,
        followers: &mut std::collections::BTreeMap<u32, room_follow::RoomFollow>,
    ) {
        let Some(team) = self
            .additional
            .rose
            .as_ref()
            .filter(|t| matches!(t.phase, ROSE_APPEAR..=ROSE_FOLLOW))
        else {
            return;
        };
        for id in std::iter::once(self.id).chain(team.slots.iter().filter_map(|s| s.id)) {
            followers.insert(id, room_follow::RoomFollow::CreatorPosition);
        }
    }

    /// 新地图的领队和队员已位于所有者处。旧房间的采样点在新坐标系失效。
    pub(super) fn reset_rose_path(&mut self) {
        if let Some(team) = &mut self.additional.rose {
            for s in &mut team.slots {
                s.path.clear();
                s.segment = None;
            }
        }
    }

    /// 660700 横向相对管理者，Z 固定为地面。四个成员的归属均为角色。
    fn rose_packet(&self, def: &Manager, slot: usize, owner: Option<Identity>) -> Fixed {
        let [x, y, _] = self.position();
        let dx = [80, 0, 0, -80][slot];
        Fixed {
            index: def.members[slot].index as u16,
            owner,
            identity: [u16::MAX; 2],
            parameter: slot as i32,
            position: [
                x + if self.motion.right { dx } else { -dx },
                y + [0, -40, 40, 0][slot],
                0,
            ]
            .map(|v| v as i16),
            direction: self.motion.right.into(),
            data: [],
        }
    }
    /// 660D70 只有当前队伍已接收的四个成员能随同管理者切换。
    pub(crate) fn accepts_black_rose(&self, state: u8, args: &[i32]) -> bool {
        !self.dead
            && self
                .additional
                .rose
                .as_ref()
                .is_some_and(|t| t.accepts(state, args))
    }
    /// 本地和 05 的接受路径共用同一套状态及计时。
    pub(super) fn black_rose_state(&mut self, state: u8, args: &[i32], now: i32) -> Result<()> {
        let Class::CNBlackRoseManager(def) = &self.definition.class else {
            anyhow::bail!("not BlackRose manager")
        };
        self.additional
            .rose
            .as_mut()
            .context("missing BlackRose data")?
            .change(def, state, args, now)?;
        self.received_state = Some(state);
        Ok(())
    }
    /// 65ED60、65EDB0、65EF10 三个来源争用同一次爆炸。
    pub(super) fn rose_grenade_contact(&mut self, now: i32) -> Result<()> {
        if matches!(self.definition.class, Class::CNBlackRoseBulletGrenade(_))
            && self.received_state != Some(ROSE_DETONATE)
            && self.native_controls()
        {
            self.request_action(ActionTarget::Custom(0), now)?;
        }
        Ok(())
    }
    /// 65FE00 直径除以 168，应用于爆炸帧同时缩放判定。原弹丸立即停止运动。
    pub(super) fn rose_grenade_state(&mut self, state: u8, now: i32) -> Result<bool> {
        let def = self.definition.clone();
        let Class::CNBlackRoseBulletGrenade(grenade) = &def.class else {
            return Ok(false);
        };
        ensure!(
            state == ROSE_DETONATE && self.received_state != Some(ROSE_DETONATE),
            "duplicate BlackRose explosion"
        );
        self.pending_impact = false;
        self.awaiting_removal = false;
        let scale = f32::from(
            self.additional
                .rose_diameter
                .context("missing BlackRose diameter")?,
        ) * (1. / 168.);
        self.received_state = Some(ROSE_DETONATE);
        self.particle = None;
        self.motion.velocity = [0.; 3];
        let body = &grenade.motion[0];
        self.install_motion(body.path.clone(), Some(body.clip.clone()), now)?;
        self.scale_motion(scale)?;
        let mut layer = grenade.motion[1].start(now, 0.)?;
        layer.scale = scale;
        self.attached.push(layer);
        self.class_sound("BL_SHELL_CRASH");
        let mut attack = grenade.attack.clone();
        SetCurrentAttackPower(&mut attack, self.level as f32 * self.fixed_damage_scale);
        self.attack = Some(attack);
        self.attack_enabled = true;
        self.history.reset_for_attack();
        Ok(true)
    }
    /// 65EF10 飞行途中处理落地，爆炸结束再移除。观察者等候控制席 05 和 17。
    pub(super) fn advance_rose_grenade(&mut self, now: i32, finished: bool) -> Result<bool> {
        if !matches!(self.definition.class, Class::CNBlackRoseBulletGrenade(_)) {
            return Ok(false);
        }
        if self.received_state == Some(ROSE_DETONATE) {
            if finished && self.native_controls() {
                self.destroy()?;
            }
        } else if GetZPos(self) <= 0 {
            self.rose_grenade_contact(now)?;
        }
        Ok(true)
    }
}

/// 65EC10、65EDF0 在归一化纵向距离后截断，不能对屏幕坐标直接求欧氏距离。
fn distance(a: [i32; 2], b: [i32; 2]) -> i32 {
    let dx = f64::from(a[0] - b[0]);
    let dy = f64::from(a[1] - b[1]) / f64::from(f32::from_bits(0x3ef377f2));
    crate::numeric::truncate_i32((dx * dx + dy * dy).sqrt())
}
/// 661681…6616CF 四个枪口的 X、Z 顺序分别来自 FE6540 和 FE6530。
fn muzzle(o: &PassiveObject, i: usize) -> [i32; 3] {
    let [x, y, z] = o.position();
    let dx = [43, 43, 43, 47][i];
    [
        x + if o.motion.right { dx } else { -dx },
        y,
        z + [63, 63, 63, 68][i],
    ]
}

impl Slot {
    /// 65F8F5、65F963。待机、射击、移动和离场各选 ETC，不更改共享模板的速度。
    fn motion(
        &mut self,
        o: &mut PassiveObject,
        d: &Member,
        i: usize,
        now: i32,
        focus: bool,
    ) -> Result<()> {
        let m = &d.motions[i];
        o.install_motion(m.path.clone(), Some(m.clip.clone()), now)?;
        let layers: &[usize] = match i {
            0 => &[5, 6],
            4 => &[7, 8],
            _ => &[],
        };
        for &j in layers {
            o.attached.push(d.motions[j].start(now, 0.)?);
        }
        if i == 2 && focus {
            o.animation
                .as_mut()
                .context("missing BlackRose attack motion")?
                .setSpeedRate(self.speed as f32, now)?;
        }
        if i == 0 {
            o.class_sound("BL_IN");
        }
        if i == 4 {
            o.class_sound("BL_OUT");
        }
        Ok(())
    }
    /// 65FF90、65EDF0、660110。队长至首个路点的时间加队员间隔决定初次到达时刻，之后逐段按速度插值。
    fn trace(
        &mut self,
        o: &mut PassiveObject,
        d: &Member,
        now: i32,
        speed: i32,
        deadline: Option<i32>,
    ) -> Result<()> {
        let Some(&target) = self.path.front() else {
            return Ok(());
        };
        if self.segment.is_none() {
            let [x, y, _] = o.position();
            self.from = [x, y];
            let duration = (distance(self.from, target) * 1000)
                .checked_div(speed)
                .context("zero BlackRose movement speed")?;
            let total = deadline.unwrap_or(duration);
            self.segment = Some((now + (total - duration).max(0), now + total));
        }
        let (start, end) = self.segment.unwrap();
        let moving = now >= start && self.from != target;
        if self.moving != moving {
            self.motion(o, d, if moving { 3 } else { 1 }, now, false)?;
            self.moving = moving;
        }
        if now < start {
            return Ok(());
        }
        if moving && self.from[0] != target[0] {
            o.motion.right = self.from[0] < target[0];
        }
        for axis in 0..2 {
            o.motion.position[axis] = GetUniformVelocity(
                self.from[axis] as f32,
                target[axis] as f32,
                now - start,
                end - start,
            ) as f32;
        }
        if now >= end {
            self.segment = None;
            self.path.pop_front();
        }
        Ok(())
    }
    /// 6613B8、6614EE、661617。两支步枪交替选前后两组图层，集中火力另挂四层。
    fn flash(
        &self,
        o: &mut PassiveObject,
        d: &Member,
        i: usize,
        focus: bool,
        now: i32,
    ) -> Result<()> {
        let [x, y, z] = o.position();
        let range = if i == 1 || i == 2 {
            if self.shots % 2 == 0 { 0..2 } else { 2..4 }
        } else {
            0..4
        };
        let mut layers = Vec::new();
        let mut duration = 0;
        for clip in d.fx[range]
            .iter()
            .flatten()
            .chain(d.focus.iter().filter(|_| focus))
        {
            let mut layer = clip.start(now, 0.)?;
            layer.layer = 1 + layers.len() as i32;
            duration = duration.max(GetDelaySum(&layer.clock));
            layers.push(layer);
        }
        let mut effect =
            EffectClip::empty_body(duration).CreateDrawOnlyObject(now, [x, y + 1, z + 1], o.motion.right)?;
        effect.attached = layers;
        o.contact_effects.push(effect);
        o.class_sound(["BL_SHOTCUN", "BL_RIFLE_001", "BL_RIFLE_002", "BL_SHELL"][i]);
        Ok(())
    }
    /// 66131D…6617A8 每次 ANI 仅在到达帧一后发射一次，集中时重启单发时钟并跳过间隔。
    fn fire(
        &mut self,
        o: &mut PassiveObject,
        d: &Member,
        i: usize,
        focus: bool,
        now: i32,
        right: bool,
    ) -> Result<bool> {
        if let Some(next) = self.idle {
            if now < next {
                return Ok(false);
            }
            self.idle = None;
            self.shots = 0;
            self.spent = false;
            o.motion.right = right;
            self.motion(o, d, 2, now, focus)?;
        }
        let clock = o
            .animation
            .as_ref()
            .context("missing CNBlackRose fire motion")?;
        let fire = !self.spent
            && GetAnimationFrameIndex(clock).is_some_and(|f| f >= 1)
            && self.shots < self.burst;
        let finished = IsEnd(clock);
        if fire {
            self.flash(o, d, i, focus, now)?;
            self.shots += 1;
            self.spent = true;
        }
        if finished {
            if focus {
                self.shots = 0;
            }
            if self.shots >= self.burst {
                self.idle = Some(now + self.delay);
                self.motion(o, d, 1, now, focus)?;
            } else {
                self.spent = false;
                self.motion(o, d, 2, now, focus)?;
            }
        }
        Ok(fire)
    }
    /// 6617D1、661BD0 只由领队在计数 ANI 换帧时播放一次声音，活动附层跨越主体换动作。
    fn countdown(
        &mut self,
        o: &mut PassiveObject,
        d: &Member,
        now: i32,
        leader: bool,
    ) -> Result<()> {
        if self.count.is_empty() {
            for i in 9..=10 {
                self.count.push(d.motions[i].start(now, 0.)?);
            }
        }
        for layer in &mut self.count {
            ProcAnimation(&mut layer.clock, now)?;
        }
        if leader && self.last_frame != GetAnimationFrameIndex(&self.count[0].clock) {
            self.last_frame = GetAnimationFrameIndex(&self.count[0].clock);
            o.class_sound("BL_COUNT");
        }
        o.attached
            .retain(|a| a.path != d.motions[9].path && a.path != d.motions[10].path);
        o.attached
            .extend(self.count.iter().filter(|a| !IsEnd(&a.clock)).cloned());
        Ok(())
    }
}

impl ObjectWorld {
    /// 703C60 只查本角色持有且尚未退场的管理者。
    pub(crate) fn black_rose_available(&self) -> bool {
        self.instances.iter().any(|o| {
            !o.dead
                && o.additional
                    .rose
                    .as_ref()
                    .is_some_and(|t| t.phase != ROSE_EXIT && !t.focus && t.order.is_none())
        })
    }
    /// 6FD440 角色状态三十五写入集中开始时刻，出手不会重置队伍寿命。
    pub(crate) fn black_rose_order(&mut self, time: i32) -> Result<()> {
        let t = self
            .instances
            .iter_mut()
            .filter(|o| !o.dead)
            .filter_map(|o| o.additional.rose.as_mut())
            .find(|t| t.phase != ROSE_EXIT && !t.focus && t.order.is_none())
            .context("invalid BlackRose order")?;
        t.order = Some(time);
        Ok(())
    }
    /// 15 接收按归属、成员序号、朝向、站位和空参数逐个核准，不回发创建。
    pub(crate) fn receive_black_rose_member(
        &mut self,
        p: Fixed,
        data: &[u8],
        now: i32,
    ) -> Result<bool> {
        let Some(mi) = self
            .instances
            .iter()
            .position(|o| !o.dead && o.additional.rose.as_ref().is_some_and(|t| t.phase == ROSE_WAIT))
        else {
            return Ok(false);
        };
        if !data.is_empty() || !(0..4).contains(&p.parameter) {
            return Ok(false);
        }
        let slot = p.parameter as usize;
        let manager = &self.instances[mi];
        let Class::CNBlackRoseManager(def) = &manager.definition.class else {
            unreachable!()
        };
        let mut expected = manager.rose_packet(def, slot, p.owner);
        expected.identity = p.identity;
        if p != expected
            || manager.additional.rose.as_ref().unwrap().slots[slot]
                .id
                .is_some()
        {
            return Ok(false);
        }
        let id = crate::global::projectile::SendCreatePassiveObjectPacketPos(self, def.members[slot].clone(), p, vec![], now, false)?;
        self.instances[mi].additional.rose.as_mut().unwrap().slots[slot].id = Some(id);
        Ok(true)
    }
    /// 66164B、4FA610。PTL 模板由 OBJ 决定。每次从发射器采样，在 15 中传送实际角度。
    fn rose_emit(
        &mut self,
        source: usize,
        slot: &Slot,
        i: usize,
        r: &mut CharacterRuntime,
    ) -> Result<()> {
        let o = &self.instances[source];
        let def = o.definition.clone();
        let Class::CNBlackRose(d) = &def.class else {
            unreachable!()
        };
        let pos = muzzle(o, i);
        let right = o.motion.right;
        let owner = o.network_identity().unwrap_or([u16::MAX, 0]);
        let master = Some(Key::Passive(self.owner, o.id));
        let now = r.resources.now_ms;
        let spawn = d.emitter.sample(
            &mut Emitter::new(now),
            now,
            pos.map(|v| v as f32),
            right,
            || r.damage.random_value(),
        )?;
        for shot in spawn {
            let mut doc = (*d.emitter.particle).clone();
            doc.rotation = shot.rotation.map(|v| v as i32);
            let obj = d.emitter.definitions[shot.object].clone();
            let packet = Packet {
                owner,
                secondary: [u16::MAX, 0],
                index: obj.index.try_into()?,
                parameter: slot.damage,
                identity: [u16::MAX, 0],
                motion: moving::movement(&doc, shot.position.map(round_coordinate), right)?,
                data: slot.data.clone(),
            };
            self.skill_motion_from(obj, Arc::new(doc), packet, now, false, master)?;
        }
        Ok(())
    }
    /// 944E14…944E4A 每条 15h 都读取独立编号并创建。重传按编号去重，同帧可以收到同一队员的多发。
    /// 944F0D 核对成员身份、发射方向及对应 PTL。步枪同为 22235 也不能交换轨迹或攻击值。
    pub(crate) fn receive_rose_emit(&mut self, p: Packet, now: i32) -> Result<bool> {
        let Some(o) = self
            .instances
            .iter()
            .find(|o| !o.dead && o.peer_id == Some(p.owner))
        else {
            return Ok(false);
        };
        let Class::CNBlackRose(d) = &o.definition.class else {
            return Ok(false);
        };
        let Some(team) = self.instances.iter().find_map(|m| {
            m.additional
                .rose
                .as_ref()
                .filter(|t| !m.dead && t.phase == ROSE_FIRE && t.slots.iter().any(|s| s.id == Some(o.id)))
        }) else {
            return Ok(false);
        };
        let i = usize::try_from(o.level)?;
        let slot = &team.slots[i];
        let Some(def) = d
            .emitter
            .definitions
            .iter()
            .find(|v| v.index == p.index as u32)
        else {
            return Ok(false);
        };
        if slot.damage != p.parameter
            || slot.data != p.data
            || p.secondary != [u16::MAX, 0]
            || !crate::particle::valid_rotation(&d.emitter.particle, p.motion.rotation)
        {
            return Ok(false);
        }
        let mut doc = (*d.emitter.particle).clone();
        doc.rotation = p.motion.rotation.map(i32::from);
        // 66164B 发射后队员仍在独立推进，运动起点由 93CDB0 传来，方向及 PTL 仍按本队员核对。
        if p.motion != moving::movement(&doc, p.motion.position, o.motion.right)? {
            return Ok(false);
        }
        let peer = p.identity;
        let master = Some(Key::Passive(self.owner, o.id));
        self.skill_motion_from(def.clone(), Arc::new(doc), p, now, true, master)?;
        self.instances
            .last_mut()
            .context("missing BlackRose projectile")?
            .receive_projectile(peer);
        Ok(true)
    }
}

impl PassiveObject {
    /// 6607AA、660880、660A89 带参数的状态在四项创建通知之后排队，不能在 15 前引用尚未分配的编号。
    pub(crate) fn rose_state_pending(&self) -> bool {
        self.additional.rose.as_ref().is_some_and(|t| !t.pending.is_empty())
    }
    /// 660D70 的阶段二依赖四名队员的 15。已登记队伍的开火阶段先于首发子弹。
    pub(crate) fn rose_firing(&self) -> bool {
        self.additional.rose.as_ref().is_some_and(|t| t.pending.first().is_some_and(|p| p.0 == 3))
    }
    /// 按队伍变换顺序逐条交付 05。
    pub(crate) fn publish_rose(&mut self, out: &mut Vec<PeerMessage>) -> Result<()> {
        if let (Some(t), Some([network_id, object_id])) = (&mut self.additional.rose, self.peer_id)
        {
            for (state, arguments) in t.pending.drain(..) {
                out.push(PeerMessage {
                    kind: 2,
                    opcode: SET_STATE,
                    body: SetStatePacket {
                        network_id,
                        object_id,
                        state,
                        arguments,
                    }
                    .encode_body()?,
                });
            }
        }
        Ok(())
    }
}

impl ObjectWorld {
    /// 660680 各队时钟独立。临时取出管理数据，防止创建新实例时切换借用或重排成员索引。
    pub(crate) fn advance_black_rose(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        for mi in 0..self.instances.len() {
            if self.instances[mi].dead {
                continue;
            }
            if let Some(mut team) = self.instances[mi].additional.rose.take() {
                let result = self.rose_tick(mi, &mut team, r);
                self.instances[mi].additional.rose = Some(team);
                result?;
            }
        }
        Ok(())
    }
    /// 6607DD…660D2E。只有角色控制端请求状态和创建攻击，观察端根据 05 展开同一批队员。
    fn rose_tick(&mut self, mi: usize, t: &mut Team, r: &mut CharacterRuntime) -> Result<()> {
        let def = self.instances[mi].definition.clone();
        let Class::CNBlackRoseManager(d) = &def.class else {
            unreachable!()
        };
        let now = r.resources.now_ms;
        let age = now.wrapping_sub(self.instances[mi].motion.spawn.at);
        // 65EB64…65EB79 把 Gunner.SD 的出场时间加到 L0，倒计时和到期共用此值。
        let duration = self.instances[mi].level.wrapping_add(d.appear);
        let controller = IsMyControlObject(r) && self.instances[mi].native_controls();
        if t.speed == 0 {
            t.speed = 286 * r.resources.attributes.movement_speed / 1000;
        }
        if t.phase == ROSE_WAIT {
            if !controller {
                return Ok(());
            }
            for i in 0..4 {
                let p = self.instances[mi].rose_packet(d, i, r.network_identity);
                t.slots[i].id = Some(crate::global::projectile::SendCreatePassiveObjectPacketPos(self,
                    d.members[i].clone(),
                    p,
                    vec![],
                    now,
                    true,
                )?);
            }
            let args = vec![r.damage.random_value() as i32];
            t.change(d, ROSE_APPEAR, &args, now)?;
            t.pending.push((ROSE_APPEAR, args));
            self.instances[mi].received_state = Some(ROSE_APPEAR);
        }
        let [x, y, _] = r.position();
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let gap = t.slots[0]
            .id
            .and_then(|id| self.instances.iter().find(|o| o.id == id))
            .map(|o| {
                let [a, b, _] = o.position();
                distance([x, y], [a, b])
            });
        let elapsed = now.wrapping_sub(t.since);
        if t.phase == ROSE_APPEAR && elapsed >= d.delay && !t.counted {
            r.resources.play("BL_ENTRANCE");
            t.counted = true;
        }
        if controller {
            let next = match t.phase {
                ROSE_EXIT => {
                    if elapsed >= d.disappear {
                        self.instances[mi].destroy()?;
                    }
                    None
                }
                _ if r.hp.dead
                    || if t.focus {
                        elapsed >= t.focus_ms
                    } else {
                        // 660A19 只在 +90C 为 -1 时才到 660BF1 读取未集中的自然寿命。
                        t.order.is_none() && age >= duration
                    } =>
                {
                    Some(ROSE_EXIT)
                }
                ROSE_APPEAR if elapsed >= d.appear => Some(ROSE_FIRE),
                ROSE_FIRE | ROSE_FOLLOW if t.order.is_some_and(|order| now >= order) => Some(ROSE_FIRE),
                ROSE_FIRE if !t.focus && elapsed >= d.cool && gap.is_some_and(|dist| dist >= t.start) => {
                    Some(ROSE_FOLLOW)
                }
                ROSE_FOLLOW if gap.is_some_and(|dist| dist < t.stop) => Some(ROSE_FIRE),
                _ => None,
            };
            if let Some(state) = next {
                let mut args = if state == ROSE_FOLLOW {
                    vec![]
                } else {
                    vec![(r.damage.random_value() % 4) as i32]
                };
                if state == ROSE_FIRE
                    && matches!(t.phase, ROSE_FIRE | ROSE_FOLLOW)
                    && t.order.is_some_and(|order| now >= order)
                {
                    args.push(1);
                }
                t.change(d, state, &args, now)?;
                t.pending.push((state, args));
                self.instances[mi].received_state = Some(state);
            }
        }
        let sample = t.phase == ROSE_FOLLOW && now.wrapping_sub(t.last_point) >= d.way_point;
        if sample {
            t.last_point = now;
        }
        let voice = t.voice.take();
        for i in 0..4 {
            let slot = &mut t.slots[i];
            let Some(index) = self
                .instances
                .iter()
                .position(|o| Some(o.id) == slot.id && !o.dead)
            else {
                continue;
            };
            let o = &mut self.instances[index];
            let def = o.definition.clone();
            let Class::CNBlackRose(member) = &def.class else {
                unreachable!()
            };
            if slot.phase != t.phase {
                if t.phase == ROSE_APPEAR && now < slot.show {
                    continue;
                }
                slot.phase = t.phase;
                o.received_state = Some(t.phase);
                match t.phase {
                    ROSE_APPEAR => slot.motion(o, member, 0, now, false)?,
                    ROSE_FIRE => {
                        if t.focus {
                            slot.idle = None;
                        }
                        if slot.idle.is_none() {
                            slot.shots = 0;
                            slot.spent = false;
                        }
                        o.motion.right = right;
                        slot.motion(
                            o,
                            member,
                            if slot.idle.is_some() { 1 } else { 2 },
                            now,
                            t.focus,
                        )?;
                    }
                    ROSE_FOLLOW => {
                        slot.moving = false;
                        slot.path.clear();
                        slot.segment = None;
                        slot.motion(o, member, 1, now, false)?;
                    }
                    ROSE_EXIT => slot.motion(o, member, 4, now, false)?,
                    _ => unreachable!(),
                }
            }
            if voice == Some(i) {
                let sounds = if t.phase == ROSE_EXIT {
                    ["BL_RO_OUT", "BL_AN_OUT", "BL_OL_OUT", "BL_ES_OUT"]
                } else if t.focus {
                    ["BL_RO_ATK2", "BL_AN_ATK2", "BL_OL_ATK2", "BL_ES_ATK2"]
                } else {
                    ["BL_RO_ATK", "BL_AN_ATK", "BL_OL_ATK", "BL_ES_ATK"]
                };
                o.class_sound(sounds[i]);
            }
            let mut fire = false;
            match t.phase {
                ROSE_FIRE => fire = slot.fire(o, member, i, t.focus, now, right)?,
                ROSE_FOLLOW => {
                    let first =
                        slot.segment.is_none() && slot.path.is_empty() && sample && now == t.since;
                    if sample && slot.path.back() != Some(&[x, y]) {
                        slot.path.push_back([x, y]);
                    }
                    let delay = if first {
                        Some(
                            (gap.context("missing BlackRose leader")? * 1000)
                                .checked_div(t.speed)
                                .context("invalid trace speed")?
                                + i as i32 * d.trace,
                        )
                    } else {
                        None
                    };
                    slot.trace(o, member, now, t.speed, delay)?;
                }
                _ => {}
            }
            if age >= duration - 6000 && !t.focus && matches!(t.phase, ROSE_FIRE | ROSE_FOLLOW) {
                slot.countdown(o, member, now, i == 0)?;
            }
            if fire && controller {
                self.rose_emit(index, slot, i, r)?;
            }
        }
        Ok(())
    }
}
