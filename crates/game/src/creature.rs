//! 52E4E0 与 5332D0 的跟随，以及 532EA0、534180 的两段蓄积。城镇和副本共用位移。
pub mod attack;
pub mod fetch;
use crate::{
    global::motion::{GetDistancePos, GetUniformVelocity},
    inventory::ArtifactBonuses,
    numeric::truncate_i32,
    physics::{MotionAxis, round_coordinate},
    random::interpolate_range,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{Archive, equipment::CreatureSkillInfo, parameter::CreatureCommonDocument};

/// 534F30→533120。等级在各自上限处截断，差值乘积做有符号整数除法。
pub fn skill_value(
    info: &CreatureSkillInfo,
    tier: usize,
    index: usize,
    pet: i32,
    owner: i32,
) -> Option<i32> {
    let [a, b] = *info.levels.get(tier)?.get(index)?;
    let total = info.maximum + info.parent_maximum;
    let level = pet.min(info.maximum) + owner.min(info.parent_maximum);
    Some(a + (b - a).wrapping_mul(level).checked_div(total)?)
}

/// 535080 → 5331B0 计算小数秒，乘 D1CAE8 再截断，避免先截成整数秒。
pub fn skill_seconds_ms(
    info: &CreatureSkillInfo,
    tier: usize,
    index: usize,
    pet: i32,
    owner: i32,
) -> Option<i32> {
    let [a, b] = *info.levels.get(tier)?.get(index)?;
    let total = info.maximum + info.parent_maximum;
    if total <= 0 {
        return None;
    }
    let level = pet.min(info.maximum) + owner.min(info.parent_maximum);
    let seconds = a as f64 + f64::from((b - a) * level) / f64::from(total);
    Some(truncate_i32(seconds * 1000.))
}

/// 5351D0→534E80。消耗只在尝试施放或打开说明时读取，使用同一份 CreatureCommon。
pub fn skill_mp(
    archive: &Archive,
    info: &CreatureSkillInfo,
    tier: usize,
    pet: i32,
    owner: i32,
    bonuses: &ArtifactBonuses,
) -> Result<i32> {
    let mana = *info.mp.get(tier).context("invalid CRE skill")?;
    let common =
        CreatureCommonDocument::parse(&archive.read("creature/common/creaturecommon.cre")?)?;
    let fields = &common
        .declarations
        .iter()
        .rev()
        .find(|d| d.tag == "[mana]")
        .context("missing CRE [mana]")?
        .values;
    ensure!(fields.len() == 3, "invalid CRE [mana]");
    let divisor = fields[2].integer()?;
    ensure!(divisor != 0, "zero CRE [mana] divisor");
    let scaled = fields[0].integer()? + fields[1].integer()? * (owner.min(50) + pet);
    let rate = (f64::from(scaled) / f64::from(divisor) * 0.01) as f32;
    Ok(truncate_i32(
        f64::from(rate) * (1. + f64::from(bonuses.skill_consume_mp_rate) * 0.01) * f64::from(mana),
    ))
}

/// 532EA0→5378F0。饲料在两段共用，宠物装备分别加成。第二项为额外蓄积时间。
pub fn recovery(info: &CreatureSkillInfo, feed: i32, bonuses: &ArtifactBonuses) -> [i32; 2] {
    let base = f64::from(1.0f32 + feed as f32 * 0.01f32);
    let rates = [
        bonuses.skill_charge_time_rate,
        bonuses.skill_over_charge_time_rate,
    ];
    std::array::from_fn(|i| {
        truncate_i32(f64::from(info.recovery[i]) * (base + f64::from(rates[i]) * 0.01))
    })
}

/// 534180、537A50。普通满后继续累积终结技，被动或等级不足时仍可选择普通技能。
pub fn ready(info: &CreatureSkillInfo, level: i32, elapsed: i32, times: [i32; 2]) -> Option<usize> {
    if elapsed < times[0] {
        return None;
    }
    let over =
        level >= info.learn && !info.passive[1] && elapsed >= times[0].saturating_add(times[1]);
    let tier = usize::from(over);
    (!info.passive[tier] && !info.motions[3 + tier].is_empty()).then_some(tier)
}

pub struct Follow {
    axes: [MotionAxis; 3],
    pub right: bool,
    previous: i32,
    sampled: i32,
    pub motion: usize,
}

impl Follow {
    /// 533510。从主人的平面坐标出生，浮空高度来自 CRE。
    pub fn new(mut owner: [i32; 3], right: bool, height: i32, now: i32) -> Self {
        owner[2] = height;
        Self {
            axes: owner.map(|p| MotionAxis {
                position: p as f32,
                velocity: 0.,
                acceleration: 0,
                acceleration_remaining_ms: 0,
            }),
            right,
            previous: now,
            sampled: now,
            motion: 0,
        }
    }
    /// 返回物理对象的整数世界坐标供深度排序和动画投影使用。
    pub fn position(&self) -> [i32; 3] {
        self.axes.map(|a| round_coordinate(a.position))
    }

    /// 52E57B、533354。动作期间不改朝向；回到待机后重新取样目标。
    pub fn advance(
        &mut self,
        owner: [i32; 3],
        right: bool,
        info: &CreatureSkillInfo,
        now: i32,
        casting: bool,
    ) -> Result<()> {
        let elapsed = now - self.previous;
        ensure!(elapsed >= 0, "creature clock reversed");
        self.previous = now;
        if casting {
            for axis in &mut self.axes {
                axis.velocity = 0.;
            }
            self.motion = 0;
            return Ok(());
        }
        for axis in &mut self.axes {
            axis.advance(elapsed, None)?;
        }
        if now - self.sampled < 200 {
            return Ok(());
        }
        self.sampled = now;
        let target = [
            GetDistancePos(owner[0], right, -50),
            owner[1],
            info.floating_height,
        ];
        let ground = info.floating_height == 0;
        let speed = self.chase(target, ground);
        self.right = if info.direction_correct && self.axes[0].velocity != 0. {
            self.axes[0].velocity > 0.
        } else {
            right
        };
        self.motion = if !ground || speed == 0. {
            0
        } else if speed > 100. {
            2
        } else {
            1
        };
        Ok(())
    }

    /// 532C30。待机跟随和六向箭羽都按各轴到目标的距离取下一轮速度。
    fn chase(&mut self, target: [i32; 3], ground: bool) -> f32 {
        self.chase_with_limits(target, ground, [600., 400., 200.])
    }

    /// 532C50..532C91。普通跟随和拾取使用同一距离曲线，调用者指定三个速度上限。
    fn chase_with_limits(&mut self, target: [i32; 3], ground: bool, limits: [f32; 3]) -> f32 {
        let here = self.position();
        let mut speed = 0f32;
        for (i, axis) in self.axes.iter_mut().enumerate() {
            let delta = target[i] - here[i];
            // D2D538、D2D974 的各轴追踪距离和速度上限。
            let v =
                interpolate_range(0., limits[i], delta.abs(), [200, 100, 50][i]) as f32;
            axis.velocity = if ground && v <= 15. {
                0.
            } else {
                v.copysign(delta as f32)
            };
            speed = speed.max(axis.velocity.abs());
        }
        speed
    }

    /// 88A91D..88A9A2 保存施放瞬间的主人前方目标。88A66B 每隔 200ms 更新一次速度。
    pub fn start_wave(&mut self, info: &CreatureSkillInfo, owner: [i32; 3], now: i32) -> [i32; 3] {
        let distance = info.integers[4];
        let target = [
            GetDistancePos(owner[0], self.right, distance),
            owner[1],
            info.floating_height,
        ];
        self.axes[0].velocity = if self.right { distance } else { -distance } as f32;
        self.axes[1].velocity = 0.;
        self.axes[2].velocity = 0.;
        self.previous = now;
        self.sampled = now;
        target
    }

    /// 六向箭羽用固定目标，期间主人继续移动不改变施放目标。
    pub fn advance_wave(&mut self, target: [i32; 3], now: i32) -> Result<()> {
        let elapsed = now - self.previous;
        for a in &mut self.axes {
            a.advance(elapsed, None)?;
        }
        self.previous = now;
        if now - self.sampled >= 200 {
            self.chase(target, false);
            self.sampled = now;
        }
        Ok(())
    }
}

/// 892ECD、8931BC。只在原版变身工厂注册的种类上按队伍宠物数选择对应怪物。
pub struct Transformation {
    pub monster: u32,
    pub duration: i32,
    started: i32,
    created: bool,
}
impl Transformation {
    /// 8935F0。[int data] 末项是持续时间，此前各项是不同队伍规模对应的 MOB。
    pub fn start(species: u32, info: &CreatureSkillInfo, count: usize, now: i32) -> Option<Self> {
        if !matches!(species, 25..=29 | 33 | 34) {
            return None;
        }
        let (&duration, monsters) = info.integers.split_last()?;
        let slot = count.clamp(1, 4).min(monsters.len()).checked_sub(1)?;
        Some(Self {
            monster: monsters[slot].try_into().ok()?,
            duration,
            started: now,
            created: false,
        })
    }

    /// 893192。变身结束两秒后开始显现；返回当前透明度和本帧是否应创建怪物。
    pub fn advance(&mut self, now: i32) -> (u8, bool) {
        let age = now - self.started;
        let fade = age - self.duration - 2000;
        let alpha = if fade >= 0 {
            GetUniformVelocity(0., 255., fade, 1000)
        } else {
            GetUniformVelocity(255., 0., age, 1000)
        };
        let spawn = !self.created && alpha < 172;
        self.created |= spawn;
        (alpha as u8, spawn)
    }

    /// 完成显现后允许下次变身。
    pub fn ended(&self, now: i32) -> bool {
        now - self.started >= self.duration + 3000
    }
}

#[cfg(test)]
#[path = "creature_test.rs"]
mod tests;

/// 4FD6C3..4FD7B3。宠物和角色等级各占一个字节，弹体销毁后生成的攻击继续沿用宠物的能力。
#[derive(Clone, Copy, Debug)]
pub struct Attack {
    pub level: i8,
    pub owner_level: i8,
    pub bonuses: ArtifactBonuses,
}

impl Attack {
    /// +18F 是主人等级，+190 是宠物等级。937390 对 21h 的物件检查 +18D、+18E 两个标志。
    pub(crate) fn apply(self, input: &mut crate::combat::damage::DamageCalculationInput) {
        let extra = match crate::global::attack::GetAttackType(&input.attack) {
            0 => self.bonuses.physical_attack,
            1 => self.bonuses.magical_attack,
            _ => 0,
        };
        input.event.independent = crate::combat::damage::IndependentDamageSource {
            parent_present: true,
            independent_source: true,
            source_level: self.owner_level,
            parent_level: self.level,
            additional_power: f64::from(extra),
            multiplier: 1.,
        };
        let flags = input.attacker.object_flags;
        input.attacker = crate::combat::damage::AttackerDamageProperties::base(
            0x81, self.level, [0; 2], [0.; 2],
        );
        input.attacker.object_flags = flags;
        input.attacker.critical_hit = [
            self.bonuses.physical_critical_hit,
            self.bonuses.magical_critical_hit,
        ];
    }
}

/// 888540、88D030、8851F0 在普通动作主动画第 3 帧各发一次。角度只改本次 PTL 副本。
pub struct Volley {
    index: u32,
    paths: Vec<std::sync::Arc<dnf_pvf::particle::ParticleDocument>>,
    offsets: Vec<[i32; 3]>,
    levels: Vec<i32>,
    frame: Option<usize>,
    delay: i32,
    start: i32,
    source: Attack,
    pub sound: &'static str,
    status: Option<crate::attack::AttackActiveStatus>,
}
impl Volley {
    /// 4F9180 在 CRE 自身目录解析 PTL。+7D8 的 int data[0] 是相对 Z，生成等级为零。
    pub fn load(
        archive: &Archive,
        info: &CreatureSkillInfo,
        species: u32,
        tier: usize,
        source: Attack,
        right: bool,
        now: i32,
    ) -> Result<Option<Self>> {
        let mut levels = Vec::new();
        let mut offsets = Vec::new();
        let (index, path, sound, angles, frame, delay): (_, _, _, &[i32], _, _) =
            match (species, tier) {
                // 88A539..88A627，第四个及第六个数据分别控制移动和发射时刻。第七个缺省值在 88A390 为零。
                (1, 1) => {
                    let start = info.integers.get(6).copied().unwrap_or_default() * 10;
                    levels.extend(start..start + 6);
                    let angles: &[i32] = if right {
                        &[120, 180, 240, 60, 0, 300]
                    } else {
                        &[60, 0, 300, 120, 180, 240]
                    };
                    (
                        60001,
                        "Particle/FeatherWave.ptl",
                        "WING_RIFFLE_01",
                        angles,
                        None,
                        info.integers[5],
                    )
                }
                // 88B00C..88B0F6 在第五帧交替选择 X、Y 并按下标所在半圈换号。
                (11, 0) => {
                    offsets.extend([[53, 0, 0], [0, 30, 0], [-53, 0, 0], [0, -30, 0]]);
                    (
                        60010,
                        "Particle/Ball.ptl",
                        "",
                        &[0, 90, 180, 270],
                        Some(5),
                        0,
                    )
                }
                (15, 0) => (
                    60003,
                    "Particle/Stone.ptl",
                    "THROW_STONE",
                    &[20, 340],
                    Some(3),
                    0,
                ),
                (16, 0) => (60004, "Particle/Bomb.ptl", "QUICK_TURN", &[], Some(3), 0),
                (17, 0) => (60006, "Particle/Bomb.ptl", "THROW_BOMB", &[], Some(3), 0),
                _ => return Ok(None),
            };
        let path = dnf_pvf::passive_object::relative(&info.path, path)?;
        let doc = crate::passive_object::moving::load_motion(archive, &path)?;
        let paths = if angles.is_empty() {
            vec![doc]
        } else {
            angles
                .iter()
                .map(|&angle| {
                    let mut particle = (*doc).clone();
                    particle.rotation[0] = angle;
                    std::sync::Arc::new(particle)
                })
                .collect()
        };
        let dz = if matches!(species, 15..=17) {
            *info.integers.first().context("missing CRE shot height")?
        } else {
            0
        };
        offsets.resize(paths.len(), [0, 0, dz]);
        levels.resize(paths.len(), 0);
        Ok(Some(Self {
            index,
            paths,
            offsets,
            levels,
            frame,
            delay,
            start: now,
            source,
            sound,
            status: attack::hit_status(info, species, tier, source)?,
        }))
    }

    /// 发射点来自主动作帧或技能状态时钟，两种门槛不能相互代替。
    pub fn due(&self, frame: Option<usize>, now: i32) -> bool {
        self.frame.map_or(now - self.start >= self.delay, |i| {
            frame.is_some_and(|f| f >= i)
        })
    }

    /// 原控制端取宠物为直接创建者；物件网络号仍由角色所在座位分配。
    pub fn fire(
        self,
        world: &mut crate::passive_object::ObjectWorld,
        archive: &Archive,
        owner: [u16; 2],
        network: Option<u16>,
        position: [i32; 3],
        right: bool,
        now: i32,
    ) -> Result<()> {
        use crate::passive_object::{ObjectDefinition, ObjectSpawn};
        let def = std::sync::Arc::new(ObjectDefinition::load(archive, self.index)?);
        for (i, doc) in self.paths.into_iter().enumerate() {
            let [x, y, z] = self.offsets[i];
            let position = [
                GetDistancePos(position[0], right, x),
                position[1] + y,
                position[2] + z,
            ];
            let spawn = ObjectSpawn {
                definition: def.clone(),
                level: self.levels[i],
                master: Some(crate::action::Key::Character(owner)),
            };
            let id = world.create_moving(
                spawn,
                doc,
                position,
                right,
                now,
                network.map(|n| (owner, n)),
            )?;
            let object = world
                .instances
                .iter_mut()
                .find(|o| o.id == id)
                .context("missing CRE shot")?;
            object.install_creature(archive, self.source, self.status.as_ref(), now)?;
        }
        Ok(())
    }

    /// 15h 只接收本次动作尚未消费、运动块完全匹配的 PTL；重发和非法参数不扣除余量。
    pub fn receive(
        &mut self,
        world: &mut crate::passive_object::ObjectWorld,
        archive: &Archive,
        p: &dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>,
        now: i32,
    ) -> Result<bool> {
        if u32::from(p.index) != self.index
            || !p.data.is_empty()
            || p.secondary != [u16::MAX, 0]
            || p.identity[1] == u16::MAX
        {
            return Ok(false);
        }
        for (i, doc) in self.paths.iter().enumerate() {
            if self.levels[i] == p.parameter
                && world.accept_motion(
                    archive,
                    p,
                    doc.clone(),
                    Some(crate::action::Key::Character(p.owner)),
                    now,
                )?
            {
                let object = world
                    .instances
                    .iter_mut()
                    .find(|o| o.network_identity() == Some(p.identity))
                    .context("missing CRE shot")?;
                object.install_creature(archive, self.source, self.status.as_ref(), now)?;
                self.paths.remove(i);
                self.levels.remove(i);
                self.offsets.remove(i);
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// 88A9BC、88E020、88E727 的冲刺状态。时间由 CRE 给出，单帧攻击动画可以早于冲刺结束。
pub struct Rush {
    pub(crate) source: Attack,
    pub(crate) attack: crate::attack::AttackInfo,
    pub(crate) piercing: Option<i32>,
    pub(crate) stopped: bool,
    pub(crate) touched: std::collections::BTreeSet<[u16; 2]>,
    until: Option<i32>,
}
impl Rush {
    /// 88A6AC、88DB6F、88E2BF 都按同一顺序读取 X、Z 速度和持续毫秒数。
    pub fn start(
        a: &Archive,
        info: &CreatureSkillInfo,
        source: Attack,
        follow: &mut Follow,
        right: bool,
        now: i32,
    ) -> Result<Self> {
        let &[dx, dz, delay, ..] = info.integers.as_slice() else {
            anyhow::bail!("missing CRE dash data");
        };
        let path = info.attacks.first().context("missing CRE dash attack")?;
        let attack = crate::attack::AttackInfo::from_script(&a.read(path)?)?;
        follow.right = right;
        follow.previous = now;
        for (axis, v) in follow
            .axes
            .iter_mut()
            .zip([if right { dx } else { -dx }, 0, dz])
        {
            axis.velocity = v as f32;
        }
        Ok(Self {
            source,
            attack,
            touched: Default::default(),
            piercing: attack::piercing(info, source, 0),
            stopped: false,
            until: Some(now + delay),
        })
    }

    /// 8890C0、894450 停止三轴运动，瞬移到主人身后，等普通技能主动作结束。
    pub fn claw(
        a: &Archive,
        info: &CreatureSkillInfo,
        source: Attack,
        follow: &mut Follow,
        owner: [i32; 3],
        right: bool,
        now: i32,
    ) -> Result<Self> {
        let path = info.attacks.first().context("missing CRE claw attack")?;
        let attack = crate::attack::AttackInfo::from_script(&a.read(path)?)?;
        let target = [
            GetDistancePos(owner[0], right, -50),
            owner[1],
            follow.position()[2],
        ];
        *follow = Follow::new(target, right, target[2], now);
        Ok(Self {
            source,
            attack,
            touched: Default::default(),
            piercing: None,
            stopped: false,
            until: None,
        })
    }

    /// 888BD9、893FC9 用动作结束位退出，只有冲刺忽略该位。
    pub fn waits_for_animation(&self) -> bool {
        self.until.is_none()
    }

    /// 按状态期限截断最后一次物理步，再把速度交回跟随器。
    pub fn advance(&self, follow: &mut Follow, now: i32) -> Result<bool> {
        if self.stopped {
            *follow = Follow::new(follow.position(), follow.right, follow.position()[2], now);
            return Ok(true);
        }
        let Some(until) = self.until else {
            follow.previous = now;
            return Ok(false);
        };
        let elapsed = now.min(until) - follow.previous;
        for axis in &mut follow.axes {
            axis.advance(elapsed, None)?;
            if now >= until {
                axis.velocity = 0.;
            }
        }
        follow.axes[2].position = follow.axes[2].position.max(0.);
        follow.previous = now;
        Ok(now >= until)
    }
}

/// 888F70..8890B2。攻击能力与平均等级存入同一个参数，最低位留给 CNMantis 选择侧别。
pub struct MantisPair {
    attack: Attack,
    levels: [Option<i32>; 2],
}

impl MantisPair {
    /// 888FD9..88903F 把能力键 1 左移八位，加上主人与宠物平均等级，再乘二。
    pub fn new(attack: Attack) -> Self {
        let mean = (i32::from(attack.owner_level.min(50)) + i32::from(attack.level)) / 2;
        let base = (attack.bonuses.physical_attack << 8)
            .wrapping_add(mean)
            .wrapping_mul(2);
        Self {
            attack,
            levels: [Some(base), Some(base.wrapping_add(1))],
        }
    }

    /// 控制端复用 4FA3A0 的定点创建和物件网络编号，单人时只在本地登记。
    pub fn create(
        self,
        world: &mut crate::passive_object::ObjectWorld,
        pvf: &Archive,
        owner: [u16; 2],
        network: Option<u16>,
        position: [i32; 3],
        right: bool,
        now: i32,
    ) -> Result<()> {
        use crate::passive_object::{ObjectDefinition, ObjectSpawn};
        let definition = std::sync::Arc::new(ObjectDefinition::load(pvf, 60002)?);
        for level in self.levels.into_iter().flatten() {
            let spawn = ObjectSpawn {
                definition: definition.clone(),
                level,
                master: Some(crate::action::Key::Character(owner)),
            };
            let id = if let Some(net) = network {
                crate::global::projectile::SendCreatePassiveObjectPacketFromPassivePos(
                    world,
                    owner,
                    net,
                    spawn,
                    position,
                    right.into(),
                    now,
                )?
            } else {
                world.stationary_with_binding(spawn, position, right, now, None)?
            };
            let instance = world
                .instances
                .last_mut()
                .filter(|o| o.id == id)
                .context("missing CNMantis")?;
            instance.creature = Some(self.attack);
        }
        Ok(())
    }

    /// 15h 无 PTL 的两条创建分别消费本次技能同一侧的参数，不接受重复侧或其他模板。
    pub fn receive(
        &mut self,
        world: &mut crate::passive_object::ObjectWorld,
        pvf: &Archive,
        p: &dnf_protocol::peer::StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        if p.index != 60002
            || !p.direction.horizontal()
            || p.identity[1] == u16::MAX
            || world
                .instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
        {
            return Ok(false);
        }
        let Some(level) = self.levels.iter_mut().find(|v| **v == Some(p.parameter)) else {
            return Ok(false);
        };
        let definition =
            std::sync::Arc::new(crate::passive_object::ObjectDefinition::load(pvf, 60002)?);
        crate::global::projectile::SendCreatePassiveObjectPacket(
            world,
            definition,
            p.clone(),
            Vec::new(),
            now,
            false,
            |instance, _| {
                instance.creature = Some(self.attack);
                Ok(())
            },
        )?;
        *level = None;
        Ok(true)
    }
}
