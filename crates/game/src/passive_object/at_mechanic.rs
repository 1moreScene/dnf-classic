//! 601B60、601DE0、601EE0。母机的发射计时、角色名下的定点对象和直接命中走同一次登记。
/// 机体的出场、攻击和退场按 05 推进。
const G0_APPEAR: u8 = crate::passive_object::state::FIRST_CUSTOM;
const G0_FIRE: u8 = 3;
const G0_END: u8 = 4;

/// 导弹和激光使用自己的飞行及命中通知。
const SHOT_FLYING: u8 = crate::passive_object::state::FIRST_CUSTOM;
const SHOT_EXPLODE: u8 = 3;

use crate::global::object::{GetDirection, GetYPos, GetZPos};
use crate::global::skill::{GetIntData, GetPower, GetSkill};
#[cfg(test)]
#[path = "at_mechanic/at_mechanic_footprint_test.rs"]
mod at_mechanic_footprint;
mod flight;
mod laser;
mod visual;
use super::*;
use crate::{
    character::{movement::MovementDirection, runtime::CharacterRuntime},
    interval_timer::IntervalTimer,
    random::interpolate_curve,
    skill::SkillModifierChain,
};
use dnf_protocol::peer::{ObjectMessage, StationaryObjectPacket};
use flight::Flight;

type Header = StationaryObjectPacket<0>;
pub(crate) use dnf_protocol::peer::G0_BODY as BODY;
use dnf_protocol::peer::{G0_LASER as LASER, G0_MISSILE as MISSILE};
pub(super) struct Resources {
    clips: Vec<AttachedClip>,
    body: Option<visual::Visual>,
    laser: Option<laser::Laser>,
    smoke: Vec<EffectClip>,
}
impl Resources {
    /// 610710 的三个具体构造函数只按原 OBJ 的 ETC 顺序取模板。
    pub(super) fn load(
        a: &Archive,
        owner: &str,
        d: &PassiveObjectDocument,
        index: u32,
    ) -> Result<Box<Self>> {
        let n = if index == u32::from(MISSILE) { 5 } else { 1 };
        ensure!(d.motions.len() >= n, "G0 OBJ {index} ETC missing");
        let clips = d.motions[..n]
            .iter()
            .map(|name| AttachedClip::load(a, owner, name, 0, 0))
            .collect::<Result<_>>()?;
        Ok(Box::new(Self {
            clips,
            // 66B6E7、66B73F、66B797 各向 CNDrawFootprint 登记 35 的投影间距。
            smoke: if index == u32::from(MISSILE) {
                [
                    "passiveobject/character/gunner/animation/tempester/missilesmoke1.ani",
                    "passiveobject/character/gunner/animation/tempester/missilesmoke2.ani",
                    "passiveobject/character/gunner/animation/tempester/missilesmoke3.ani",
                ]
                .into_iter()
                .map(|p| EffectClip::load(a, p))
                .collect::<Result<_>>()?
            } else {
                Vec::new()
            },
            body: (index == u32::from(BODY))
                .then(|| visual::Visual::load(a, owner, d))
                .transpose()?,
            laser: (index == u32::from(LASER))
                .then(|| laser::Laser::load(a, owner, d))
                .transpose()?,
        }))
    }
    /// +FC 换主体时原生 +104 安装的机体层继续用原时钟。
    fn main(&self, o: &mut PassiveObject, i: usize, now: i32) -> Result<()> {
        let c = &self.clips[i];
        let layers = std::mem::take(&mut o.attached);
        o.install_motion(c.path.clone(), Some(c.clip.clone()), now)?;
        o.attached = layers;
        Ok(())
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Payload {
    rounds: u8,
    damage: [i32; 5],
    position: [i16; 3],
    right: bool,
}
impl Payload {
    /// 727056 只在锁定结束后的实际出手帧读 S11 和五个 562760，保留原 PVP 换算。
    pub(crate) fn read(r: &CharacterRuntime, m: &mut SkillModifierChain) -> Result<Self> {
        let s = GetSkill(&r.skills, crate::jobs::at_gunner::at_mechanic::G0)
            .filter(|s| s.level > 0)
            .context("missing G0 skill")?;
        let rounds = GetIntData(s, 11, Some(m)).try_into()?;
        ensure!(rounds > 0, "invalid G0 gatling count");
        let [x, y, z] = r.position();
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let position = [x + if right { -110 } else { 110 }, y, z + 60].map(|x| x as i16);
        Ok(Self {
            rounds,
            damage: [0, 1, 2, 3, 4].map(|i| GetPower(s, i, Some(m))),
            position,
            right,
        })
    }
    /// 5E0940、5C42C0 的 BYTE 和四个 DWORD 排列与本体参数分开。
    fn bytes(&self) -> Vec<u8> {
        std::iter::once(self.rounds)
            .chain(self.damage[1..].iter().flat_map(|n| n.to_le_bytes()))
            .collect()
    }
    /// 收包不能用另一角色的 96、旧等级或伪造位置替换发射快照。
    pub(crate) fn matches<const N: usize>(
        &self,
        r: &CharacterRuntime,
        p: &StationaryObjectPacket<N>,
    ) -> bool {
        p.index == BODY
            && p.owner == r.network_identity
            && p.parameter == self.damage[0]
            && p.data.as_slice() == self.bytes()
            && p.position == self.position
            && p.direction == self.right.into()
    }
}
pub(crate) struct Armament {
    body: Arc<ObjectDefinition>,
    weapons: [Arc<ObjectDefinition>; 2],
}
impl Armament {
    /// 三个模板经公共原生工厂预读，每枚弹只分配自己的计时与动画。
    pub(crate) fn load(a: &Archive) -> Result<Self> {
        let def = |i: u16| ObjectDefinition::load(a, i.into()).map(Arc::new);
        Ok(Self {
            body: def(BODY)?,
            weapons: [def(MISSILE)?, def(LASER)?],
        })
    }
    /// 669550 本机和接收席在同一初始化入口装配。只有角色控制席发布 15。
    pub(crate) fn spawn(
        &self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        data: Payload,
        locks: &[Identity],
        peer: Option<Identity>,
        now: i32,
    ) -> Result<()> {
        let p = Header {
            owner: r.network_identity,
            identity: peer.unwrap_or([u16::MAX, 0]),
            index: BODY,
            position: data.position,
            parameter: data.damage[0],
            direction: data.right.into(),
            data: [],
        };
        let n = i32::from(data.rounds);
        crate::global::projectile::SendCreatePassiveObjectPacket(
            w,             self.body.clone(),
            p,
            data.bytes(),
            now,
            peer.is_none(),
            |o, _| {
                let d = o.definition.clone();
                let factory::Class::CNG0(res) = &d.class else {
                    anyhow::bail!("missing G0 factory")
                };
                o.attack_enabled = false;
                o.attack.as_mut().context("missing G0Gatling")?.damage = data.damage[0] as f32;
                o.hit_effect =
                    Some("passiveobject/character/gunner/animation/g0/gatlinghiteffect.ani");
                o.received_state = Some(G0_APPEAR);
                o.last_class_reset = now;
                res.body.as_ref().unwrap().start(o, now)?;
                o.additional.g0 = Some(Box::new(Instance::Body(Mother {
                    payload: data,
                    owner: r.network_identity,
                    weapons: self.weapons.clone(),
                    marks: locks.to_vec(),
                    targets: vec![],
                    pending: vec![],
                    seen: vec![],
                    received: [0; 2],
                    gatling: IntervalTimer::new(4500 / n, n + 1, false, true),
                    missile: IntervalTimer::new(300, 12, false, true),
                    laser: IntervalTimer::new(200, 6, false, true),
                    visual: visual::State::default(),
                    shake: IntervalTimer::new(50, -1, false, true),
                })));
                Ok(())
            },
        )?;
        Ok(())
    }
    /// 66B584、66C048 的父号都是根角色。逐枚验证已开火的母机、序号、目标、位置及两份攻击参数。
    pub(crate) fn receive_child<const N: usize>(
        &self,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<bool> {
        if !matches!(N, 5 | 9) || !matches!(p.index, MISSILE | LASER) {
            return Ok(false);
        }
        let laser = p.index == LASER;
        let slot = usize::from(laser);
        let Some((i, m)) = w.instances.iter().enumerate().find_map(|(i, o)| {
            if o.dead || !o.remote || o.received_state != Some(G0_FIRE) {
                return None;
            }
            let Instance::Body(m) = o.additional.g0.as_deref()? else {
                return None;
            };
            (m.owner == p.owner).then_some((i, m))
        }) else {
            return Ok(false);
        };
        let count = m.received[slot];
        if count >= if laser { 12 } else { 24 } || m.seen.contains(&p.identity) {
            return Ok(false);
        }
        let n = count / 2;
        let lane = count % 2;
        let target = (N == 9).then(|| {
            [
                u16::from_le_bytes([p.data[7], p.data[8]]),
                u16::from_le_bytes([p.data[5], p.data[6]]),
            ]
        });
        if target.is_some_and(|id| !m.marks.contains(&id)) {
            return Ok(false);
        }
        let mut request = m.child(m.payload.position.map(i32::from), laser, n, lane, target);
        if p.direction != request.p.direction
            || p.parameter != request.p.parameter
            || p.data.as_slice() != request.data
            || p.position
                .iter()
                .zip(request.p.position)
                .enumerate()
                .any(|(axis, (a, b))| a.abs_diff(b) > u16::from(axis != 1))
        {
            return Ok(false);
        }
        request.p.identity = p.identity;
        request.p.position = p.position;
        request.spawn(w, now, false)?;
        if let Some(Instance::Body(m)) = w.instances[i].additional.g0.as_deref_mut() {
            m.received[slot] += 1;
            m.seen.push(p.identity);
        }
        Ok(true)
    }
}
pub(super) struct Child {
    definition: Arc<ObjectDefinition>,
    p: Header,
    data: Vec<u8>,
    target: Option<Identity>,
}
impl Child {
    /// 66AA00、66AD00 以附加字节指定轨迹和周边攻击力。临时对象直到控制席提交才有网络编号。
    pub(super) fn spawn(self, w: &mut ObjectWorld, now: i32, control: bool) -> Result<()> {
        let target = self.target;
        crate::global::projectile::SendCreatePassiveObjectPacket(w, self.definition, self.p, self.data, now, control, |o, b| {
            Flight::start(o, b, target, now, control)
        })?;
        Ok(())
    }
}
pub(super) enum Instance {
    Body(Mother),
    Projectile(Flight),
}
pub(super) struct Mother {
    payload: Payload,
    owner: Option<Identity>,
    weapons: [Arc<ObjectDefinition>; 2],
    marks: Vec<Identity>,
    targets: Vec<Identity>,
    pending: Vec<Child>,
    seen: Vec<Identity>,
    received: [usize; 2],
    gatling: IntervalTimer,
    missile: IntervalTimer,
    laser: IntervalTimer,
    shake: IntervalTimer,
    visual: visual::State,
}
impl Mother {
    /// DC0274…DC02DC 以轮次取两个炮口，镜像只改变 X。方向字节和激光的 0…11 号使用不同编码。
    fn child(
        &self,
        [x, y, z]: [i32; 3],
        laser: bool,
        n: usize,
        lane: usize,
        target: Option<Identity>,
    ) -> Child {
        let (index, ordinal, at, dx, dy, dz) = if laser {
            let j = [0, 0, 1, 2, 2, 3][n];
            let (x, y, z) = [(-65, 1, 218), (-13, -2, 214)][lane];
            (LASER, (n + 6 * lane) as u8, 3, x - 14 * j, y, z - 18 * j)
        } else {
            let (x, z) = [
                [(-27, 172), (-22, 166), (-17, 160)],
                [(51, 172), (56, 167), (61, 162)],
            ][lane][n % 3];
            (MISSILE, (1 - lane) as u8, 1, x, 1, z + 5)
        };
        let position = [
            x + if self.payload.right { dx } else { -dx },
            y + dy,
            z + dz,
        ]
        .map(|p| p as i16);
        let mut data = vec![ordinal];
        data.extend(self.payload.damage[at + 1].to_le_bytes());
        if let Some([net, id]) = target {
            data.extend(id.to_le_bytes());
            data.extend(net.to_le_bytes());
        }
        Child {
            definition: self.weapons[usize::from(laser)].clone(),
            data,
            target,
            p: Header {
                owner: self.owner,
                identity: [u16::MAX, 0],
                index,
                position,
                direction: self.payload.right.into(),
                parameter: self.payload.damage[at],
                data: [],
            },
        }
    }
    /// 66A440 仅对当前同源且存活的标记逐个展开，66B2D2 每六轮重建一次。
    fn fire(&mut self, o: &PassiveObject, laser: bool, n: usize) {
        if !o.native_controls() {
            return;
        }
        if n % 6 == 0 {
            self.targets.clear();
            for t in o.scene.iter().filter(|c| c.alive) {
                self.targets.extend(
                    self.marks
                        .iter()
                        .copied()
                        .filter(|&id| Some(id) == t.network),
                );
            }
        }
        for lane in 0..2 {
            let target = if laser && !self.targets.is_empty() {
                let i = self
                    .targets
                    .iter()
                    .position(|id| {
                        o.scene
                            .iter()
                            .any(|c| c.network == Some(*id) && c.position[1] > GetYPos(o))
                    })
                    .unwrap_or(0);
                Some(self.targets.remove(i))
            } else {
                self.targets.pop()
            };
            self.pending
                .push(self.child(o.position(), laser, n, lane, target));
        }
    }
    /// 668F6E、66C8CB、66CB46、66CD69 分别驱动主体攻击、成对弹体和纯图形通知。
    fn advance(&mut self, o: &mut PassiveObject, res: &Resources, now: i32) -> Result<Option<u8>> {
        let v = res.body.as_ref().unwrap();
        let age = now.wrapping_sub(o.last_class_reset);
        let mut frame = visual::Frame {
            age,
            ..Default::default()
        };
        match o.received_state {
            Some(G0_APPEAR) => {
                v.update(o, now, frame, &mut self.visual)?;
                return Ok(v.appeared(o, now).then_some(G0_FIRE));
            }
            Some(G0_FIRE) => {
                frame.fire = Some(age);
                if self.gatling.isOnEvent(age) {
                    let n = self.gatling.count() - 1;
                    if n == 0 {
                        res.main(o, 0, now)?;
                    }
                    if self.gatling.count() < self.gatling.getEventMaxCount() {
                        o.history.reset_for_attack();
                        o.attack_enabled = true;
                        frame.gatling = Some(n as usize);
                    } else {
                        o.attack_enabled = false;
                        o.animation = None;
                        o.motion_path = None;
                        o.motion.position = o.motion.spawn.position;
                    }
                }
                if o.attack_enabled && self.shake.isOnEvent(age) {
                    o.motion.position[0] =
                        o.motion.spawn.position[0] + (visual::random(o, now, 3) - 1) as f32;
                    o.motion.position[2] =
                        o.motion.spawn.position[2] + visual::random(o, now, 2) as f32;
                }
                if self.missile.isOnEvent(age) {
                    let n = (self.missile.count() - 1) as usize;
                    frame.missile = Some(n);
                    self.fire(o, false, n);
                }
                if self.missile.count() == self.missile.getEventMaxCount() && self.laser.isOnEvent(age) {
                    let n = (self.laser.count() - 1) as usize;
                    frame.laser = Some(n);
                    self.fire(o, true, n);
                }
                v.update(o, now, frame, &mut self.visual)?;
                return Ok((age >= 7200).then_some(G0_END));
            }
            Some(G0_END) => {
                o.motion.position[2] = o.motion.spawn.position[2]
                    + interpolate_curve(0., 600., age, 1000, false) as f32;
                if age >= 1000 && o.native_controls() {
                    o.destroy()?;
                }
            }
            _ => {}
        }
        Ok(None)
    }
}
impl PassiveObject {
    /// 物件正在逐一更新时只交换本帧待发列表，迭代完再插入，避免重复扫描同屏所有实例。
    pub(super) fn collect_g0_children(&mut self, children: &mut Vec<Child>) {
        if let Some(Instance::Body(m)) = self.additional.g0.as_deref_mut() {
            children.append(&mut m.pending);
        }
    }
    /// 669A85、66A97C 的 05 正文宽度不同。校验在通用状态 1 和空参分派之前进行。
    pub(crate) fn accepts_g0_state(&self, state: u8, args: &[i32]) -> Option<bool> {
        let g = self.additional.g0.as_deref()?;
        Some(match (g, self.received_state, state, args) {
            (Instance::Body(_), Some(G0_APPEAR), G0_FIRE, []) | (Instance::Body(_), Some(G0_FIRE), G0_END, []) => true,
            (Instance::Projectile(_), Some(SHOT_FLYING), SHOT_EXPLODE, [0 | 1]) => self.definition.index == u32::from(MISSILE),
            (Instance::Projectile(_), Some(SHOT_FLYING), SHOT_EXPLODE, []) => self.definition.index == u32::from(LASER),
            _ => false,
        })
    }
    /// 05 只有物件控制席提交。直击后发送的状态 3 必须排在该目标的 13 之后。
    fn g0_request(&mut self, state: u8, arguments: Vec<i32>, now: i32) -> Result<()> {
        if !self.native_controls() {
            return Ok(());
        }
        self.g0_state(state, &arguments, now)?;
        if let Some([network_id, object_id]) = self.peer_id {
            self.messages.push(
                ObjectMessage::State(SetStatePacket {
                    network_id,
                    object_id,
                    state,
                    arguments,
                })
                .message()?,
            );
        }
        Ok(())
    }
    /// 原生动作切换独立于 ACT。无对应状态或重复状态不重启计时、判伤与爆炸。
    pub(super) fn g0_state(&mut self, state: u8, args: &[i32], now: i32) -> Result<()> {
        let d = self.definition.clone();
        let factory::Class::CNG0(res) = &d.class else {
            anyhow::bail!("invalid G0 class")
        };
        let mut g = self.additional.g0.take().context("missing G0 state")?;
        let result = (|| -> Result<()> {
            match (&mut *g, self.received_state, state, args) {
                (Instance::Body(m), Some(G0_APPEAR), G0_FIRE, []) => {
                    res.body.as_ref().unwrap().update(
                        self,
                        now,
                        visual::Frame {
                            age: now.wrapping_sub(self.last_class_reset),
                            fire: Some(0),
                            ..Default::default()
                        },
                        &mut m.visual,
                    )?;
                    // 66C8CB 的最后一次检查关闭攻击，只有创建参数中的 rounds 轮可结算。
                    self.begin_contact_series(usize::from(m.payload.rounds));
                    m.gatling.resetInstant(500);
                    m.shake.resetInstant(500);
                    m.missile.resetInstant(1000);
                    m.laser.resetInstant(5000);
                }
                (Instance::Body(m), Some(G0_FIRE), G0_END, []) => {
                    self.notified_contacts = None;
                    self.attack_enabled = false;
                    res.body.as_ref().unwrap().update(
                        self,
                        now,
                        visual::Frame {
                            leaving: true,
                            ..Default::default()
                        },
                        &mut m.visual,
                    )?;
                }
                (Instance::Projectile(f), Some(SHOT_FLYING), SHOT_EXPLODE, _) => f.explode(self, res, args, now)?,
                _ => anyhow::bail!("invalid G0 transition"),
            }
            self.received_state = Some(state);
            self.last_class_reset = now;
            Ok(())
        })();
        self.additional.g0 = Some(g);
        result
    }
    /// 4AAE90 推进共用动画之后，由类自己的状态时钟决定下一步。
    pub(super) fn advance_g0(&mut self, now: i32) -> Result<()> {
        if self.hit_pause.is_some() || self.awaiting_removal {
            return Ok(());
        }
        let d = self.definition.clone();
        let factory::Class::CNG0(res) = &d.class else {
            anyhow::bail!("missing G0 class")
        };
        let mut g = self.additional.g0.take().unwrap();
        let result = match &mut *g {
            Instance::Body(m) => m.advance(self, res, now),
            Instance::Projectile(f) => f.advance(self, now),
        };
        self.additional.g0 = Some(g);
        if let Some(state) = result? {
            self.g0_request(state, self.impact_args(), now)?;
        }
        Ok(())
    }
    /// 66A97C 只有导弹的 05 附加一项地爆判定，激光和母机均不带参数。
    fn impact_args(&self) -> Vec<i32> {
        if self.definition.index == u32::from(MISSILE) {
            vec![i32::from(GetZPos(self) <= 40)]
        } else {
            vec![]
        }
    }
    /// 直击已由公共命中分发取走，不论 STUCK 与否都进入爆炸段。
    pub(super) fn finish_g0_contact(&mut self) -> Result<()> {
        self.g0_request(SHOT_EXPLODE, self.impact_args(), self.last)
    }
    /// 66C0F0 爆炸前才卸下该受体的原锁定标记。
    pub(crate) fn g0_laser_hit(&self) -> Option<Identity> {
        if self.definition.index != u32::from(LASER) || self.received_state != Some(SHOT_EXPLODE) {
            return None;
        }
        let Instance::Projectile(f) = self.additional.g0.as_deref()? else {
            return None;
        };
        f.target
    }
    /// 669190 只采样飞行段，爆炸后不继续绘制最后一条尾迹。
    fn laser_tail(&self) -> Option<(&laser::Laser, &laser::Tail)> {
        if self.received_state != Some(SHOT_FLYING) {
            return None;
        }
        let factory::Class::CNG0(res) = &self.definition.class else {
            return None;
        };
        let Instance::Projectile(f) = self.additional.g0.as_deref()? else {
            return None;
        };
        Some((res.laser.as_ref()?, &f.tail))
    }
}
