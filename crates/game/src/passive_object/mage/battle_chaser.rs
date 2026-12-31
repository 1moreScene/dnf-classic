//! 68ADE0 CNChaser、5FBA9B CNChasersExplosion。控制席与观察席消费同一组 05 状态和 15h 创建字节。
use crate::global::animation::IsEnd;
use crate::jobs::constants::mage as skill_id;
use crate::global::attack::{
    AddHitObject, SetCurrentAttackPower, SetCurrentAttacknBackForce, SetCurrentAttacknUpForce,
};
use crate::global::motion::{GetAccel, GetUniformVelocity};
use crate::global::object::GetDirection;
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use super::*;
use crate::{
    character::movement::MovementDirection,
    numeric::truncate_i32,
    particle_scene::{GraphicSource, MotionEmitter},
    random::interpolate_range,
};

pub(in crate::passive_object) struct ChaserDefinition {
    motions: Vec<AttachedClip>,
    start: EffectClip,
    target: EffectClip,
    hits: Vec<Arc<GraphicSource>>,
    bellatrix_size: f32,
    orbit: [i32; 4],
    center: [i32; 2],
}

pub(crate) struct CNChaser {
    pub(crate) phase: u8,
    pub(crate) group: usize,
    pub(crate) boosted: bool,
    pub(crate) ordinal: i32,
    pub(crate) bellatrix: bool,
    pub(crate) scale: f32,
    pub(crate) bomb: bool,
    pub(crate) buff: bool,
    pub(crate) consumed: bool,
    pub(crate) owner: [i32; 3],
    pub(crate) right: bool,
    target: Option<Identity>,
    unpublished: Vec<(u8, Vec<i32>)>,
    origin: [i32; 3],
    start: i32,
    previous: i32,
    expire: i32,
    args: [i32; 4],
    appeared: bool,
    sounded: bool,
    launched: bool,
    velocity_at: i32,
    base: [f32; 3],
    velocity: [f32; 3],
}

impl CNChaser {
    // 68BBB0 物件状态字节，角色发起、05h 接收与物件逐帧处理共用。
    /// 待机，随角色移动。
    pub(crate) const READY: u8 = crate::passive_object::state::FIRST_CUSTOM;
    /// 发射并跟踪目标。
    pub(crate) const FLYING: u8 = 3;
    /// 命中目标，等待爆炸结算。
    pub(crate) const HIT: u8 = 4;
    /// 消失。
    pub(crate) const DISAPPEARING: u8 = 5;
    /// 炫纹强压展开。
    pub(crate) const PRESS_SPREAD: u8 = 6;
    /// 炫纹强压汇入。
    pub(crate) const PRESS_GATHER: u8 = 7;
    /// 变身时展开。
    pub(crate) const BELLATRIX_SPREAD: u8 = 8;
    /// 变身时汇入。
    pub(crate) const BELLATRIX_GATHER: u8 = 9;

    /// 仅待机炫纹参与角色可用性和发射队列。
    pub(crate) fn is_ready(&self) -> bool {
        self.phase == Self::READY
    }

    /// DDBCFC 与 DDBF74 两表用同一元素下标，无属性排在最后。
    pub(crate) const INDICES: [u32; 5] = [23003, 23004, 23005, 23006, 23002];
    /// DDBF74 与火、水、暗、光、无的顺序对应。
    pub(crate) const SKILLS: [i32; 5] = [
        skill_id::CHASER_FIRE, skill_id::CHASER_WATER, skill_id::CHASER_DARK,
        skill_id::CHASER_LIGHT, skill_id::CHASER_DEFAULT,
    ];
    /// 68A340 的相对坐标，方向只改变横向分量。
    fn rest(&self) -> [i32; 3] {
        let n = self.ordinal;
        let (sin, cos) = Self::angle(n * 110);
        let (x, z, radius) = if self.bellatrix {
            (-50 - 16 * n, 80, 25.)
        } else {
            (-30 - 8 * n, 60, 20.)
        };
        self.relative([
            x,
            truncate_i32(cos * 29. * radius * f64::from(0.01f32)),
            z + truncate_i32(sin * radius),
        ])
    }
    /// BD2FA4 写入单精度三角表，BD2E60 与 BD2E80 均先按 360 取正余数。
    pub(crate) fn angle(degrees: i32) -> (f64, f64) {
        (crate::global::math::SinTable(degrees), crate::global::math::CosTable(degrees))
    }
    /// 4FA8F0 按角色朝向把相对偏移转为实际坐标。
    fn relative(&self, [x, y, z]: [i32; 3]) -> [i32; 3] {
        [
            self.owner[0] + if self.right { x } else { -x },
            self.owner[1] + y,
            self.owner[2] + z,
        ]
    }
    /// 68A440 → 4A2510 的两个独立半周期，按原单次取整后叠加。
    pub(crate) fn bob(elapsed: i32) -> Result<[i32; 3]> {
        let mut delta = [0; 3];
        for (axis, half, range) in [(0, 400, 3.), (2, 70, 5.)] {
            let t = crate::animation::triangle_phase(elapsed.max(0) as u64, half)?;
            delta[axis] = GetUniformVelocity(-range, range, t as i32, half as i32);
        }
        Ok(delta)
    }
    /// 68A5E0 每百毫秒修正各轴速度，68A440 小幅摆动加在跟随目标上。
    fn follow(&mut self, now: i32, delta: i32) -> Result<[f32; 3]> {
        for i in 0..3 {
            self.base[i] += self.velocity[i] * delta as f32 * 0.001;
        }
        if now.wrapping_sub(self.velocity_at) >= 100 {
            self.velocity_at = now;
            let target = self.rest();
            let delta = Self::bob(now.wrapping_sub(self.start))?;
            for i in 0..3 {
                let d = target[i] + delta[i] - self.base[i] as i32;
                self.velocity[i] = d.signum() as f32
                    * interpolate_range(0., [600., 400., 200.][i], d.abs(), [100, 50, 25][i])
                        as f32;
            }
        }
        Ok(self.base)
    }
    /// 68BAEA 的 1Ah 技能效果字节。伤害和大小取本实例已安装的数值。
    pub(crate) fn press_data(&self, damage: i32) -> [u8; 10] {
        let mut data = [0; 10];
        data[..4].copy_from_slice(&self.scale.to_le_bytes());
        data[4..8].copy_from_slice(&damage.to_le_bytes());
        data[8] = self.args[2] as u8;
        data[9] = self.group as u8;
        data
    }
}
impl ChaserDefinition {
    /// 68B3C0 按元素取特效和原始 PTL 组，暗及变身的四个附层来自 OBJ 后四个 ETC 槽。
    pub(in crate::passive_object) fn load(
        a: &Archive,
        owner: &str,
        names: &[String],
        index: u32,
    ) -> Result<Arc<Self>> {
        ensure!(matches!(names.len(), 4 | 8), "invalid CNChaser motions");
        let group = CNChaser::INDICES
            .iter()
            .position(|v| *v == index)
            .unwrap_or(4);
        let name = ["fire", "water", "dark", "light", "default"][group];
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/mage.sd")?)?;
        Ok(Arc::new(Self {
            motions: names
                .iter()
                .map(|p| AttachedClip::load(a, owner, p, 0, 1))
                .collect::<Result<_>>()?,
            start: EffectClip::load(a, "character/mage/effect/animation/chaser/startattack.ani")?,
            target: EffectClip::load(a, "character/mage/effect/animation/chaser/target.ani")?,
            hits: (1..=[5, 4, 3, 2, 4][group])
                .map(|i| {
                    crate::global::particle::CreateParticleCreater(
                        a,
                        &format!("character/mage/effect/particle/chaser{name}{i}.ptl"),
                    )
                })
                .collect::<Result<_>>()?,
            bellatrix_size: sd.floats["btx chaser size"],
            orbit: [
                "btx chaser distance",
                "btx chaser height",
                "btx chaser round time",
                "btx chaser gather height",
            ]
            .map(|k| sd.integers[k]),
            center: [sd.integers["ce x center"], sd.integers["ce z center"]],
        }))
    }
}

impl PassiveObject {
    /// 68AEE0 先安装技能列与大小档，68AC50 再乘原 WORD；强压的 DWORD 是浮点倍率。
    pub(in crate::passive_object) fn install_chaser(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        data: &[u8],
    ) -> Result<()> {
        if matches!(self.definition.class, factory::Class::CNChasersExplosion(_)) {
            let scale = f32::from_le_bytes(data.try_into()?);
            ensure!(
                scale.is_finite() && scale > 0.,
                "invalid CNChasersExplosion scale"
            );
            self.attack
                .as_mut()
                .context("missing CNChasersExplosion ATK")?
                .damage = self.level as f32;
            self.mage_chaser_explosion = Some(scale);
            self.class_sound("CHASERP_CRASH");
            return self.scale_motion(scale);
        }
        let factory::Class::CNChaser(d) = &self.definition.class else {
            anyhow::bail!("missing CNChaser definition")
        };
        let d = d.clone();
        let bellatrix = self.definition.index == 23037;
        let group = CNChaser::INDICES
            .iter()
            .position(|v| *v == self.definition.index)
            .unwrap_or(4);
        let skill = if bellatrix {
            83
        } else {
            CNChaser::SKILLS[group]
        };
        let s = GetSkill(&r.skills, skill).context("missing CNChaser skill")?;
        let boosted = data.len() == 3
            && data[2] == 1
            && !bellatrix
            && r.resources.equipment_damage.specific.chaser();
        ensure!(data.len() == 2 || boosted, "invalid chaser skill level");
        let rank = s.level + i32::from(boosted);
        let large = self.level >= 10000;
        let ratio = f32::from(u16::from_le_bytes(data[..2].try_into()?)) * 0.01;
        let scale = ratio
            * if bellatrix {
                d.bellatrix_size
            } else if large {
                1.7
            } else {
                1.
            };
        let life = if bellatrix {
            GetIntData(s, 4, Some(m))
        } else {
            GetLevelData(s, 0, rank, Some(m))
        };
        let a = self.attack.as_mut().context("missing CNChaser ATK")?;
        SetCurrentAttackPower(
            a,
            s.damage_data(if bellatrix { 11 } else { 1 }, rank, true, Some(m)) as f32
                * if large { 2. } else { 1. }
                * ratio,
        );
        let mut lv = |i| GetLevelData(s, i, rank, Some(m));
        match group {
            0 | 2 | 3 => {
                SetCurrentAttacknBackForce(a, lv(2));
                SetCurrentAttacknUpForce(a, lv(3));
            }
            1 => {
                let slow = a
                    .active_status
                    .first_mut()
                    .context("missing water chaser slow")?;
                slow.probability = lv(2) as f32 * 0.1;
                slow.level = lv(3);
                slow.duration = lv(4);
                slow.parameters = vec![lv(5), lv(6)];
            }
            _ => {}
        }
        let now = self.motion.spawn.at;
        let mut c = CNChaser {
            phase: CNChaser::READY,
            group,
            ordinal: self.level % 10000,
            boosted,
            bellatrix,
            scale,
            bomb: false,
            buff: false,
            consumed: false,
            owner: r.position(),
            right: GetDirection(&r.resources) == MovementDirection::Right,
            target: None,
            unpublished: Vec::new(),
            origin: [0; 3],
            start: now,
            previous: now,
            expire: now.wrapping_add(life),
            args: [0; 4],
            appeared: false,
            sounded: false,
            launched: false,
            velocity_at: now,
            base: [0.; 3],
            velocity: [0.; 3],
        };
        c.base = c.rest().map(|v| v as f32);
        self.motion.position = c.base;
        self.mage_chaser = Some(Box::new(c));
        self.received_state = Some(CNChaser::READY);
        self.class_sound(
            [
                "FIRE_CHASER",
                "WATER_CHASER",
                "DARK_CHASER",
                "LIGHT_CHASER",
                "COLORLESS_CHASER",
            ][group],
        );
        self.chaser_motion(&d, None, now)
    }
    /// 68AC00、68BBB0 共用同一个实例的身体、附层和比例，独立图形不接入攻击框。
    fn chaser_motion(&mut self, d: &ChaserDefinition, slot: Option<usize>, now: i32) -> Result<()> {
        let scale = self.mage_chaser.as_ref().unwrap().scale;
        if let Some(i) = slot {
            let clip = &d.motions[i];
            self.install_motion(clip.path.clone(), Some(clip.clip.clone()), now)?;
        }
        self.scale_motion(scale)?;
        if let Some(clip) = d.motions.get(match slot {
            None => 4,
            Some(3) => 8,
            Some(i) => 5 + i,
        }) {
            let mut layer = clip.start(now, 0.)?;
            layer.scale = scale;
            self.attached.push(layer);
        }
        Ok(())
    }
    /// 05 验证实参个数、时间边界和元素状态。网络输入不能直接构造派生伤害。
    pub(crate) fn accepts_chaser_state(&self, state: u8, args: &[i32]) -> bool {
        let Some(c) = self.mage_chaser.as_ref() else {
            return false;
        };
        match (state, args) {
            (CNChaser::READY | CNChaser::DISAPPEARING, []) => !matches!(c.phase, CNChaser::DISAPPEARING),
            (CNChaser::FLYING, [n, u, 400]) => {
                c.is_ready() && [*n, *u].into_iter().all(|i| u16::try_from(i).is_ok())
            }
            (CNChaser::HIT, [0, n, u]) => {
                c.phase == CNChaser::FLYING && c.target.is_some_and(|id| id.map(i32::from) == [*n, *u])
            }
            (CNChaser::PRESS_SPREAD, [ms, x, 1, z]) => {
                c.is_ready() && *ms >= 0 && [*x, *z].into_iter().all(|v| i16::try_from(v).is_ok())
            }
            (CNChaser::PRESS_GATHER, [_, ms, 0 | 1]) => c.phase == CNChaser::PRESS_SPREAD && *ms >= 0,
            (CNChaser::BELLATRIX_SPREAD, [ms, angle]) => c.is_ready() && *ms >= 0 && (0..360).contains(angle),
            (CNChaser::BELLATRIX_GATHER, [hold, end]) => c.phase == CNChaser::BELLATRIX_SPREAD && *hold >= 0 && end >= hold,
            _ => false,
        }
    }
    /// 68BBB0 只在控制席生产 05，重放使用下方相同状态入口。
    pub(crate) fn request_chaser(&mut self, state: u8, args: &[i32], now: i32) -> Result<()> {
        if self.remote {
            return Ok(());
        }
        ensure!(
            self.accepts_chaser_state(state, args),
            "invalid CNChaser transition to {state} with {args:?}"
        );
        if let Some([network_id, object_id]) = self.peer_id {
            self.messages.push(
                dnf_protocol::peer::ObjectMessage::State(SetStatePacket {
                    network_id,
                    object_id,
                    state,
                    arguments: args.to_vec(),
                })
                .message()?,
            );
        } else if self.stationary_creation.is_some() {
            // 7364E7 命中生成的炫纹可在同帧发动。控制者尚未分配网络号，保留 05 直至 15 发布。
            self.mage_chaser.as_mut().unwrap().unpublished.push((state, args.to_vec()));
        }
        self.chaser_state(state, args, now)
    }

    /// 68BBB0 的锁定目标、飞行时间与爆炸均使用当时的实参，后到的状态不能覆盖首条。
    pub(crate) fn publish_chaser_states(&mut self, out: &mut Vec<dnf_protocol::nudp::PeerMessage>) -> Result<()> {
        if let (Some(c), Some([network_id, object_id])) = (&mut self.mage_chaser, self.peer_id) {
            for (state, arguments) in c.unpublished.drain(..) {
                out.push(dnf_protocol::peer::ObjectMessage::State(SetStatePacket {
                    network_id, object_id, state, arguments,
                }).message()?);
            }
        }
        Ok(())
    }
    /// 68BBB0 重置插值起点；变身第二段保留首段角度，强压保留原组别和倍率。
    pub(in crate::passive_object) fn chaser_state(
        &mut self,
        state: u8,
        args: &[i32],
        now: i32,
    ) -> Result<()> {
        ensure!(
            self.accepts_chaser_state(state, args),
            "invalid CNChaser state"
        );
        let factory::Class::CNChaser(d) = &self.definition.class else {
            anyhow::bail!("missing CNChaser definition")
        };
        let d = d.clone();
        let pos = self.position();
        let c = self.mage_chaser.as_mut().unwrap();
        c.phase = state;
        c.start = now;
        c.origin = pos;
        c.sounded = false;
        c.launched = false;
        if state == CNChaser::BELLATRIX_GATHER {
            c.args[2] = c.args[1];
        }
        c.args[..args.len()].copy_from_slice(args);
        self.received_state = Some(state);
        self.pending_contact = false;
        self.native_hits.clear();
        self.single_contact = None;
        self.motion.velocity = [0.; 3];
        match state {
            CNChaser::READY => {
                c.appeared = true;
                c.target = None;
                c.bomb = false;
                c.base = self.motion.position;
                c.velocity_at = now.wrapping_sub(100);
                self.chaser_motion(&d, Some(0), now)?;
            }
            CNChaser::FLYING => {
                let target = [args[0] as u16, args[1] as u16];
                c.target = Some(target);
                let group = c.group;
                self.bind_tracked_receiver(target);
                self.history.reset_for_attack();
                self.chaser_motion(&d, Some(2), now)?;
                self.class_sound(
                    [
                        "LAUNCH_FIRE",
                        "LAUNCH_WATER",
                        "LAUNCH_DARK",
                        "LAUNCH_LIGHT",
                        "LAUNCH_COLORESS",
                    ][group],
                );
            }
            CNChaser::HIT => {
                let group = c.group;
                // 68C045 清历史、68C0A8 只回填直击目标。怪物在 13 已登记，角色直击绕过了普通碰撞历史。
                if let Some(id) = c.target
                    && self
                        .native_targets
                        .iter()
                        .any(|t| t.candidate.key == Key::Character(id))
                {
                    self.history.reset_for_attack();
                    AddHitObject(
                        &mut self.history,
                        crate::combat::hit_history::HitHistory::party_target(id),
                    );
                }
                self.class_sound(
                    [
                        "FIRE_BOMB",
                        "WATER_BOMB",
                        "DARK_BOMB",
                        "LIGHT_BOMB",
                        "COLORLESS_BOMB",
                    ][group],
                );
            }
            CNChaser::DISAPPEARING => self.chaser_motion(&d, Some(1), now)?,
            // 68C156、68C271、68C352、68C43A 在汇聚前都重新安装 ETC[0] 和暗/变身的 ETC[5]。
            CNChaser::PRESS_SPREAD..=CNChaser::BELLATRIX_GATHER => {
                c.appeared = true;
                self.chaser_motion(&d, Some(0), now)?;
            }
            _ => {}
        }
        Ok(())
    }
    /// 68A220 飞行途中失去目标或爆炸耗蓝失败时，仍在有效期内的炫纹返回队列。
    pub(crate) fn return_chaser(&mut self, now: i32) -> Result<()> {
        let live = self
            .mage_chaser
            .as_ref()
            .is_some_and(|c| now.wrapping_sub(c.expire) < 0);
        self.request_chaser(if live { CNChaser::READY } else { CNChaser::DISAPPEARING }, &[], now)
    }
    /// 68B87F 由角色完成 MP 检查后才替换为爆炸。沿用直击历史，主目标不重复命中。
    pub(crate) fn explode_chaser(&mut self, now: i32) -> Result<()> {
        let factory::Class::CNChaser(d) = &self.definition.class else {
            anyhow::bail!("missing CNChaser definition")
        };
        let d = d.clone();
        let c = self.mage_chaser.as_mut().unwrap();
        c.bomb = true;
        let scale = c.scale;
        self.chaser_motion(&d, Some(3), now)?;
        let position = self.position();
        for hit in &d.hits {
            crate::global::particle::AddParticleObject(MotionEmitter::new(hit, position, scale, now), &mut self.motion_emitters);
        }
        Ok(())
    }
    /// 13 必须匹配当前锁定身份。爆炸使用普通 ANI 接触，排除直击目标。
    pub(in crate::passive_object) fn chaser_accepts_contact(&self, target: Key) -> bool {
        self.mage_chaser.as_ref().is_none_or(|c| {
            c.phase == CNChaser::FLYING
                && self
                    .native_targets
                    .iter()
                    .any(|t| t.candidate.key == target && t.candidate.network == c.target)
        })
    }
    /// 68B270 在 STUCK 判断前登记增益，只有控制席请求爆炸和销毁。
    pub(in crate::passive_object) fn finish_chaser_contact(&mut self, stuck: bool) -> Result<bool> {
        let Some(c) = self.mage_chaser.as_mut() else {
            return Ok(false);
        };
        if c.phase != CNChaser::FLYING {
            return Ok(true);
        }
        self.pending_contact = false;
        c.buff = !c.bellatrix;
        if !self.remote {
            let [n, id] = c.target.context("missing CNChaser target")?;
            if stuck {
                self.destroy()?;
            } else {
                self.request_chaser(CNChaser::HIT, &[0, n.into(), id.into()], self.last)?;
            }
        }
        Ok(true)
    }
}

impl PassiveObject {
    /// 68B610 由物件时钟推进，跟随粒子与动画，命中只走控制席的 4FAF50。
    pub(in crate::passive_object) fn advance_chaser(
        &mut self,
        now: i32,
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        if !self.class_updates || self.dead || self.pending_contact {
            return Ok(());
        }
        if let Some(scale) = self.mage_chaser_explosion.take()
            && let factory::Class::CNChasersExplosion(clip) = &self.definition.class
        {
            let mut fx = clip.CreateDrawOnlyObject(now, self.position(), self.motion.right)?;
            fx.scale = scale;
            effects.push(fx);
        }
        let factory::Class::CNChaser(d) = &self.definition.class else {
            return Ok(());
        };
        let d = d.clone();
        let Some(c) = self.mage_chaser.as_mut() else {
            return Ok(());
        };
        let elapsed = now.wrapping_sub(c.start).max(0);
        let dt = now.wrapping_sub(c.previous).max(0);
        c.previous = now;
        let ended = self.animation.as_ref().is_some_and(|a| IsEnd(a));
        let curve = |from: [i32; 3], to: [i32; 3], t: i32, max: i32, slow: bool| {
            std::array::from_fn(|i| {
                GetAccel(from[i] as f32,
                    to[i] as f32,
                    t,
                    max,
                    slow) as f32
            })
        };
        match c.phase {
            CNChaser::READY => {
                self.motion.position = c.follow(now, dt)?;
                if !self.remote && now.wrapping_sub(c.expire) >= 0 {
                    self.request_chaser(CNChaser::DISAPPEARING, &[], now)?;
                } else if ended && !c.appeared {
                    c.appeared = true;
                    self.chaser_motion(&d, Some(0), now)?;
                }
            }
            CNChaser::FLYING => {
                let target = self
                    .native_targets
                    .iter()
                    .find(|t| t.candidate.network == c.target && t.candidate.alive)
                    .copied();
                let Some(t) = target else {
                    if !self.remote {
                        self.return_chaser(now)?;
                    }
                    return Ok(());
                };
                let [x, y, z] = t.candidate.position;
                let goal = [x, y, z + t.height / 2];
                if !self.remote
                    && crate::global::motion::GetDistanceObject(
                        self.motion.position.map(|v| v as i32),
                        goal, false,
                    ) > 480
                {
                    self.return_chaser(now)?;
                    return Ok(());
                }
                if !c.launched {
                    c.launched = true;
                    effects.push(d.start.CreateDrawOnlyObject(c.start, c.origin, true)?);
                    let mut mark = d.target.CreateDrawOnlyObject(c.start, goal, true)?;
                    mark.follow_target = c.target;
                    mark.follow_offset = Some([0, 1, t.height / 2]);
                    effects.push(mark);
                }
                let play = elapsed > 100 && !std::mem::replace(&mut c.sounded, true);
                self.motion.position = curve(
                    c.origin,
                    goal,
                    elapsed.saturating_sub(100),
                    c.args[2] - 100,
                    false,
                );
                if !self.remote && elapsed >= c.args[2] {
                    let contact = crate::collision::CollisionBox {
                        origin: self.motion.position,
                        size: [0.; 3],
                    };
                    // 4FAF50 对角色指定单次接触，交决斗场或 APC 控制席。怪物仍走活动表原生接触。
                    if let Key::Character(id) = t.candidate.key {
                        self.bind_single_contact(id, contact, [1, 1]);
                    } else {
                        self.native_hits.push(NativeHit {
                            target: t.candidate.key,
                            contact,
                            flags: [1, 1],
                        });
                        self.pending_contact = true;
                    }
                }
                if play {
                    self.class_sound("CHASER_LAUNCH");
                }
            }
            CNChaser::HIT | CNChaser::DISAPPEARING => {
                if ended && (c.bomb || c.phase == CNChaser::DISAPPEARING) && !self.remote {
                    self.destroy()?;
                }
            }
            CNChaser::PRESS_SPREAD => {
                let [ms, x, y, z] = c.args;
                self.motion.position = curve(c.origin, c.relative([x, y, z]), elapsed, ms, false);
            }
            CNChaser::PRESS_GATHER => {
                let [delay, ms, _, _] = c.args;
                if elapsed >= delay {
                    let goal = c.relative([d.center[0], 1, d.center[1]]);
                    self.motion.position =
                        curve(c.origin, goal, elapsed.saturating_sub(delay), ms, false);
                    if !std::mem::replace(&mut c.sounded, true) {
                        self.class_sound("CHASERP_IN");
                    }
                }
            }
            CNChaser::BELLATRIX_SPREAD | CNChaser::BELLATRIX_GATHER => {
                let [distance, height, period, gather] = d.orbit;
                let [first, end, angle, _] = c.args;
                let (angle, radius, z) = if c.phase == CNChaser::BELLATRIX_SPREAD {
                    (end, distance, height)
                } else {
                    let t = elapsed.saturating_sub(first);
                    (
                        angle.wrapping_add(elapsed.wrapping_mul(360) / period),
                        GetUniformVelocity(distance as f32, 0., t, end - first),
                        GetUniformVelocity(height as f32, gather as f32, t, end - first),
                    )
                };
                let (sn, cs) = CNChaser::angle(angle);
                let x = cs * f64::from(radius);
                let y = sn * f64::from(radius) * 29. * f64::from(0.01f32);
                self.motion.position = if c.phase == CNChaser::BELLATRIX_SPREAD {
                    curve(
                        c.origin,
                        c.relative([truncate_i32(x), truncate_i32(y), z]),
                        elapsed,
                        first,
                        false,
                    )
                } else {
                    let [ox, oy, oz] = c.owner;
                    [
                        truncate_i32(f64::from(ox) + if c.right { x } else { -x }),
                        if radius == 0 {
                            oy - 1
                        } else {
                            truncate_i32(f64::from(oy) + y)
                        },
                        oz + z,
                    ]
                    .map(|v| v as f32)
                };
            }
            _ => {}
        }
        Ok(())
    }
    /// 68BAEA 等到强压延迟与汇入时间均到期才向施法者提交一次数据。
    pub(crate) fn chaser_pressed(&self, now: i32) -> Option<[u8; 10]> {
        let c = self.mage_chaser.as_ref()?;
        if c.phase != CNChaser::PRESS_GATHER
            || c.consumed
            || now.wrapping_sub(c.start) < c.args[0].saturating_add(c.args[1])
        {
            return None;
        }
        Some(c.press_data(self.attack.as_ref()?.damage as i32))
    }
}
