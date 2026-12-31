//! 6A4500 按同队场地对象的创建顺序连接白虎。6A4DF0 以相邻两只的实际距离派生运动块。

// 白虎切换动作通过附加参数指定进入传球还是返回光环。
const SWITCH_TO_LINK: i32 = 0;
const SWITCH_TO_AURA: i32 = 1;


const BAEKHO_APPEAR: u8 = crate::passive_object::state::FIRST_CUSTOM;
const BAEKHO_SWITCH: u8 = 3;
pub(super) const BAEKHO_AURA: u8 = 4;
const BAEKHO_WAIT: u8 = 5;
const BAEKHO_SEND: u8 = 6;
const BAEKHO_RECEIVE: u8 = 7;
const BAEKHO_LEAVE: u8 = 8;

use dnf_pvf::equipment::change_status as stat;
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::motion::GetUniformVelocity;
use super::*;
use crate::particle_scene::{GraphicSource, MotionEmitter};
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket};
type Packet = PassiveObjectPacket<ParticleMovement>;

use std::sync::{Mutex, Weak};

/// 6A50CA…6A50EF 的一次接球请求。保留完整飞行时间，来源的发射动画不拥有这个请求。
#[derive(Clone, Copy)]
struct Delivery {
    life: i32,
    // 只有双方均已提交发球并实际转向时才使用另一时刻的时长。
    source: Identity,
    opposite_life: i32,
}

/// 6A4E1B…6A4F24 从两端的位置、朝向、SD 偏移与 PTL 速度得到同一条飞行路径。
struct Flight {
    from: [i32; 3],
    to: [i32; 3],
    right: bool,
    life: i32,
}

impl Flight {
    /// 6A3EF0 横坐标相同时保持来源原朝向，目标偏移则始终按目标自身朝向计算。
    fn between(
        res: &Resources,
        mut from: [i32; 3],
        facing: bool,
        mut to: [i32; 3],
        target_right: bool,
    ) -> Result<Self> {
        let speed = res.particle.as_ref().context("missing BaekHo motion")?.axes[0].first[0];
        ensure!(speed > 0, "invalid BaekHo speed");
        let offset = res.sd.int("bh thunder x offset")?;
        let right = if to[0] == from[0] {
            facing
        } else {
            to[0] > from[0]
        };
        from[0] += if right { offset } else { -offset };
        from[2] = res.sd.int("bh thunder z offset")?;
        to[0] += if target_right { offset } else { -offset };
        to[2] = from[2];
        Ok(Self {
            from,
            to,
            right,
            life: (crate::global::motion::GetDistanceObject(from, to, false) * 1000 / speed).max(1),
        })
    }
}

/// 51CCE0 的查找结果属于实际在场实例。跨角色只持弱引用，重新占用相同网络号不能继承旧连线。
#[derive(Default)]
struct Endpoint {
    team: u16,
    id: Identity,
    state: u8,
    position: [i32; 3],
    right: bool,
    incoming: Option<Delivery>,
    remote: bool,
    // 本次状态 6 改变方向前的实际姿态及其目标。下一次非发射阶段撤销。
    turned: Option<(Identity, bool)>,
    // 旁观席先收到状态 7 时的合法来源。旧实例注销后弱引用不能授权同号新实例。
    early: Vec<Weak<Mutex<Endpoint>>>,
}

#[derive(Clone)]
pub(crate) struct Node {
    team: u16,
    id: Identity,
    at: i32,
    local_member: Option<bool>,
    instance: Weak<Mutex<Endpoint>>,
}

impl Node {
    /// 6A3C30 在每次计数或选取时读取实时阶段。同批 05h 之间没有房间扫描。
    fn member(&self) -> bool {
        self.instance.upgrade().is_some_and(|e| {
            let e = e.lock().unwrap();
            e.id == self.id && e.team == self.team && matches!(e.state, BAEKHO_SWITCH..=BAEKHO_RECEIVE)
        })
    }

    /// 扫描只保存次序，实际取目标时重新核对身份、队伍和这次状态提交后的阶段。
    fn resolve(&self) -> Option<Arc<Mutex<Endpoint>>> {
        let entry = self.instance.upgrade()?;
        {
            let e = entry.lock().unwrap();
            if e.id != self.id || e.team != self.team || !matches!(e.state, BAEKHO_WAIT..=BAEKHO_RECEIVE) {
                return None;
            }
        }
        Some(entry)
    }
}

pub(super) struct BaekHo {
    pub(super) speed: ChangeStatus,
    distances: [i32; 2],
    reduction: u8,
    bonus: [i32; 3],
    delays: [i32; 4],
    base: i32,
    nodes: Vec<Node>,
    switch: bool,
    due: Option<i32>,
    endpoint: Arc<Mutex<Endpoint>>,
    pending: Option<Packet>,
    before_local_update: Option<Box<Packet>>,
}

pub(super) struct OrbResources {
    smoke: Arc<GraphicSource>,
    send: EffectClip,
    trail: AttachedClip,
    initial: f32,
    reduced: f32,
}

impl OrbResources {
    /// 6A5B25、6A5D02 和 6A5F60 使用原版 PTL、出手 ANI 和 SD 浮点倍率。
    pub(super) fn load(
        a: &Archive,
        def: &ObjectDefinition,
        sd: &dnf_pvf::sd::Document,
    ) -> Result<Arc<Self>> {
        let smoke =
            crate::global::particle::CreateParticleCreater(a, &relative(&def.owner, "Particle/BaekHoThunderSmoke.ptl")?)?;
        let send = EffectClip::load(
            a,
            "passiveobject/character/priest/animation/baekhothundersend.ani",
        )?;
        let trail = AttachedClip::load(
            a,
            &def.owner,
            def.document
                .motions
                .first()
                .context("missing BaekHoThunder layer")?,
            0,
            1,
        )?;
        Ok(Arc::new(Self {
            smoke,
            send,
            trail,
            initial: *sd
                .floats
                .get("bh init size rate")
                .context("missing BaekHo rate")?,
            reduced: *sd
                .floats
                .get("bh reduced size rate")
                .context("missing BaekHo reduced rate")?,
        }))
    }
}

pub(in crate::passive_object) struct Orb {
    limits: [i32; 2],
    floor: i32,
    res: Arc<OrbResources>,
    scale: f32,
}

impl BaekHo {
    /// 6A4176…6A430C 先读静态距离、衰减和发射间隔，再读本次施法时的等级列。
    pub(super) fn read(
        r: &mut dnf_protocol::Reader<'_>,
        hp: i32,
    ) -> Result<(i32, i32, Mode, ChangeStatus)> {
        let jump = change(stat::JUMP_POWER, false, f32::from(r.u16()?));
        let distances = [r.u16()?, r.u16()?].map(i32::from);
        let reduction = r.u8()?;
        let bonus = [r.u16()?, r.u16()?, r.u16()?].map(i32::from);
        let delays = [r.u16()?, r.u16()?, r.u16()?, r.u16()?].map(i32::from);
        let duration = r.u32()? as i32;
        let speed = change(stat::MOVE_SPEED, false, f32::from(r.u16()?));
        let base = r.u32()? as i32;
        Ok((
            hp,
            duration,
            Mode::BaekHo(Self {
                speed,
                distances,
                reduction,
                bonus,
                delays,
                base,
                nodes: Vec::new(),
                switch: false,
                due: None,
                endpoint: Arc::default(),
                pending: None,
                before_local_update: None,
            }),
            jump,
        ))
    }

    /// 房间扫描仅更新同队实例和顺序，资格由 6A46F0 → 6A4500 的实时查询决定。
    fn connect(&mut self, team: u16, nodes: &[Node]) {
        self.nodes.clear();
        self.nodes
            .extend(nodes.iter().filter(|n| n.team == team).cloned());
    }

    /// 6A45D1 只在存续时间严格更长时替换首只，同龄保留原遍历顺序。
    fn first(&self, id: Identity) -> bool {
        self.nodes
            .iter()
            .find(|n| n.member())
            .is_some_and(|n| n.id == id)
    }

    /// 6A45ED…6A461F 的下一只严格更年轻，末端回到首只。同龄只选该组第一只。
    fn targets(&self, id: Identity) -> impl Iterator<Item = &Node> {
        let split = self
            .nodes
            .iter()
            .rposition(|n| n.id == id)
            .map_or(0, |index| {
                self.nodes.partition_point(|n| n.at <= self.nodes[index].at)
            });
        let mut previous = None;
        self.nodes[split..]
            .iter()
            .chain(&self.nodes[..split])
            .filter(|n| n.member())
            .filter(move |n| previous.replace(n.at) != Some(n.at))
            .take_while(move |n| n.id != id)
    }

    /// 6A3E10 沿连线跳过当前阶段尚不能接球的实例，不能依赖刚才扫描时的状态。
    fn next_target(&self, id: Identity) -> Option<(i32, Arc<Mutex<Endpoint>>)> {
        self.targets(id)
            .find_map(|n| Some((field::packed(n.id), n.resolve()?)))
    }

    /// 收包与本机状态提交共用同一份登记，角色更新结束前即可观察到 3→5、5→8 等变化。
    fn update_endpoint(&self, o: &PassiveObject, state: u8, team: Option<u16>) {
        let mut endpoint = self.endpoint.lock().unwrap();
        let id = o.local_identity();
        if endpoint.id != id || team.is_some_and(|t| t != endpoint.team) || !matches!(state, BAEKHO_WAIT..=BAEKHO_RECEIVE)
        {
            endpoint.incoming = None;
            endpoint.early.clear();
            endpoint.turned = None;
        }
        if let Some(team) = team {
            endpoint.team = team;
        }
        if state != BAEKHO_SEND {
            endpoint.turned = None;
        }
        endpoint.remote = o.remote;
        endpoint.id = id;
        endpoint.state = state;
        endpoint.right = o.motion.right;
        endpoint.position = o.position();
    }

    /// 6A4F01、6A5015。距离和速度决定寿命，第三只起按 S7…9 修改 L3。
    fn orb(
        &self,
        o: &PassiveObject,
        res: &Resources,
        flight: Flight,
        count: usize,
    ) -> Result<Packet> {
        let mut doc = res
            .particle
            .as_ref()
            .context("missing BaekHo motion")?
            .as_ref()
            .clone();
        let speed = doc.axes[0].first[0];
        let Flight {
            from,
            to,
            right,
            life,
        } = flight;
        let angle = projectile_direction(from, to);
        doc.rotation[0] = if right { angle } else { 180 - angle };
        doc.life = Some(life);
        let mut data = Vec::new();
        for v in self.distances {
            data.extend(((v * 1000 / speed) as u16).to_le_bytes());
        }
        data.push(self.reduction);
        let bonus = if count >= 3 {
            self.bonus[(count - 3).min(2)]
        } else {
            0
        };
        let parameter = (self.base + 100).wrapping_mul(bonus + 100) / 100 - 100;
        Ok(Packet {
            motion: moving::movement(&doc, from, right)?,
            parameter,
            data,
            index: ORB,
            owner: o.peer_id.unwrap_or([u16::MAX, 0]),
            identity: [u16::MAX; 2],
            secondary: [u16::MAX, 0],
        })
    }

    /// 6A578C→51CCE0 按控制端发送的完整身份查找在场白虎。观察端的创建时刻和遍历顺序可不同。
    fn target(&self, o: &PassiveObject, packed: i32) -> Option<Arc<Mutex<Endpoint>>> {
        if o.remote {
            self.nodes
                .iter()
                .find(|t| t.id != o.local_identity() && field::packed(t.id) == packed)?
                .resolve()
        } else {
            let (id, endpoint) = self.next_target(o.local_identity())?;
            (id == packed).then_some(endpoint)
        }
    }

    /// 第三席分两条 NUDP 通路接收。只允许同队另一控制席、当前能发球且按原 PTL 算出相同时长的来源。
    fn early_sources<'a>(
        &'a self,
        o: &'a PassiveObject,
        res: &'a Resources,
        life: i32,
    ) -> impl Iterator<Item = Weak<Mutex<Endpoint>>> + 'a {
        self.nodes.iter().filter_map(move |n| {
            if !o.remote || n.id[0] == o.local_identity()[0] {
                return None;
            }
            let entry = n.resolve()?;
            let src = entry.lock().unwrap();
            if !src.remote || !matches!(src.state, BAEKHO_WAIT | BAEKHO_RECEIVE) {
                return None;
            }
            let expected =
                Flight::between(res, src.position, src.right, o.position(), o.motion.right).ok()?;
            (expected.life == life).then(|| n.instance.clone())
        })
    }

    /// 6A5134 施放时须绑定同队连线中的另一只白虎，延时通知不可带负数。
    pub(super) fn accepts(
        &self,
        o: &PassiveObject,
        res: &Resources,
        state: u8,
        args: &[i32],
    ) -> bool {
        match (o.received_state, state, args) {
            (Some(BAEKHO_APPEAR | BAEKHO_AURA), BAEKHO_SWITCH, [SWITCH_TO_LINK])
            | (Some(BAEKHO_WAIT | BAEKHO_RECEIVE), BAEKHO_SWITCH, [SWITCH_TO_AURA])
            | (Some(BAEKHO_APPEAR | BAEKHO_SWITCH), BAEKHO_AURA, [])
            | (Some(BAEKHO_SWITCH | BAEKHO_SEND), BAEKHO_WAIT, [])
            | (Some(BAEKHO_APPEAR..=BAEKHO_RECEIVE), BAEKHO_LEAVE, []) => true,
            (Some(BAEKHO_RECEIVE), BAEKHO_WAIT, [ms]) => *ms >= 0,
            (Some(BAEKHO_WAIT | BAEKHO_SEND), BAEKHO_RECEIVE, [ms]) => {
                let (incoming, turned) = {
                    let e = self.endpoint.lock().unwrap();
                    (e.incoming, e.turned)
                };
                if let Some(r) = incoming {
                    r.life == *ms
                        || (turned.is_some_and(|(id, _)| id == r.source) && r.opposite_life == *ms)
                } else {
                    self.early_sources(o, res, *ms).next().is_some()
                }
            }
            (Some(BAEKHO_WAIT | BAEKHO_RECEIVE), BAEKHO_SEND, [id]) => self.target(o, *id).is_some(),
            _ => false,
        }
    }

    /// 6A5134…6A591F 以状态三的参数区分出圈与入圈，状态六发射，状态七接收。
    pub(super) fn state(
        &mut self,
        o: &mut PassiveObject,
        res: &Resources,
        state: u8,
        args: &[i32],
        now: i32,
        start: bool,
        radius: i32,
    ) -> Result<()> {
        let old = o.received_state;
        ensure!(
            start || self.accepts(o, res, state, args),
            "invalid BaekHo state"
        );
        if state == BAEKHO_SEND {
            let dest = self.target(o, args[0]).context("invalid BaekHo target")?;
            // 6A4FFD 在状态六提交时按当前成员计算。不同控制席同帧各自推进后才互相收包，
            // 发射席可能尚未见到本机刚提交的入圈或退场。同席及其他已到达的 05h 一律用实时值。
            let mut count = 0;
            let mut before_local = 0;
            for n in &self.nodes {
                let active = n.member();
                count += usize::from(active);
                before_local += usize::from(n.local_member.unwrap_or(active));
            }
            let mut dest = dest.lock().unwrap();
            let original = o.motion.right;
            let path = |right| Flight::between(res, o.position(), original, dest.position, right);
            let shot = self.orb(o, res, path(dest.right)?, count)?;
            let opposite_life = path(!dest.right)?.life;
            let source = o.local_identity();
            // 相向首发时，另一席可能已经在自己的状态六转向。保留该次实际转向前的完整发球样本。
            let previous = dest
                .turned
                .filter(|&(id, _)| id == source)
                .map_or(dest.right, |(_, right)| right);
            self.before_local_update =
                if o.remote && (previous != dest.right || before_local != count) {
                    Some(Box::new(self.orb(o, res, path(previous)?, before_local)?))
                } else {
                    None
                };
            let sent = Arc::downgrade(&self.endpoint);
            if dest.early.iter().any(|e| e.ptr_eq(&sent)) {
                dest.early.clear();
            } else {
                dest.incoming = Some(Delivery {
                    life: shot.motion.life,
                    source,
                    opposite_life,
                });
            }
            let target = dest.id;
            drop(dest);
            self.endpoint.lock().unwrap().turned =
                (original != shot.motion.right).then_some((target, original));
            self.due = Some(now.wrapping_add(500));
            o.motion.right = shot.motion.right;
            self.pending = Some(shot);
        } else if state == BAEKHO_RECEIVE {
            // 6A57EA 读取目标控制席提交的完整时长。仅登记一次，迟到的来源 6 不再重放接球。
            let life = args[0];
            let early = self.endpoint.lock().unwrap().incoming.take().is_none();
            if early {
                let sources = self.early_sources(o, res, life).collect();
                self.endpoint.lock().unwrap().early = sources;
            }
            self.due = Some(now.wrapping_add(life));
        } else {
            self.due = if state == BAEKHO_WAIT {
                args.first().map(|t| now.wrapping_add(*t))
            } else {
                None
            };
        }
        let mut floor = false;
        match state {
            BAEKHO_APPEAR => {
                for (i, layer) in [1, -2, -1].into_iter().enumerate() {
                    res.attach(o, i, layer, 0, false, 1., now)?;
                }
                floor = true;
            }
            BAEKHO_SWITCH => {
                self.switch = args[0] != SWITCH_TO_LINK;
                let base = if self.switch { 8 } else { 3 };
                res.motion(o, base, now)?;
                for (i, layer) in [1, -2, -1, 1].into_iter().enumerate() {
                    res.attach(o, base + i + 1, layer, 0, i == 3, 1., now)?;
                }
                if !self.switch {
                    res.cycle_ground(o, now, true)?;
                }
                o.class_sound("BECK_CHANGE");
                floor = self.switch;
            }
            BAEKHO_AURA => {
                res.motion(o, 13, now)?;
                for (i, layer) in [1, -2, -1].into_iter().enumerate() {
                    res.attach(o, 14 + i, layer, 0, false, 1., now)?;
                }
                o.play_motion_sound(10000, "BECK_CIRCLE_LOOP");
            }
            BAEKHO_WAIT..=BAEKHO_RECEIVE => {
                if !matches!(old, Some(BAEKHO_WAIT..=BAEKHO_RECEIVE)) {
                    res.motion(o, 17, now)?;
                    o.attached.clear();
                    res.attach(o, 18, 1, 0, false, 1., now)?;
                    res.attach(o, 19, 1, 0, true, 1., now)?;
                }
            }
            BAEKHO_LEAVE => {
                o.damage_box_enabled = false;
                if old == Some(BAEKHO_AURA) {
                    res.motion(o, 20, now)?;
                    for (i, layer) in [1, -2, -1].into_iter().enumerate() {
                        res.attach(o, 21 + i, layer, 0, false, 1., now)?;
                    }
                    res.cycle_ground(o, now, true)?;
                } else {
                    res.motion(o, 8, now)?;
                    res.attach(o, 9, 1, 0, false, 1., now)?;
                    res.attach(o, 12, 1, 0, true, 1., now)?;
                }
                o.class_sound("HYUN_OUT");
            }
            _ => unreachable!(),
        }
        if floor {
            for i in 24..=26 {
                let scale = if i == 26 {
                    1.
                } else {
                    (radius * 2) as f32 * (1. / 448.)
                };
                res.attach(o, i, i as i32 - 27, 0, true, scale, now)?;
            }
        }
        self.update_endpoint(o, state, None);
        Ok(())
    }

    /// 6A4814…6A4CCE 由首只发起第一轮。末只被移除时剩余单只恢复光环。
    pub(super) fn advance(
        &mut self,
        o: &mut PassiveObject,
        res: &Resources,
        state: u8,
        phase_at: i32,
        now: i32,
        alive: bool,
        expired: bool,
        finished: bool,
    ) -> Result<Option<(u8, Vec<i32>)>> {
        if state == BAEKHO_AURA {
            res.cycle_ground(o, now, false)?;
        }
        if state == BAEKHO_LEAVE {
            if finished {
                // 6A4BBC…6A4C52 连线中退场先播放 ChainToAura，再转入消失本体。
                if o.motion_path.as_deref() == Some(res.clip(8)?.path.as_str()) {
                    res.motion(o, 20, now)?;
                    res.attach(o, 21, 1, 0, false, 1., now)?;
                } else {
                    // D6FF9C 的 +170 为 4ABA40，6A4C52 只申请注销。观察席保留身份等待首次 17h。
                    o.request_native_removal()?;
                }
            }
            return Ok(None);
        }
        if o.remote {
            return Ok(None);
        }
        if !alive || expired && matches!(state, BAEKHO_AURA | BAEKHO_WAIT) {
            return Ok(Some((BAEKHO_LEAVE, vec![])));
        }
        let incoming = self.endpoint.lock().unwrap().incoming;
        let next = match state {
            BAEKHO_APPEAR if finished => Some(
                if self
                    .nodes
                    .iter()
                    .any(|n| n.id != o.local_identity() && n.member())
                {
                    (BAEKHO_SWITCH, vec![SWITCH_TO_LINK])
                } else {
                    (BAEKHO_AURA, vec![])
                },
            ),
            BAEKHO_SWITCH if finished => Some((if self.switch { BAEKHO_AURA } else { BAEKHO_WAIT }, vec![])),
            BAEKHO_AURA if self.targets(o.local_identity()).next().is_some() => Some((BAEKHO_SWITCH, vec![SWITCH_TO_LINK])),
            BAEKHO_WAIT | BAEKHO_SEND if let Some(delivery) = incoming => Some((BAEKHO_RECEIVE, vec![delivery.life])),
            BAEKHO_WAIT if self.targets(o.local_identity()).next().is_none() => Some((BAEKHO_SWITCH, vec![SWITCH_TO_AURA])),
            BAEKHO_WAIT if self.first(o.local_identity()) => {
                // 6A4978…6A49D8 首次设定等待时才沿 +8C8 检查 6 和 7，已有的截止时间不重新计算。
                if self.due.is_none()
                    && !self.targets(o.local_identity()).any(|node| {
                        node.resolve()
                            .is_some_and(|e| matches!(e.lock().unwrap().state, BAEKHO_SEND | BAEKHO_RECEIVE))
                    })
                {
                    self.due = Some(now.wrapping_add(res.sd.int("bh init delay")?));
                }
                if self.due.is_some_and(|t| now >= t) {
                    self.next_target(o.local_identity())
                        .map(|(id, _)| (BAEKHO_SEND, vec![id]))
                } else {
                    None
                }
            }
            BAEKHO_SEND if self.due.is_some_and(|t| now >= t) && now >= phase_at => Some((BAEKHO_WAIT, vec![])),
            BAEKHO_RECEIVE if self.due.is_some_and(|t| now >= t) => {
                // 6A4AEF…6A4BB7 到达时先重查下一只。只剩自己则回光环，首只的等待也不能提前触发。
                let Some((id, _)) = self.next_target(o.local_identity()) else {
                    return Ok(Some((BAEKHO_SWITCH, vec![SWITCH_TO_AURA])));
                };
                let count = self.nodes.iter().filter(|n| n.member()).count();
                let delay = self.delays[count.saturating_sub(2).min(3)];
                if self.first(o.local_identity()) && delay > 0 {
                    Some((BAEKHO_WAIT, vec![delay]))
                } else {
                    Some((BAEKHO_SEND, vec![id]))
                }
            }
            _ => None,
        };
        Ok(next)
    }
}

impl ObjectWorld {
    /// 6A46F0 的房间扫描横跨施法者。仅把在场白虎按队伍及生成时刻交给各自的环。
    pub(crate) fn baekho_nodes(&self, team: u16) -> impl Iterator<Item = Node> + '_ {
        self.instances.iter().filter_map(move |o| {
            let Mode::BaekHo(b) = &o.additional.priest_field.as_ref()?.mode else {
                return None;
            };
            let state = if o.dead { crate::passive_object::state::STAND } else { o.received_state? };
            b.update_endpoint(o, state, Some(team));
            if !matches!(state, BAEKHO_APPEAR..=BAEKHO_RECEIVE) {
                return None;
            }
            Some(Node {
                team,
                id: o.local_identity(),
                at: o.motion.spawn.at,
                local_member: (!o.remote).then_some(matches!(state, BAEKHO_SWITCH..=BAEKHO_RECEIVE)),
                instance: Arc::downgrade(&b.endpoint),
            })
        })
    }

    /// 不同队伍的白虎不交叉选取；出现期可以检查其他节点，不参与攻击。
    pub(crate) fn connect_baekho(&mut self, team: u16, nodes: &[Node]) {
        for o in &mut self.instances {
            if let Some(Field {
                mode: Mode::BaekHo(b),
                ..
            }) = o.additional.priest_field.as_deref_mut()
            {
                b.connect(team, nodes);
            }
        }
    }

    /// 6A50AA 只有发送者创建带 PTL 的物件，接收端只提交一次已核对的运动副本。
    fn place_baekho(&mut self, index: usize, p: Packet, now: i32, peer: bool) -> Result<()> {
        let source = &self.instances[index];
        let master = Some(source.candidate().key);
        let res = &source
            .additional
            .priest_field
            .as_ref()
            .context("missing BaekHo")?
            .res;
        let def = res.child.as_ref().context("missing BaekHoThunder")?.clone();
        let orb = res
            .orb
            .as_ref()
            .context("missing BaekHo resources")?
            .clone();
        let mut doc = res
            .particle
            .as_ref()
            .context("missing BaekHo motion")?
            .as_ref()
            .clone();
        doc.rotation = p.motion.rotation.map(i32::from);
        doc.life = Some(p.motion.life);
        let limits = [0, 2].map(|i| i32::from(u16::from_le_bytes([p.data[i], p.data[i + 1]])));
        let binding = peer.then_some((p.identity[0], Some(p.identity[1])));
        crate::global::projectile::AddObject(self,
            ObjectSpawn {
                definition: def,
                master,
                level: p.parameter,
            },
            Some(doc.into()),
            moving::initial_motion(&p.motion, now),
            false,
            binding,
        )?;
        let o = self.instances.last_mut().context("missing BaekHoThunder")?;
        o.attack
            .as_mut()
            .context("missing BaekHoThunder ATK")?
            .damage_bonus = p.parameter;
        o.attached.push(orb.trail.start(now, 0.)?);
        crate::global::particle::AddParticleObject(MotionEmitter::new(
            &orb.smoke,
            o.position(),
            orb.initial,
            now,
        ), &mut o.motion_emitters);
        o.scene_effects
            .push(orb.send.CreatePooledObject(now, o.position(), o.motion.right)?);
        o.additional.baekho_orb = Some(Box::new(Orb {
            limits,
            floor: i32::from(p.data[4]),
            scale: orb.initial,
            res: orb,
        }));
        if !peer && p.owner != [u16::MAX, 0] {
            o.particle_creation = Some(Box::new(p));
        }
        Ok(())
    }

    /// 物件遍历后统一登记本帧的派生，避免同一运动实例在出生帧推进两次。
    pub(super) fn launch_baekho(&mut self, index: usize, now: i32) -> Result<()> {
        if let Some(Field {
            mode: Mode::BaekHo(b),
            ..
        }) = self.instances[index].additional.priest_field.as_deref_mut()
            && let Some(p) = b.pending.take()
        {
            self.place_baekho(index, p, now, false)?;
        }
        Ok(())
    }
}

impl Node {
    /// 6A45D1 在同一队伍选择存续最久的节点，重复时间保留场景遍历顺序。
    pub(crate) fn order(nodes: &mut [Node]) {
        nodes.sort_by_key(|n| (n.team, n.at));
    }
}

impl ObjectWorld {
    /// 944F1F 验证生成席、第一归属、完整运动参数及所有五个附加字节。
    pub(crate) fn receive_baekho_orb(&mut self, body: &[u8], seat: u8, now: i32) -> Result<bool> {
        let Ok(packet) = Packet::decode_particle(body) else {
            return Ok(false);
        };
        if packet.index != ORB
            || packet.identity[0] != passive_network(seat)
            || packet.identity[1] == u16::MAX
            || self
                .instances
                .iter()
                .any(|o| o.peer_id == Some(packet.identity))
        {
            return Ok(false);
        }
        let Some(index) = self
            .instances
            .iter()
            .position(|o| !o.dead && o.remote && o.peer_id == Some(packet.owner))
        else {
            return Ok(false);
        };
        let Some(Field {
            mode: Mode::BaekHo(b),
            ..
        }) = self.instances[index]
            .additional
            .priest_field
            .as_deref_mut()
        else {
            return Ok(false);
        };
        let Some(expected) = b.pending.as_ref() else {
            return Ok(false);
        };
        let mut compare = packet.clone();
        compare.identity = expected.identity;
        if &compare != expected && b.before_local_update.as_deref() != Some(&compare) {
            return Ok(false);
        }
        b.pending = None;
        b.before_local_update = None;
        self.place_baekho(index, packet, now, true)?;
        Ok(true)
    }
}

impl PassiveObject {
    /// 17h 或本地注销可早于下一轮房间扫描，立即使所有角色持有的旧白虎引用失效。
    pub(in crate::passive_object) fn retire_baekho(&self) {
        if let Some(Field {
            mode: Mode::BaekHo(b),
            ..
        }) = self.additional.priest_field.as_deref()
        {
            b.update_endpoint(self, 0, None);
        }
    }
}

impl PassiveObject {
    /// 6A5EB9…6A602B 只在超过第一时间点后缩放攻击倍率和动画，独立 PTL 继续跟随发射原点。
    pub(in crate::passive_object) fn advance_baekho_orb(&mut self, now: i32) {
        let position = self.position();
        let Some(orb) = self.additional.baekho_orb.as_mut() else {
            return;
        };
        let age = now.wrapping_sub(self.motion.spawn.at);
        if age > orb.limits[0] {
            let t = age - orb.limits[0];
            let span = orb.limits[1] - orb.limits[0];
            let rate = GetUniformVelocity(100., orb.floor as f32, t, span);
            if let Some(atk) = self.attack.as_mut() {
                SetCurrentAttackBonusRate(atk, (self.level + 100).wrapping_mul(rate) / 100 - 100);
            }
            let size =
                crate::random::interpolate_range(orb.res.initial, orb.res.reduced, t, span) as f32;
            if size != orb.scale && orb.scale > 0. {
                if let Some(clock) = &mut self.animation {
                    Arc::make_mut(&mut clock.clip).scale_boxes(size / orb.scale);
                }
                self.additional.scale = Some(size);
                for layer in &mut self.attached {
                    layer.scale = size;
                }
                orb.scale = size;
            }
        }
        for stream in &mut self.motion_emitters {
            crate::global::particle::SetCNRDObjectParticlePos(stream, position);
            stream.scale = orb.scale;
        }
    }
}

impl ObjectWorld {
    /// 51E1F9 → 4FD040 按状态提交顺序发送。已收集的 05h 可能跨两次推进，不能按物件下标重新分组。
    pub(crate) fn publish_baekho_request(&mut self, index: usize, out: &mut Vec<PeerMessage>) {
        let Some(id) = self.instances[index].peer_id else {
            return;
        };
        // 来源可能比目标后生成。必须先交付其 6，再交付下一次推进中目标请求的 7，最后发布 24021。
        let members = &self.instances;
        Self::drain_baekho_states(&mut self.messages, out, |key| {
            members
                .iter()
                .any(|o| o.peer_id == Some(key) && o.definition.index == u32::from(BAEKHO))
        });
        Self::drain_baekho_states(&mut self.instances[index].messages, out, |key| key == id);
    }

    /// 仅提取当前物件表内白虎的 05h，角色、其他职业物件和原有消息的相对顺序保持不变。
    fn drain_baekho_states(
        source: &mut Vec<PeerMessage>,
        out: &mut Vec<PeerMessage>,
        belongs: impl Fn(Identity) -> bool,
    ) {
        let mut i = 0;
        while i < source.len() {
            let msg = &source[i];
            if msg.opcode == SET_STATE
                && SetStatePacket::decode_body(&msg.body)
                    .is_ok_and(|s| belongs([s.network_id, s.object_id]))
            {
                out.push(source.remove(i));
            } else {
                i += 1;
            }
        }
    }
}
