//! CNMechaDrop 和 CNSparrowFactory。15h 冻结投放参数，16h 仍由实际角色创建。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Appearing,
    Active,
    Waiting,
    Dispatch,
    Destroyed,
}

use crate::global::animation::{GetFrameStartTime, IsEnd};
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttackPower};
use super::*;
use crate::{
    interval_timer::IntervalTimer,
    jobs::gunner::mechanic::air::{DROP, FACTORY},
};
use std::{cell::Cell,sync::OnceLock};
pub(super) mod missile;

pub(crate) struct Settings {
    drop: Vec<AttachedClip>,
    pub(crate) drop_red: AttachedClip,
    pub(crate) drop_warning: Arc<EffectClip>,
    factory: Vec<AttachedClip>,
    term: i32,
    after: i32,
    create_z: i32,
    pub(crate) exp_velocity:i32,
    pub(crate) velocity:i32,
    pub(crate) target_rate:i32,
    pub(crate) attack_term:i32,
    pub(crate) angle:i32,
    gun: OnceLock<Arc<Projectile>>,
    explosions: [OnceLock<Arc<ObjectDefinition>>;3],
}
impl Settings {
    /// 拦截机弹道源在同一角色的多个实例间只读共享，瞄准时仅改发射副本。
    pub(crate) fn sparrow(&self,pvf:&Archive)->Result<Arc<Projectile>>{
        if let Some(gun)=self.gun.get(){return Ok(gun.clone());}
        let gun=Arc::new(Projectile::load(pvf,22256,"monster/gunner/robot/particle/sparrow.ptl")?);
        Ok(self.gun.get_or_init(||gun).clone())
    }
    /// 60013 到 60017 的机器人按类选择两份定义，60025 用第三份。追加区与命中仍各实例独立。
    pub(crate) fn explosion(&self,pvf:&Archive,index:u32)->Result<Arc<ObjectDefinition>>{
        let slot=match index{22222=>0,22227=>1,22257=>2,_=>anyhow::bail!("unexpected air explosion: {index}")};
        let cell=&self.explosions[slot];
        if let Some(def)=cell.get(){return Ok(def.clone());}
        let def=Arc::new(ObjectDefinition::load(pvf,index)?);
        Ok(cell.get_or_init(||def).clone())
    }
    /// 67C680、682802 只按对应 OBJ 的 [etc motion] 下标加载主层与附加层。
    pub(crate) fn load(
        a: &Archive,
        sd: &dnf_pvf::sd::Document,
        drop: &ObjectDefinition,
        factory: &ObjectDefinition,
    ) -> Result<Self> {
        let load = |def: &ObjectDefinition| {
            def.document
                .motions
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    AttachedClip::load(a, &def.owner, name, 0, match i {4|5=>2,7=>-1,_=>1})
                })
                .collect::<Result<Vec<_>>>()
        };
        // 7CD6BB 为 ETC2 之外单独加载的 +3070，6CC184 由类型一选择普通的落点提示。
        let red=EffectClip::load(a,"monster/gunner/robot/rx78_ani/dropred.ani")?;
        let drop = load(drop)?;
        let factory = load(factory)?;
        ensure!(
            drop.len() >= 2 && factory.len() >= 8,
            "incomplete mechanic motion table"
        );
        Ok(Self {
            drop,
            drop_red: AttachedClip {path:red.path.into(),clip:red.clip,frame:0,layer:1},
            drop_warning: Arc::new(EffectClip::load(a,"passiveobject/common/animation/magictargetwarning.ani")?),
            factory,
            term: sd.int("sf create term")?,
            after: sd.int("sf create after delay")?,
            create_z: sd.int("sf create z offset")?,
            exp_velocity:sd.int("sf exp velocity")?,
            velocity:sd.int("sf velocity")?,
            target_rate:sd.int("sf target rate")?,
            attack_term:sd.int("sf attack term")?,
            angle:sd.int("sf bullet vertical angle")?,
            gun:Default::default(),
            explosions:Default::default(),
        })
    }
}

pub(crate) struct Flight {
    pub(crate) index: u16,
    pub(crate) level: u8,
    pub(crate) position: [i32; 3],
    pub(crate) right: bool,
    pub(crate) parent: u32,
    pub(crate) range: [i32; 2],
}

pub(crate) struct Field {
    settings: Arc<Settings>,
    phase: Phase,
    origin: [i32; 3],
    right: bool,
    born: i32,
    started: i32,
    timer: IntervalTimer,
    level: u8,
    pub(crate) pending: Vec<Flight>,
    kind: Kind,
}
enum Kind {
    Drop {
        weights: [u8; 4],
        size: [i32; 2],
        rows: i32,
        slots: Vec<i32>,
        special_count: i32,
        received: Cell<(i32, i32)>,
        term: i32,
    },
    Factory {
        hp: i32,
        life: i32,
        cap: i32,
        range: [i32; 2],
        cooldown: i32,
        live: i32,
    },
}
impl Field {
    /// 682493 区分会补充僚机的 22255 和投放完即回收的 22223。
    pub(crate) fn factory(&self) -> bool {
        matches!(self.kind, Kind::Factory { .. })
    }
    /// 6829FA 只在正常到期的状态五向仍登记的拦截机下发终结指令。
    pub(crate) fn dispatching(&self)->bool { self.factory() && self.phase == Phase::Dispatch }
    /// 统计直接来源与工厂都相同且仍在场的拦截机，已退场槽位允许后续再生。
    pub(crate) fn live(&mut self, count: i32) {
        if let Kind::Factory { live, .. } = &mut self.kind {
            *live = count;
        }
    }
    /// 观察席按当前存活数核对补员，不在一次初始发射后永久拒收。
    pub(crate) fn free(&self, count: i32) -> bool {
        matches!(self.kind,Kind::Factory{cap,..} if count<cap)
    }
    /// 67C419、67C487 在单行、单枚时跳过除法，左右仅翻转 X。两轴各有独立的 21 档散布。
    fn point(&self, slot: i32) -> [i32; 3] {
        let [x, y, _] = self.origin;
        match &self.kind {
            Kind::Drop {
                size: [width, height],
                rows,
                ..
            } => {
                let count = self.timer.getEventMaxCount();
                let dx = if count >= 2 {
                    width * slot / (count - 1)
                } else {
                    0
                } - 100;
                let dy = if *rows >= 2 {
                    height * (slot % rows) / (rows - 1) - height / 2
                } else {
                    0
                };
                [x + if self.right { dx } else { -dx }, y + dy, 400]
            }
            Kind::Factory { .. } => [x, y + 1, self.settings.create_z],
        }
    }

    /// 67CB52 先抽特殊机器人的不重复槽位，已有槽位顺延循环，再由 67C280 按四个权重决定模板。
    pub(crate) fn choose(&mut self, draw: &mut impl FnMut() -> u32) {
        if let Kind::Drop {
            slots,
            special_count,
            ..
        } = &mut self.kind
        {
            let count = self.timer.getEventMaxCount();
            for _ in 0..*special_count {
                let mut slot = (draw() % count as u32) as i32;
                while slots.contains(&slot) {
                    slot = (slot + 1) % count;
                }
                slots.push(slot);
            }
        }
    }
    /// 67C437、67C4B5 的两次随机数先于权重抽样。观察端从 16h 取回位置和模板。
    fn launch(&mut self, parent: u32, slot: i32, draw: &mut impl FnMut() -> u32) {
        let mut position = self.point(slot);
        let (index, range) = match &mut self.kind {
            Kind::Drop { weights, slots, .. } => {
                let noise = (draw() % 21) as i32 - 10;
                position[0] += if self.right { noise } else { -noise };
                position[1] += (draw() % 21) as i32 - 10;
                let mut index = 60013;
                if slots.contains(&slot) {
                    let mut pick = draw() % weights.iter().copied().map(u32::from).sum::<u32>();
                    for (j, &weight) in weights.iter().enumerate() {
                        if pick < u32::from(weight) {
                            index = 60014 + j as u16;
                            break;
                        }
                        pick -= u32::from(weight);
                    }
                }
                (index, [0; 2])
            }
            Kind::Factory { range, live, .. } => {
                *live += 1;
                (60025, *range)
            }
        };
        self.pending.push(Flight {
            index,
            level: self.level,
            position,
            right: self.right,
            parent,
            range,
        });
    }

    /// 观察席以队列顺序、散布、等级和权重核对 16h，交付成功后才推进计数。
    pub(crate) fn accept(
        &self,
        index: u16,
        pos: [i32; 3],
        level: u8,
        right: bool,
        commit: bool,
    ) -> Option<[i32; 2]> {
        if level != self.level || right != self.right {
            return None;
        }
        match &self.kind {
            Kind::Drop {
                weights,
                special_count,
                received,
                ..
            } => {
                let (next, used) = received.get();
                let special = index != 60013;
                if !(60013..=60017).contains(&index)
                    || special && (used >= *special_count || weights[(index - 60014) as usize] == 0)
                {
                    return None;
                }
                let slot = (next..self.timer.getEventMaxCount()).find(|i| {
                    let [x, y, z] = self.point(*i);
                    (pos[0] - x).abs() <= 10 && (pos[1] - y).abs() <= 10 && pos[2] == z
                })?;
                if commit {
                    received.set((slot + 1, used + i32::from(special)));
                }
                Some([0; 2])
            }
            Kind::Factory { range, .. } => {
                if index != 60025 || self.point(0) != pos || matches!(self.phase, Phase::Dispatch | Phase::Destroyed) {
                    return None;
                }
                Some(*range)
            }
        }
    }
}

impl PassiveObject {
    /// 67C810、682580 分别解码 12、13 字节，使用无符号宽高与有符号的攻击修正。
    pub(crate) fn install_mechanic_air(
        &mut self,
        settings: Arc<Settings>,
        index: u16,
        parameter: i32,
        data: &[u8],
        now: i32,
    ) -> Result<()> {
        let word = |i: usize| i32::from(u16::from_le_bytes([data[i], data[i + 1]]));
        self.attack_enabled = false;
        let (level, timer, kind) = match index {
            DROP if data.len() == 12 => {
                let count = i32::from(data[8]);
                let special_count = i32::from(data[9]);
                ensure!(
                    parameter > 0
                        && count > 0
                        && special_count <= count
                        && (special_count == 0 || data[..4].iter().any(|&v| v != 0)),
                    "invalid drop distribution"
                );
                self.class_sound("DROPSHIP_PASSING");
                (
                    data[10],
                    IntervalTimer::new(parameter, count, false, true),
                    Kind::Drop {
                        weights: data[..4].try_into()?,
                        size: [word(4), word(6)],
                        rows: data[11].into(),
                        special_count,
                        slots: vec![],
                        received: Cell::new((0, 0)),
                        term: parameter,
                    },
                )
            }
            FACTORY if data.len() == 13 => {
                self.hp = Some(parameter);
                self.damage_box_enabled = true;
                self.attack
                    .as_mut()
                    .context("missing SparrowFactoryExp attack")?
                    .damage_bonus = i16::from_le_bytes([data[11], data[12]]).into();
                self.factory_motion(&settings.factory, 2, 3, now)?;
                (
                    word(9).try_into()?,
                    IntervalTimer::new(settings.term, data[2].into(), false, true),
                    Kind::Factory {
                        hp: parameter,
                        life: word(7),
                        cap: data[2].into(),
                        range: [word(3), word(5)],
                        cooldown: word(0),
                        live: 0,
                    },
                )
            }
            _ => anyhow::bail!("invalid mechanical object parameters"),
        };
        self.mechanic_air = Some(Box::new(Field {
            settings,
            phase: Phase::Appearing,
            origin: self.position(),
            right: self.motion.right,
            born: now,
            started: now,
            timer,
            level,
            pending: vec![],
            kind,
        }));
        if self.native_controls() {
            self.mechanic_air.as_mut().unwrap().choose(&mut || {
                crate::random::next_time_random(None, &mut self.random, &mut || now as u32)
            });
        }
        Ok(())
    }

    /// 682802、682902、682943 的主体与附层分开挂接，附层不追加攻击。
    fn factory_motion(
        &mut self,
        table: &[AttachedClip],
        body: usize,
        layer: usize,
        now: i32,
    ) -> Result<()> {
        self.install_motion(
            table[body].path.clone(),
            Some(table[body].clip.clone()),
            now,
        )?;
        self.attached.push(table[layer].start(now, 0.)?);
        Ok(())
    }

    /// 6829BC、682A95 同样在 Z 加 40 处登记视觉发射器。ATK 只有正常到期才启用。
    fn factory_debris(&mut self){
        self.outputs.push((self.id,self.position(),self.motion.right,Command::Particle(
            "passiveobject/character/gunner/particle/sparrowfactorydestroy.ptl".into(),[0,0,40])));
        self.class_sound("ANTIGRAVITY_EXP");
    }

    /// 68254E 从实例的创建参数读耐久上限，HP 为零时进入状态六，不触发正常寿命结束的攻击。
    pub(super) fn factory_hp(&self) -> Option<i32> {
        match &self.mechanic_air.as_ref()?.kind {
            Kind::Factory { hp, .. } => Some(*hp),
            _ => None,
        }
    }

    /// 67C5A0、682340 的动画门和 B2FAA0 计时。控制端每次更新至多投放一架，观察席只更新动画。
    pub(crate) fn update_air_field(
        &mut self,
        now: i32,
        draw: &mut impl FnMut() -> u32,
    ) -> Result<()> {
        let Some(mut f) = self.mechanic_air.take() else {
            return Ok(());
        };
        let finished = self.animation.as_ref().is_some_and(|a| IsEnd(a));
        let mut release = false;
        let controls = self.native_controls();
        match &mut f.kind {
            Kind::Drop { term, size, .. } => {
                if f.phase == Phase::Appearing && finished {
                    let clip = &f.settings.drop[0];
                    self.install_motion(clip.path.clone(), Some(clip.clip.clone()), now)?;
                    f.phase = Phase::Active;
                    f.started = now;
                }
                if matches!(f.phase, Phase::Active | Phase::Waiting) {
                    let elapsed = now.wrapping_sub(f.started);
                    let duration = (f.timer.getEventMaxCount() - 1) * *term / 3;
                    let dx = if duration > 0 {
                        size[0] as f32 * elapsed as f32 / duration as f32
                    } else {
                        size[0] as f32
                    };
                    self.motion.position[0] = f.origin[0] as f32 + if f.right { dx } else { -dx };
                    if f.phase == Phase::Active && dx >= size[0] as f32 {
                        let clip = &f.settings.drop[1];
                        self.install_motion(clip.path.clone(), Some(clip.clip.clone()), now)?;
                        f.phase = Phase::Waiting;
                    }
                    if elapsed >= 500 {
                        release = f.timer.isOnEvent(elapsed - 500);
                    }
                }
            }
            Kind::Factory {
                life,
                cap,
                cooldown,
                live,
                ..
            } => {
                let clips = &f.settings.factory;
                let age = now.wrapping_sub(f.born);
                if self.hp.is_some_and(|x| x <= 0) && !matches!(f.phase, Phase::Dispatch | Phase::Destroyed) {
                    self.factory_debris();
                    self.stop_motion_sound();
                    if controls {
                        self.destroy()?;
                    }
                    f.phase = Phase::Destroyed;
                } else if f.phase == Phase::Appearing && finished
                    || f.phase == Phase::Waiting
                        && age < *life - 2000
                        && now.wrapping_sub(f.started) >= *cooldown
                        && *live < *cap
                {
                    let count = if f.phase == Phase::Appearing { *cap } else { 1 };
                    if f.phase==Phase::Appearing {self.factory_motion(clips, 0, 1, now)?;}
                    let effect = clips[4].start(now, 0.)?;
                    let delay = GetFrameStartTime(&effect.clock, 3);
                    self.attached.push(effect);
                    f.phase = Phase::Active;
                    f.started = now;
                    f.timer.setParameter(f.settings.term, count, false, true);
                    f.timer.resetInstant(now.wrapping_add(delay));
                    self.play_motion_sound(10000, "SPARROW_CREATE_LOOP");
                } else if f.phase == Phase::Active {
                    release = f.timer.isOnEvent(now);
                    if f.timer.count() == f.timer.getEventMaxCount()
                        && f.timer
                            .getLastEventTime()
                            .is_some_and(|t| now.wrapping_sub(t) >= f.settings.after)
                    {
                        self.stop_motion_sound();
                        self.attached.retain(|a|a.path!=clips[4].path);
                        self.attached.push(clips[5].start(now,0.)?);
                        f.phase = Phase::Waiting;
                    }
                } else if f.phase == Phase::Waiting && age >= *life {
                    self.factory_motion(clips, 6, 7, now)?;
                    self.factory_debris();
                    self.attack_enabled = true;
                    self.damage_box_enabled = false;
                    f.phase = Phase::Dispatch;
                } else if f.phase == Phase::Dispatch && finished && controls {
                    self.destroy()?;
                }
            }
        }
        if release && controls {
            f.launch(self.id, f.timer.count() - 1, draw);
        }
        self.mechanic_air = Some(f);
        Ok(())
    }
    /// 67C657 最后一只已交付给 4FAB70 后才注销投放器。
    pub(crate) fn finish_air_delivery(&mut self) -> Result<()> {
        if self.mechanic_air.as_ref().is_some_and(|f| {
            matches!(f.kind, Kind::Drop { .. })
                && f.timer.count() == f.timer.getEventMaxCount()
                && f.pending.is_empty()
        }) && self.native_controls()
        {
            self.destroy()?;
        }
        Ok(())
    }
}

impl PassiveObject {
    /// 5F7BE6 写机枪固定伤害；6826D0 写拦截机攻击倍率，68226A、6822EE 只给弹体附加一层。
    pub(crate) fn install_air_bullet(&mut self, parameter: i32, gail_force: bool, now: i32) -> Result<()> {
        let atk = self
            .attack
            .as_mut()
            .context("missing air projectile attack")?;
        match &self.definition.class {
            factory::Class::CNTempesterGunBullet(etc) => {
                SetCurrentAttackPower(atk, parameter as f32);
                // 5F7CB0 在挂接直接来源时查机体 +3008，只有狂风经 +FC 选择 ETC 0。
                if gail_force {
                    self.install_motion(etc.path.clone(), Some(etc.clip.clone()), now)?;
                }
            }
            factory::Class::CNSparrowBullet(layer) => {
                SetCurrentAttackBonusRate(atk, parameter);
                let [yaw, pitch, _] = self.motion.spawn.rotation;
                self.attached
                    .push(layer.start(now, crate::particle::screen_rotation([yaw, pitch]))?);
            }
            _ => anyhow::bail!("unexpected air shot"),
        }
        Ok(())
    }
}
