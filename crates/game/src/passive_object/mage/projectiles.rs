//! 614C31、614CA5 的两类法师投射物。每个实例持有自己的命中、动作和运动时钟。

const CAT_START: usize = 0;
const CAT_OUTWARD: usize = 1;
const CAT_TURN: usize = 2;
const CAT_RETURN: usize = 3;
const CAT_END: usize = 4;

use crate::character::active_status::ActiveStatus;
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use crate::global::attack::{
    GetCurrentAttackBonusRate, SetCurrentAttackBonusRate, SetCurrentAttackPower,
};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::GetZPos;
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use super::*;
use crate::numeric::truncate_i32;
use dnf_protocol::peer::{ObjectDirection, SetParticlePacket, StationaryObjectPacket};

pub(in crate::passive_object) struct BlackCatDefinition {
    phases: Vec<[AttachedClip; 2]>,
}

pub(in crate::passive_object) struct FrostDefinition {
    jump: AttachedClip,
    dust: EffectClip,
    hit: EffectClip,
    disappear: EffectClip,
    explosion: Arc<ObjectDefinition>,
}

impl BlackCatDefinition {
    /// 699490、699C20 依次把每对 ETC 的首项装为主体、次项挂到第一层。
    pub(in crate::passive_object) fn load(
        a: &Archive,
        owner: &str,
        names: &[String],
    ) -> Result<Arc<Self>> {
        ensure!(names.len() == 10, "invalid CNLaunchBlackCat motion table");
        let mut phases = Vec::new();
        for pair in names.chunks_exact(2) {
            phases.push([
                AttachedClip::load(a, owner, &pair[0], 0, 0)?,
                AttachedClip::load(a, owner, &pair[1], 0, 1)?,
            ]);
        }
        Ok(Arc::new(Self { phases }))
    }
}

impl FrostDefinition {
    /// 69AB31 的 ETC 0 和三份独立图形来自本物件目录，满蓄命中另用 23026 的正式工厂。
    pub(in crate::passive_object) fn load(
        a: &Archive,
        owner: &str,
        names: &[String],
    ) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            jump: AttachedClip::load(
                a,
                owner,
                names.first().context("missing frost jump motion")?,
                0,
                0,
            )?,
            dust: EffectClip::load(
                a,
                "passiveobject/character/mage/animation/launchfrostheadjumpeffect.ani",
            )?,
            hit: EffectClip::load(
                a,
                "passiveobject/character/mage/animation/launchfrostheadhit.ani",
            )?,
            disappear: EffectClip::load(
                a,
                "passiveobject/character/mage/animation/launchfrostheaddisappear.ani",
            )?,
            explosion: Arc::new(ObjectDefinition::load(a, ObjectWorld::FROST_EXPLOSION)?),
        }))
    }
}

pub(in crate::passive_object) enum ProjectileState {
    Cat {
        phase: usize,
        end: i32,
        speed: f32,
        distance: i32,
        reset: bool,
    },
    Frost {
        jump: i32,
        cone: i32,
        landed: bool,
        hit: bool,
        charged: bool,
        blast: Option<FrostBlast>,
    },
}

pub(in crate::passive_object) struct FrostBlast {
    definition: Arc<ObjectDefinition>,
    network: Option<u16>,
    packet: StationaryObjectPacket<22>,
}

/// 699490 由 DC61D4 取固定阶段时长，去程与回程使用扣除 140 后的距离乘二。
fn duration(phase: usize, distance: i32) -> i32 {
    match phase {
        CAT_OUTWARD | CAT_RETURN => distance * 2,
        CAT_TURN => 340,
        _ => 80,
    }
}

impl PassiveObject {
    /// 69A050、699610 先按蓄力插值，再按未乘精通的原百分比归一固定值。
    pub(super) fn install_elemental_projectile(
        &mut self,
        source: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        data: &[u8],
    ) -> Result<()> {
        let fraction = i32::from(u16::from_le_bytes(data.try_into()?));
        ensure!(fraction <= 1000, "invalid elemental charge");
        let (id, group, fixed_column, scale_column) = match self.definition.class {
            factory::Class::LaunchFrostHead(_) => (16, 1, 14, 5),
            factory::Class::LaunchBlackCat(_) => (18, 2, 8, 6),
            _ => anyhow::bail!("unexpected elemental projectile"),
        };
        let skill = GetSkill(&source.skills, id)
            .filter(|s| s.level > 0)
            .context("missing elemental spell")?;
        let rank = self.level;
        let lerp =
            |a: i32, b: i32| crate::random::interpolate_range(a as f32, b as f32, fraction, 1000);
        let mut damage = |col, fixed| {
            truncate_i32(lerp(
                skill.damage_data(col, rank, fixed, Some(modifier)),
                skill.damage_data(col + 1, rank, fixed, Some(modifier)),
            ))
        };
        let percent = damage(0, false);
        let fixed = damage(fixed_column, true);
        ensure!(percent != 0, "zero projectile damage multiplier");
        let bonus = crate::skill::SkillSource {
            skills: &source.skills,
            modifier,
        }
        .element_mastery(group, id, percent.wrapping_sub(100));
        let attack = self.attack.as_mut().context("projectile missing ATK")?;
        SetCurrentAttackBonusRate(attack, bonus);
        SetCurrentAttackPower(
            attack,
            (f64::from(fixed as f32) * 100. / f64::from(percent)) as f32,
        );
        let mut level = |col| GetLevelData(skill, col, rank, Some(modifier));
        let scale =
            (lerp(level(scale_column), level(scale_column + 1)) * f64::from(0.001_f32)) as f32;
        // 90DBB8 的 +1C 默认是零，4AC858 写到 +530。雪人未声明穿刺，夜猫显式为 1000。
        self.piercing_power.get_or_insert(0);
        if id == 18 {
            let speed = (1.0 + lerp(level(2), level(3)) * f64::from(0.001_f32)) as f32;
            let distance = truncate_i32(lerp(level(4), level(5))) - 140;
            ensure!(
                distance > 0 && speed > 0.,
                "invalid CNLaunchBlackCat travel"
            );
            self.mage_projectile = Some(Box::new(ProjectileState::Cat {
                phase: CAT_START,
                end: duration(CAT_START, distance),
                speed,
                distance,
                reset: false,
            }));
            // 5F5104 在 +374 前启动第一对，第一段保持构造初值 100%。
            self.cat_phase(CAT_START, 1., scale, self.last)?;
            self.class_sound("LAUNCH_PLUTO");
        } else {
            // 69A3AB 只在满蓄时按顺序写两个空异常槽。未满蓄保留原 ATK。
            let charged = fraction == 1000;
            if charged {
                if let Some(s) = attack.first_empty_status() {
                    s.status = ActiveStatus::Slow as i32;
                    s.probability = 100.;
                    s.level = level(7);
                    s.duration = level(8);
                    s.parameters = [9, 10]
                        .map(|i| truncate_i32(f64::from(level(i)) * f64::from(0.1_f32)))
                        .to_vec();
                }
                if let Some(s) = attack.first_empty_status() {
                    s.status = ActiveStatus::Freeze as i32;
                    s.probability = (f64::from(level(11)) * f64::from(0.1_f32)) as f32;
                    s.level = level(12);
                    s.duration = level(13);
                }
            }
            self.mage_projectile = Some(Box::new(ProjectileState::Frost {
                cone: level(4),
                jump: GetIntData(skill, 4, Some(modifier)),
                landed: false,
                hit: false,
                charged,
                blast: None,
            }));
            self.scale_motion(scale)?;
        }
        Ok(())
    }

    /// 6994EE 换主体时先移去旧附层，单独设置两份 ANI 的播放倍率和已插值的尺寸。
    fn cat_phase(&mut self, phase: usize, speed: f32, scale: f32, now: i32) -> Result<()> {
        let factory::Class::LaunchBlackCat(def) = &self.definition.class else {
            return Ok(());
        };
        let def = def.clone();
        let [body, layer] = &def.phases[phase];
        // 6995B2 和 6995D5 分别在落地转身和回程恢复时写 +1F0，与自身 Z 分开。
        match phase {
            CAT_TURN => self.floating_height = 0,
            CAT_RETURN => self.floating_height = 1,
            _ => {}
        }
        self.install_motion(body.path.clone(), Some(body.clip.clone()), now)?;
        self.scale_motion(scale)?;
        self.animation
            .as_mut()
            .context("missing cat motion")?
            .setSpeedRate(100. * speed, now)?;
        let mut attached = layer.start(now, 0.)?;
        attached.clock.setSpeedRate(100. * speed, now)?;
        attached.scale = scale;
        self.attached.push(attached);
        Ok(())
    }

    /// 699A00 和 69AA70 都在普通 PTL/动画更新完毕后才检查阶段门。
    pub(in crate::passive_object) fn advance_elemental_projectile(
        &mut self,
        now: i32,
        parent: [i32; 3],
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        if self.dead || self.hit_pause.is_some() {
            return Ok(());
        }
        let scale = self.body_scale();
        let point = self.position();
        match self.mage_projectile.as_deref_mut() {
            Some(ProjectileState::Cat {
                phase,
                end,
                speed,
                distance,
                reset,
            }) => {
                let age = truncate_i32(f64::from(self.motion.elapsed_ms(now)) * f64::from(*speed));
                let change = age >= *end;
                if change {
                    if *phase == CAT_END {
                        return self.destroy();
                    }
                    *phase += 1;
                    *end += duration(*phase, *distance);
                }
                let (phase, speed, distance, end) = (*phase, *speed, *distance, *end);
                // 699BDF 转向第 3 帧或已进入回程时重开一次，不能每次换 ANI 都清表。
                if !*reset
                    && (phase > CAT_TURN
                        || phase == CAT_TURN
                            && !change
                            && self
                                .animation
                                .as_ref()
                                .and_then(|a| GetAnimationFrameIndex(a))
                                .is_some_and(|f| f >= 3))
                {
                    self.history.reset_for_attack();
                    *reset = true;
                }
                let [x, _, z] = self.motion.spawn.position.map(round_coordinate);
                let (dx, dz) = match phase {
                    CAT_OUTWARD | CAT_RETURN => {
                        let span = duration(phase, distance);
                        let t = age - (end - span);
                        let lerp = |a: f32, b: f32| {
                            GetUniformVelocity(a, b, t, span)
                        };
                        if phase == CAT_OUTWARD {
                            (40 + lerp(0., distance as f32), lerp(0., -10.))
                        } else {
                            (40 + lerp(distance as f32, 0.), lerp(-10., 0.))
                        }
                    }
                    CAT_TURN => (135 + distance, -z),
                    _ => (0, 0),
                };
                let y = if phase == CAT_TURN && !change {
                    point[1]
                } else {
                    parent[1]
                };
                self.motion.position =
                    [if self.motion.right { x + dx } else { x - dx }, y, z + dz].map(|v| v as f32);
                if change {
                    self.cat_phase(phase, speed, scale, now)?;
                }
            }
            Some(ProjectileState::Frost { landed, .. }) if *landed != (point[2] <= 0) => {
                *landed = point[2] <= 0;
                let factory::Class::LaunchFrostHead(def) = &self.definition.class else {
                    return Ok(());
                };
                let def = def.clone();
                if *landed {
                    self.install_motion(def.jump.path.clone(), Some(def.jump.clip.clone()), now)?;
                    // 69ABD6..69ABE4 的第五参为雪人自身，紧跟它插入，落点固定。
                    let reference = self.network_identity().map(|id| GraphicReference {
                        object: GraphicObject::Network(id),
                        before: false,
                    });
                    effects.push(
                        def.dust
                            .referenced(now, point, self.motion.right, reference)?,
                    );
                } else {
                    let body = &self.definition.basic;
                    self.install_motion(body.path.clone(), body.clip.clone(), now)?;
                    self.class_sound("FROSTHEAD");
                }
                self.scale_motion(scale)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// 69AC3A 仅在落地动画期间需要收集敌方候选，飞行中不为每一帧重复扫描房间。
    pub(in crate::passive_object) fn frost_target_scan(&self) -> bool {
        matches!(
            self.mage_projectile.as_deref(),
            Some(ProjectileState::Frost { landed: true, .. })
        )
    }

    /// 起跳由控制席在跳跃 ANI 播完后提交一次 09h。副本只消费运动块。
    pub(in crate::passive_object) fn frost_relaunch_pending(&self) -> bool {
        !self.dead
            && self.native_controls()
            && self.frost_target_scan()
            && self.particle.is_some()
            && self.animation.as_ref().is_some_and(|a| IsEnd(a))
            && GetZPos(self) <= 0
    }

    /// 699DB0 从当前位置续跳，起点高度 1，保留旧运动块剩余寿命，不重新计算蓄力。
    fn frost_motion(&self, now: i32) -> Result<(ParticleDocument, [i32; 3], i32)> {
        let Some(ProjectileState::Frost { jump, cone, .. }) = self.mage_projectile.as_deref()
        else {
            anyhow::bail!("missing frost parameters")
        };
        let mut doc = self
            .particle
            .as_ref()
            .context("missing frost PTL")?
            .as_ref()
            .clone();
        let life = doc.life.context("missing frost lifetime")? - self.motion.elapsed_ms(now);
        doc.life = Some(life.max(0));
        doc.axes[2].first[0] = *jump;
        let [x, y, _] = self.position();
        Ok((doc, [x, y, 1], *cone / 2))
    }

    /// 699D60 取最短圆弧角差。699FA2 按世界方向镜像运动块，方向位仍由运动器持有。
    fn frost_delta(&self, angle: i32) -> i32 {
        let from = self.motion.spawn.rotation[0] as i32;
        let from = if self.motion.right { from } else { 180 - from };
        ((angle - from + 180).rem_euclid(360) - 180).abs()
    }

    /// 699ED0 在有效敌人中选最近者，保留场景顺序。原先的 X 初速和剩余寿命限制追踪距离。
    pub(in crate::passive_object) fn frost_relaunch(
        &mut self,
        targets: &[AimTarget],
        now: i32,
    ) -> Result<()> {
        let (mut doc, position, limit) = self.frost_motion(now)?;
        let remaining = doc.life.unwrap_or_default();
        if remaining <= 0 {
            return self.destroy();
        }
        let range = doc.axes[0].first[0].wrapping_mul(remaining).wrapping_mul(9) / 10;
        let mut right = self.motion.right;
        let here = self.position();
        if let Some((_, angle)) = targets
            .iter()
            .filter_map(|t| {
                let angle = projectile_direction(here, t.position);
                let distance =
                    crate::global::motion::GetDistanceObject(here, t.position, false);
                (distance < range && self.frost_delta(angle) <= limit).then_some((distance, angle))
            })
            .min_by_key(|v| v.0)
        {
            right = angle <= 90 || angle >= 270;
            doc.rotation[0] = if right { angle } else { 180 - angle };
        }
        let motion = moving::movement(&doc, position, right)?;
        if let Some(identity) = self.peer_id {
            self.messages.push(
                SetParticlePacket {
                    identity,
                    motion: Some((motion.raw_block(), 0)),
                }
                .message(),
            );
        }
        self.motion = moving::initial_motion(&motion, now);
        self.particle = Some(Arc::new(doc));
        Ok(())
    }

    /// 同一 09h 不得重复消费，也不允许增寿、改变 PTL 重力或指定不在上次轨迹上的落点。
    pub(in crate::passive_object) fn receive_frost_motion(
        &mut self,
        bytes: &[u8; 103],
        now: i32,
    ) -> Result<bool> {
        let Some(previous) = self.particle.as_ref() else {
            return Ok(false);
        };
        let Some(total) = previous.life else {
            return Ok(false);
        };
        let (mut doc, _, limit) = self.frost_motion(now)?;
        let life = i32::from_le_bytes(bytes[89..93].try_into()?);
        let angle = i32::from_le_bytes(bytes[76..80].try_into()?);
        let right = bytes[88] == 0;
        if !(1..total).contains(&life)
            || !(-89..=359).contains(&angle)
            || self.frost_delta(if right { angle } else { 180 - angle }) > limit
        {
            return Ok(false);
        }
        doc.rotation[0] = angle;
        doc.life = Some(life);
        let x = i32::from_le_bytes(bytes[0..4].try_into()?);
        let y = i32::from_le_bytes(bytes[4..8].try_into()?);
        let position = [x, y, 1];
        let motion = moving::movement(&doc, position, right)?;
        if motion.raw_block() != *bytes
            || !moving::straight_landing(&self.motion, previous, [x, y], total - life)?
        {
            return Ok(false);
        }
        self.motion = moving::initial_motion(&motion, now);
        self.particle = Some(Arc::new(doc));
        Ok(true)
    }

    /// 69A843 悬浮的命中图形不挂在已销毁的雪人上。69A90C 即使 STUCK 也抑制普通消失效果。
    pub(crate) fn frost_contact(
        &mut self,
        target: [i32; 3],
        identity: Option<Identity>,
        stuck: bool,
        now: i32,
    ) -> Result<()> {
        let factory::Class::LaunchFrostHead(def) = &self.definition.class else {
            return Ok(());
        };
        let [x, _, z] = self.position();
        let scale = self.body_scale();
        let Some(ProjectileState::Frost {
            hit,
            charged,
            blast,
            ..
        }) = self.mage_projectile.as_deref_mut()
        else {
            return Ok(());
        };
        let mut fx = def
            .hit
            .CreateDrawOnlyObject(now, [x, target[1] + 1, z], self.motion.right)?;
        fx.scale = scale;
        self.contact_effects.push(fx);
        *hit = true;
        if !stuck && *charged {
            *charged = false;
            let attack = self.attack.as_ref().context("missing frost attack")?;
            // 69A95A..69A9E1 WORD 尺寸、WORD ATK 加成、空异常、空 STUCK、非立即和首次目标的网络号。
            let mut data = [0_u8; 22];
            data[..2].copy_from_slice(&100_u16.to_le_bytes());
            data[2..4].copy_from_slice(&(GetCurrentAttackBonusRate(attack) as u16).to_le_bytes());
            data[4] = dnf_pvf::active_status::NONE as u8;
            let [a, b] = identity.unwrap_or([u16::MAX, 0]);
            data[18..20].copy_from_slice(&a.to_le_bytes());
            data[20..22].copy_from_slice(&b.to_le_bytes());
            let packet = StationaryObjectPacket {
                owner: match self.master {
                    Some(Key::Character(id)) => Some(id),
                    _ => self.owner,
                },
                identity: [u16::MAX, 0],
                index: def.explosion.index.try_into()?,
                direction: ObjectDirection::Neutral,
                parameter: truncate_i32(f64::from(attack.damage)),
                position: target.map(|v| v as i16),
                data,
            };
            *blast = Some(FrostBlast {
                definition: def.explosion.clone(),
                network: self.peer_id.map(|id| id[0]),
                packet,
            });
        }
        Ok(())
    }

    /// 69AC7F 只有注销自身且从未接触时才生成独立消失图形。
    pub(in crate::passive_object) fn frost_disappear(&mut self) -> Result<()> {
        if let factory::Class::LaunchFrostHead(def) = &self.definition.class
            && matches!(
                self.mage_projectile.as_deref(),
                Some(ProjectileState::Frost { hit: false, .. })
            )
        {
            let mut fx =
                def.disappear
                    .CreateDrawOnlyObject(self.last, self.position(), self.motion.right)?;
            fx.scale = self.body_scale();
            self.contact_effects.push(fx);
        }
        Ok(())
    }

    /// 69AA40 只由创建角色的控制席发布，副本保留现场结果供 15h 核对。
    pub(in crate::passive_object) fn take_frost_explosion(&mut self) -> Option<FrostBlast> {
        if self.remote {
            return None;
        }
        match self.mage_projectile.as_deref_mut() {
            Some(ProjectileState::Frost { blast, .. }) => blast.take(),
            _ => None,
        }
    }
}

impl ObjectWorld {
    pub(crate) const FROST_EXPLOSION: u32 = 23026;

    /// 614FF9 与其他爆炸均经 5EEDC0，复用附加参数解析、目标排除和四份 PTL。
    fn install_frost_explosion(
        &mut self,
        blast: &FrostBlast,
        now: i32,
        binding: Option<(u16, Option<u16>)>,
    ) -> Result<u32> {
        let p = &blast.packet;
        let id = self.stationary_with_binding(
            ObjectSpawn {
                definition: blast.definition.clone(),
                level: p.parameter,
                master: p.owner.map(Key::Character),
            },
            p.position.map(i32::from),
            p.direction.initial_right(),
            now,
            binding,
        )?;
        let o = self
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing frost explosion")?;
        o.apply_creation_data(&p.data)?;
        Ok(id)
    }

    /// 控制端将伤害和首次目标排除原样写入一次 15h；未联网时也安装同一份实际对象。
    pub(in crate::passive_object) fn publish_frost_explosion(
        &mut self,
        mut blast: FrostBlast,
        now: i32,
    ) -> Result<Option<PeerMessage>> {
        // 69AA40 以 +198 的直接创建者调用 4FA3A0，和 4FA410 共用 APC 禁止表。
        if !self.permits_creation(
            blast.packet.owner.map(Key::Character),
            blast.definition.index,
        ) {
            return Ok(None);
        }
        let id = self.install_frost_explosion(&blast, now, blast.network.map(|net| (net, None)))?;
        if let Some(net) = blast.network {
            // 与 69B030 一样直接绑定，17h 由实例 +170 发出，无需重复登记至 published。
            blast.packet.identity = [net, id.try_into()?];
            return Ok(Some(blast.packet.message()));
        }
        Ok(None)
    }

    /// 13h 可能晚于本帧场景更新，先发布首次满蓄爆炸，再允许父弹离场的 17h。
    pub(crate) fn publish_frost_contacts(&mut self, out: &mut Vec<PeerMessage>) -> Result<()> {
        for i in 0..self.instances.len() {
            if let Some(blast) = self.instances[i].take_frost_explosion()
                && let Some(msg) = self.publish_frost_explosion(blast, self.instances[i].last)?
            {
                out.push(msg);
            }
        }
        Ok(())
    }

    /// 只接受已发生的满蓄命中，核对参数、目标网络号和完整 22 字节，一次命中只能消费一次。
    pub(crate) fn receive_frost_explosion(
        &mut self,
        p: StationaryObjectPacket<22>,
        network: u16,
        now: i32,
    ) -> Result<bool> {
        if !self.remote
            || p.identity[0] != network
            || !self.permits_creation(p.owner.map(Key::Character), u32::from(p.index))
            || p.identity[1] == u16::MAX
            || p.owner == Some(p.identity)
            || self.instances.iter().any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        let Some(blast) = self
            .instances
            .iter_mut()
            .filter(|o| o.remote && o.peer_id.is_some_and(|id| id[0] == network))
            .find_map(|o| {
                let Some(ProjectileState::Frost { blast, .. }) = o.mage_projectile.as_deref_mut()
                else {
                    return None;
                };
                let expect = &blast.as_ref()?.packet;
                if expect.owner != p.owner
                    || expect.index != p.index
                    || expect.position != p.position
                    || expect.parameter != p.parameter
                    || expect.direction != p.direction
                    || expect.data != p.data
                {
                    return None;
                }
                blast.take()
            })
        else {
            return Ok(false);
        };
        self.install_frost_explosion(&blast, now, Some((network, Some(p.identity[1]))))?;
        Ok(true)
    }
}
