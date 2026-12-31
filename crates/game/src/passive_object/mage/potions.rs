//! CNAcidCloud、CNAcidCloudThunder、CNLavaPotionPassive 和 CNLavaPotionThrowPassive。

const LAVA_START: u8 = 0;
const LAVA_APPEAR: u8 = 1;
const LAVA_ACTIVE: u8 = 2;
const LAVA_DISAPPEAR: u8 = 3;

use crate::jobs::constants::mage as skill_id;
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use crate::global::attack::SetCurrentAttackPower;
use crate::global::skill::{GetIntData, GetSkill, GetSkillLevel};
use super::*;
use crate::{
    character::equipment_effects::{AuraActor, AuraChanges, AuraSource, CNRDAuraModule},
    interval_timer::IntervalTimer,
    particle_scene::{GraphicSource, MotionEmitter},
    skill::SkillSource,
};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket, passive_network};
use dnf_pvf::equipment::{ChangeStatus, ItemAura};
use source_creation::Creation;

pub(in crate::passive_object) struct PotionDefinition {
    etc: Vec<AttachedClip>,
    emitters: Vec<Arc<GraphicSource>>,
    children: Vec<Arc<ObjectDefinition>>,
}

impl PotionDefinition {
    /// 686ED0、686F50、69CF50 仅绑定各自的原 ETC；投掷物 69BF80 为空函数。
    pub(in crate::passive_object) fn load(
        a: &Archive,
        id: u32,
        owner: &str,
        names: &[String],
    ) -> Result<Arc<Self>> {
        let (count, indices): (_, &[u32]) = match id {
            23041 => (5, &[ObjectWorld::ACID_CLOUD_THUNDER]),
            ObjectWorld::ACID_CLOUD_THUNDER => (2, &[]),
            ObjectWorld::LAVA_POTION => (9, &[]),
            23046 => (1, &[ObjectWorld::LAVA_POTION, ObjectWorld::LAVA_POTION_EXPLOSION]),
            _ => unreachable!(),
        };
        ensure!(names.len() == count, "invalid potion motion list");
        let mut d = Self {
            etc: Vec::new(),
            emitters: Vec::new(),
            children: Vec::new(),
        };
        for name in names {
            d.etc.push(AttachedClip::load(a, owner, name, 0, 1)?);
        }
        for &index in indices {
            d.children.push(ObjectDefinition::load(a, index)?.into());
        }
        if id == 23041 {
            for name in [
                "acidrainfailed",
                "acidraindropfailed",
                "acidrain",
                "acidraindrop",
                "smoke",
            ] {
                d.emitters.push(crate::global::particle::CreateParticleCreater(
                    a,
                    &format!("passiveobject/character/mage/particle/{name}.ptl"),
                )?);
            }
        }
        Ok(Arc::new(d))
    }

    /// 同一原剪辑的换段与附层均从当前实例重新起算，切换主体后重装该段的比例与攻击框。
    fn phase(
        &self,
        o: &mut PassiveObject,
        main: Option<usize>,
        layers: &[(usize, i32)],
        scale: f32,
        now: i32,
    ) -> Result<()> {
        if let Some(i) = main {
            let body = &self.etc[i];
            o.install_motion(body.path.clone(), Some(body.clip.clone()), now)?;
            if scale != 1. {
                o.scale_motion(scale)?;
            }
        }
        for &(i, n) in layers {
            let mut a = self.etc[i].start(now, 0.)?;
            a.layer = n;
            a.scale = scale;
            a.clock.detach_on_finish = o.definition.index == 23041;
            o.attached.push(a);
        }
        Ok(())
    }
}

pub(in crate::passive_object) enum Potion {
    Throw {
        grade: u8,
        damage: u16,
        received: u8,
    },
    Lava {
        phase: u8,
        duration: i32,
        timer: IntervalTimer,
        scale: f32,
        aura: CNRDAuraModule,
        changes: [ChangeStatus; 3],
    },
    Cloud {
        running: bool,
        grade: u8,
        duration: i32,
        damage: i32,
        bounds: [i32; 2],
        search: IntervalTimer,
        hit: IntervalTimer,
        spark: Option<([i32; 3], Option<usize>)>,
        penalty: [i32; 4],
        fading: bool,
        flash: Option<i32>,
    },
    Thunder,
}

/// 原 4770B0 / 477160 用负的点数改变攻击、移动或抗性。
fn loss(kind: i32, value: i32) -> ChangeStatus {
    crate::global::status::CreateChangeStatus(kind, false, -value as f32)
}

/// 69C108…69C3E4 落地回查技能和亲和。原生命中频率、伤害和三列范围附加不随投掷器档位重新抽签。
fn lava_data(src: &mut SkillSource<'_>, grade: u8) -> Result<Vec<u8>> {
    let s = GetSkill(src.skills, crate::jobs::constants::mage::LAVA_POTION).context("missing lava source")?;
    let extra = if GetSkillLevel(src.skills, crate::jobs::constants::mage::FRIENDLY_JOL) > 0 {
        src.level(skill_id::FRIENDLY_JOL, 6)
    } else {
        0
    };
    let mut bytes = Vec::new();
    for v in [
        src.level(skill_id::LAVA_POTION, 0).wrapping_add(extra),
        GetIntData(s, 7, Some(src.modifier)),
        src.level(skill_id::LAVA_POTION, 1),
    ] {
        bytes.extend((v as u16).to_le_bytes());
    }
    bytes.push(grade);
    let size = if grade == 1 {
        GetIntData(s, 8, Some(src.modifier))
    } else {
        src.level(skill_id::LAVA_POTION, 3)
    };
    bytes.extend((size as u16).to_le_bytes());
    if grade == 2 {
        bytes.extend((src.level(skill_id::LAVA_POTION, 4) as f32 * 0.1_f32).to_le_bytes());
        bytes.extend((src.level(skill_id::LAVA_POTION, 5) as f32).to_le_bytes());
        for n in 6..=10 {
            bytes.extend((src.level(skill_id::LAVA_POTION, n) as u16).to_le_bytes());
        }
    }
    for n in 11..=13 {
        bytes.extend((src.level(skill_id::LAVA_POTION, n) as u16).to_le_bytes());
    }
    Ok(bytes)
}

impl PassiveObject {
    /// 5FF12D…5FF4E4 按构造器的初始层序装配，无攻击的投掷 ANI 不补 ATK。
    pub(in crate::passive_object) fn start_potion(&mut self) -> Result<()> {
        let factory::Class::Potion(d) = &self.definition.class else {
            return Ok(());
        };
        let d = d.clone();
        let now = self.motion.spawn.at;
        match self.definition.index {
            23041 => {
                d.phase(self, None, &[(3, 1)], 1., now)?;
                self.class_sound("ACIDCLOUD_CREATE");
            }
            ObjectWorld::ACID_CLOUD_THUNDER => d.phase(self, None, &[(0, 1), (1, -1)], 1., now)?,
            ObjectWorld::LAVA_POTION => d.phase(self, None, &[(0, 1)], 1., now)?,
            _ => {}
        }
        Ok(())
    }

    /// 6870B0、686E30、69BFA0、69C840 的 +374 使用各自的长度、属性和异常槽。
    pub(in crate::passive_object) fn install_potion(&mut self, data: &[u8]) -> Result<()> {
        let mut r = dnf_protocol::Reader::new(data);
        let state = match self.definition.index {
            23046 => {
                let damage = r.u16()?;
                let grade = r.u8()?;
                ensure!(grade <= 2, "invalid lava throw grade");
                Potion::Throw {
                    grade,
                    damage,
                    received: 0,
                }
            }
            ObjectWorld::ACID_CLOUD_THUNDER => {
                self.attack.as_mut().context("missing thunder ATK")?.damage = f32::from(r.u16()?);
                Potion::Thunder
            }
            23041 => {
                let duration = i32::from(r.u16()?);
                let damage = i32::from(r.u16()?);
                let bounds = [i32::from(r.u16()?), i32::from(r.u16()?)];
                let search = IntervalTimer::new(r.u16()?.into(), -1, true, false);
                let attack = self.attack.as_mut().context("missing cloud ATK")?;
                SetCurrentAttackPower(attack, f32::from(r.u16()?));
                let hit = IntervalTimer::new(r.u16()?.into(), -1, true, false);
                let grade = r.u8()?;
                ensure!(grade <= 2, "invalid cloud grade");
                attack.elemental_properties.clear();
                if grade == 2 {
                    attack.elemental_properties.insert(1);
                }
                let mut penalty = [0; 4];
                for v in &mut penalty {
                    *v = r.u16()?.into();
                }
                Potion::Cloud {
                    running: false,
                    grade,
                    duration,
                    damage,
                    bounds,
                    search,
                    hit,
                    spark: None,
                    penalty,
                    fading: false,
                    flash: None,
                }
            }
            ObjectWorld::LAVA_POTION => {
                let duration = i32::from(r.u16()?);
                let timer = IntervalTimer::new(r.u16()?.into(), -1, true, false);
                let attack = self.attack.as_mut().context("missing lava ATK")?;
                SetCurrentAttackPower(attack, f32::from(r.u16()?));
                let grade = r.u8()?;
                ensure!(matches!(grade, 1 | 2), "invalid lava grade");
                let size = i32::from(r.u16()?);
                if grade == 2 {
                    attack.elemental_properties.clear();
                    attack.elemental_properties.insert(0);
                    let burn = &mut attack.active_status[0];
                    burn.probability = f32::from_bits(r.u32()?);
                    burn.level = crate::numeric::truncate_i32(f64::from(f32::from_bits(r.u32()?)));
                    burn.duration = r.u16()?.into();
                    burn.parameters.clear();
                    for _ in 0..4 {
                        burn.parameters.push(i32::from(r.u16()?));
                    }
                }
                let changes = [
                    loss(stat::MOVE_SPEED, r.u16()?.into()),
                    loss(stat::JUMP_POWER, r.u16()?.into()),
                    loss(stat::FIRE_RESISTANCE, r.u16()?.into()),
                ];
                let aura = CNRDAuraModule::new(
                    ItemAura {
                        radius: size * 110 / 100,
                        change: changes[0].clone(),
                    },
                    None,
                    None,
                );
                let scale = size as f32 * 0.01;
                self.scale_motion(scale)?;
                for layer in &mut self.attached {
                    layer.scale = scale;
                }
                Potion::Lava {
                    phase: LAVA_START,
                    duration,
                    timer,
                    scale,
                    aura,
                    changes,
                }
            }
            _ => anyhow::bail!("unexpected potion object"),
        };
        r.finish()?;
        self.mage_potion = Some(Box::new(state));
        Ok(())
    }

    /// 687310 成功或大成功且未 STUCK 时，三列作为同一份 CNChangeStatus 交给活动对象。
    pub(crate) fn acid_changes(&self) -> Option<(i32, Vec<ChangeStatus>, (i32, usize))> {
        let Potion::Cloud {
            grade: 1 | 2,
            penalty: [duration, a, b, c],
            ..
        } = self.mage_potion.as_deref()?
        else {
            return None;
        };
        // 68748C → 578FA4 查 FD63D8[A6]，同类别上限为三。
        Some((
            *duration,
            vec![
                loss(stat::PHYSICAL_ATTACK, *a),
                loss(stat::PHYSICAL_DEFENSE, *b),
                loss(stat::WATER_RESISTANCE, *c),
            ],
            (0xa6, 3),
        ))
    }

    /// 686CD0 在闪电附层结束后的 100 毫秒，只给云主体附加模式二的纯白叠画。
    pub fn cloud_flash(&self) -> Option<(i16, [u8; 4])> {
        let Potion::Cloud {
            flash: Some(start), ..
        } = self.mage_potion.as_deref()?
        else {
            return None;
        };
        (self.last.wrapping_sub(*start) < 100).then_some((2, [255; 4]))
    }

    /// 69BEF0、69CE70 以地面敌人为对象，69C7B0 只按第一项绝对值争夺 0xA7。
    pub(in crate::passive_object) fn scan_lava(
        &mut self,
        now: i32,
        team: u16,
        actors: &[AuraActor],
        out: &mut AuraChanges,
    ) {
        let owner = AuraActor {
            identity: self.local_identity(),
            position: self.position(),
            team,
            excluded: false,
        };
        let Some(Potion::Lava {
            phase: LAVA_ACTIVE,
            aura,
            changes,
            ..
        }) = self.mage_potion.as_deref_mut()
        else {
            return;
        };
        let source = AuraSource {
            actor: out.owner.unwrap_or(owner.identity),
            object: Some((self.id, self.motion.spawn.at)),
        };
        if !aura.scan_field_with(now, 250, owner, actors, true, 0xa7, source, out, |t| {
            t.position[2] <= 0
        }) {
            return;
        }
        for &id in &aura.members {
            out.maintain_group(
                source,
                id,
                0xa7,
                true,
                |old| old.abs() >= changes[0].value.abs(),
                |_| {
                    let [a, b, c] = changes.clone();
                    ([a, b], Some(c))
                },
            );
        }
    }

    /// 4FC970 在矩形内按场景顺序取第一个可命中的敌方活动对象，不重复排序。
    fn cloud_target(&self, bounds: [i32; 2]) -> Option<[i32; 3]> {
        let me = self.candidate();
        let scene = crate::action::Subject {
            me,
            objects: &self.scene,
            master: me.master,
            frame: 0,
            hit: None,
            removed: None,
            attacker: None,
        };
        scene
            .enemies()
            .find(|c| {
                !matches!(c.kind, crate::action::Kind::Passive(_))
                    && c.alive
                    && !matches!(c.team, Some(200..=204))
                    && (0..2).all(|i| c.position[i].abs_diff(me.position[i]) <= bounds[i] as u32)
                    && self
                        .hold_targets
                        .iter()
                        .find(|h| h.key == c.key)
                        .is_none_or(|h| h.hittable)
            })
            .map(|c| [c.position[0], c.position[1], 0])
    }

    /// 69C000 两份爆炸使用同一原点，第二份固定攻击为零。23042 则保留 +2C8 的绝对坐标与方向四。
    fn potion_child(
        &self,
        definition: Arc<ObjectDefinition>,
        level: i32,
        data: Vec<u8>,
        target: Option<[i32; 3]>,
    ) -> Creation {
        let [x, y, z] = self.position();
        let position = target.unwrap_or_else(|| {
            [
                x.wrapping_add(if self.motion.right { 160 } else { -160 }),
                y.wrapping_add(15),
                z.wrapping_add(if definition.index == ObjectWorld::LAVA_POTION_EXPLOSION { 30 } else { 0 }),
            ]
        });
        Creation {
            definition,
            level,
            position,
            direction: if target.is_some() {
                ObjectDirection::Neutral
            } else {
                self.motion.right.into()
            },
            owner: self.peer_id,
            master: Some(self.candidate().key),
            controller: self.creation_controller.or(self.peer_id),
            data,
            fixed_axes: [true; 3],
            character_parameters: false,
        }
    }

    /// 69C050、69C108 的两个分支共用控制端创建及收包校验；落地时才读取亲和。
    fn lava_children(
        &self,
        d: &PotionDefinition,
        grade: u8,
        damage: u16,
        source: Option<&mut SkillSource<'_>>,
    ) -> Result<Vec<Creation>> {
        if grade == 0 {
            return Ok([(damage, 180u16), (0, 120)]
                .map(|(level, size)| {
                    self.potion_child(
                        d.children[1].clone(),
                        level.into(),
                        size.to_le_bytes().to_vec(),
                        None,
                    )
                })
                .into());
        }
        let Some(source) = source else {
            return Ok(Vec::new());
        };
        Ok(vec![self.potion_child(
            d.children[0].clone(),
            0,
            lava_data(source, grade)?,
            None,
        )])
    }

    /// 6874E0 的双计时器、闪电预告和 69C400 的出现、持续与消失动作由各实例独立推进。
    pub(in crate::passive_object) fn advance_potion(
        &mut self,
        now: i32,
        source: Option<&mut SkillSource<'_>>,
    ) -> Result<()> {
        let factory::Class::Potion(d) = &self.definition.class else {
            return Ok(());
        };
        let d = d.clone();
        let controls = self.native_controls();
        let age = now.wrapping_sub(self.motion.spawn.at);
        let finished = self.animation.as_ref().is_some_and(|a| IsEnd(a));
        let pos = self.position();
        let mut state = self.mage_potion.take().unwrap();
        match state.as_mut() {
            Potion::Throw { grade, damage, .. } if controls && finished => {
                let children = self.lava_children(&d, *grade, *damage, source)?;
                self.source_children.extend(children);
                self.destroy()?;
            }
            Potion::Thunder if finished => self.destroy()?,
            Potion::Cloud {
                duration,
                grade,
                damage,
                bounds,
                search,
                hit,
                spark,
                running,
                fading,
                flash,
                ..
            } => {
                let left = duration.wrapping_sub(age);
                if left <= 0 {
                    self.destroy()?;
                } else if !*running && finished {
                    *running = true;
                    d.phase(self, Some(4), &[], 1., now)?;
                    let (start, height) = if *grade == 0 { (0, 50) } else { (2, 20) };
                    for (i, emitter) in d.emitters[start..if start == 0 { 2 } else { 5 }]
                        .iter()
                        .enumerate()
                    {
                        let z = if i == 0 { pos[2] - height } else { 0 };
                        crate::global::particle::AddParticleObject(MotionEmitter::new(
                            emitter,
                            [pos[0], pos[1], z],
                            1.,
                            now,
                        ), &mut self.motion_emitters);
                    }
                } else if *running {
                    if let Some((point, slot)) = *spark {
                        if let Some(i) = slot {
                            if !self
                                .attached
                                .iter()
                                .any(|l| d.etc[i].owns(&l.clock) && !IsEnd(&l.clock))
                            {
                                *flash = Some(now);
                                self.class_sound("THUNDERC_LIGHTNING");
                                if controls {
                                    self.source_children.push(self.potion_child(
                                        d.children[0].clone(),
                                        0,
                                        (*damage as u16).to_le_bytes().to_vec(),
                                        Some(point),
                                    ));
                                }
                                *spark = None;
                            }
                        } else {
                            *spark = None;
                        }
                    } else {
                        if search.isOnEvent(age)
                            && *grade == 2
                            && let Some(target) = self.cloud_target(*bounds)
                        {
                            let x = target[0].wrapping_sub(pos[0]);
                            let slot = (0..3)
                                .find(|&n| (-160 + 106 * n..-54 + 106 * n).contains(&x))
                                .map(|n| n as usize);
                            if let Some(i) = slot {
                                d.phase(self, None, &[(i, 1)], 1., now)?;
                            }
                            self.class_sound("THUNDERC_ELEC_HIT");
                            *spark = Some((target, slot));
                        }
                        if hit.isOnEvent(age) {
                            self.history.reset_for_attack();
                        }
                    }
                }
                if (1..500).contains(&left) {
                    if !*fading {
                        self.class_sound("ACIDCLOUD_DISAPPEARANCE");
                        *fading = true;
                    }
                    if let Some(body) = &mut self.animation {
                        body.alpha_override = Some((255 * left / 500) as u8);
                    }
                }
            }
            Potion::Lava {
                phase,
                duration,
                scale,
                timer,
                ..
            } => match *phase {
                LAVA_START | LAVA_APPEAR => {
                    if *phase == LAVA_START
                        && self
                            .animation
                            .as_ref()
                            .and_then(|a| GetAnimationFrameIndex(a))
                            .is_some_and(|i| i > 2)
                    {
                        *phase = LAVA_APPEAR;
                        self.class_sound("LAVA_MEDICINE_CREATE");
                        d.phase(self, None, &[(3, -2), (4, -1)], *scale, now)?;
                    }
                    if finished {
                        *phase = LAVA_ACTIVE;
                        let ground = std::mem::take(&mut self.attached);
                        d.phase(self, Some(1), &[(2, 1)], *scale, now)?;
                        self.attached
                            .extend(ground.into_iter().filter(|a| a.layer < 0));
                    }
                }
                LAVA_ACTIVE if age >= *duration => {
                    *phase = LAVA_DISAPPEAR;
                    self.class_sound("LAVA_MEDICINE_DISAPPEARANCE");
                    d.phase(self, Some(5), &[(6, 1), (7, -2), (8, -1)], *scale, now)?;
                }
                LAVA_ACTIVE if timer.isOnEvent(age) => self.history.reset_for_attack(),
                LAVA_DISAPPEAR if controls && finished => self.destroy()?,
                _ => {}
            },
            _ => {}
        }
        self.mage_potion = Some(state);
        Ok(())
    }
}

impl ObjectWorld {
    pub(crate) const ACID_CLOUD_THUNDER: u32 = 23042;
    pub(crate) const LAVA_POTION: u32 = 23044;
    pub(crate) const LAVA_POTION_EXPLOSION: u32 = 23045;

    /// 先核对控制席和存活父实例，再以该实例已收的档位及当前技能值校验子 15。失败档的两份爆炸分别核销。
    pub(crate) fn receive_potion_child<const N: usize>(
        &mut self,
        p: StationaryObjectPacket<N>,
        seat: u8,
        now: i32,
        source: &mut SkillSource<'_>,
    ) -> Result<bool> {
        if !self.remote
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.owner.is_none()
            || self.source_creations.received.contains(&p.identity)
            || self.instances.iter().any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        let Some(parent) = self
            .instances
            .iter_mut()
            .find(|o| o.remote && !o.dead && o.peer_id == p.owner)
        else {
            return Ok(false);
        };
        let factory::Class::Potion(d) = &parent.definition.class else {
            return Ok(false);
        };
        let (child, slot) = match parent.mage_potion.as_deref() {
            Some(Potion::Throw {
                grade,
                damage,
                received,
            }) => {
                let children = parent.lava_children(d, *grade, *damage, Some(source))?;
                let Some((i, c)) = children
                    .into_iter()
                    .enumerate()
                    .find(|(i, c)| received & (1 << i) == 0 && c.accepts(&p))
                else {
                    return Ok(false);
                };
                (c, 1 << i)
            }
            Some(Potion::Cloud {
                grade: 2,
                damage,
                bounds,
                ..
            }) => {
                let pos = p.position.map(i32::from);
                let origin = parent.position();
                if pos[2] != 0
                    || !(-160..158).contains(&(pos[0] - origin[0]))
                    || (0..2).any(|n| pos[n].abs_diff(origin[n]) > bounds[n] as u32)
                {
                    return Ok(false);
                }
                let c = parent.potion_child(
                    d.children[0].clone(),
                    0,
                    (*damage as u16).to_le_bytes().to_vec(),
                    Some(pos),
                );
                if !c.accepts(&p) {
                    return Ok(false);
                }
                (c, 0)
            }
            _ => return Ok(false),
        };
        let parent_id = parent.id;
        self.spawn_source_creation(child, now, Some(p.identity))?;
        if let Some(Potion::Throw { received, .. }) = self
            .instances
            .iter_mut()
            .find(|o| o.id == parent_id)
            .and_then(|o| o.mage_potion.as_deref_mut())
        {
            *received |= slot;
        }
        self.source_creations.received.insert(p.identity);
        Ok(true)
    }
}
