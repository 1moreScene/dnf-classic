//! 94500B 将 15 的附加字节交给构造类。宽度、符号和可选尾部由各类读取函数决定。
use crate::character::active_status::ActiveStatus;
use crate::global::attack::{GetCurrentAttackBonusRate, SetCurrentAttackPower};
use super::*;
use crate::attack::AttackActiveStatus;
use factory::Class;

/// 51DB91 对原已登记、当前不在场的身份通知 +168，双方复用相同离场条件。
pub(super) fn target_departed(old: &[Candidate], next: &[Candidate], id: Identity) -> bool {
    let matches = |c: &Candidate| {
        c.network == Some(id)
            || matches!(c.key, Key::Monster(key) | Key::Character(key) if key == id)
    };
    old.iter().any(matches) && !next.iter().any(matches)
}

#[derive(Default)]
pub(super) struct Parameters {
    /// B28F52 仅修改已登记实例的最大与当前生命，不回写技能参数。
    pub(super) registered_max_hp: Option<i32>,
    pub(super) thrown_weapon:Option<Box<super::exorcist_weapon::Throw>>,
    pub(super) priest_magic: Option<Box<super::exorcist_magic::MagicInstance>>,
    pub(super) priest_field:Option<Box<super::exorcist_field::Field>>,
    pub(super) baekho_orb:Option<Box<super::exorcist_field::Orb>>,
    pub(super) grasp: Option<Box<super::priest_area::Grasp>>,
    pub(super) twin: Option<Box<super::at_ranger::Flight>>,
    pub(super) rose:Option<Box<super::spitfire_squad_rose::Team>>,
    pub(super) rose_diameter:Option<u16>,
    pub(super) g0: Option<Box<super::at_mechanic::Instance>>,
    pub(super) tempester: Option<Box<super::mechanic_air::missile::ArcFlight>>,
    pub(super) g0_feedback: Option<super::at_mechanic_feedback::Feedback>,
    pub(super) emp: Option<Box<at_spitfire_emp::Storm>>,
    pub(super) emp_timer: Option<Box<crate::interval_timer::IntervalTimer>>,
    pub(super) emp_origin: Option<[i32;3]>,
    pub(super) emp_zoom: Option<[i32;3]>,
    pub(super) gaebolg: Option<Box<super::mechanic_gaebolg::Instance>>,
    pub(super) cross_shoot:Option<Box<super::spitfire_squad::CrossShoot>>,
    pub(super) fighter_hits: Option<super::fighter::HitGroup>,
    pub(super) extruder: Option<Box<super::launcher_extruder::State>>,
    pub(super) typhoon: Option<Box<super::grappler::Storm>>,
    pub(super) throw_body:Option<Box<super::grappler::ThrowBody>>,
    pub(super) spike:Option<Box<super::grappler::Blast>>,
    /// 5F53C0 的跨席 0E 只允许本攻击周期内 13h 已通知过的目标。
    pub(super) void_hits: Option<Box<std::collections::BTreeSet<Identity>>>,
    pub(super) field:Option<Box<super::fighter::EnergyField>>,
    collision_history:Option<Arc<std::sync::Mutex<HitHistory>>>,
    pub(super) flower: Option<Box<super::nen_flower::Blast>>,
    pub(super) dragon_heading:Option<u8>,
    pub(super) nen: Option<Box<super::nen_guard::Instance>>,
    pub(super) energy: Option<Box<super::fighter::EnergyParameters>>,
    pub(super) sniping_female: bool,
    pub(super) flashed: bool,
    pub(super) c4:Option<Box<super::spitfire_tactical::c4::Attachment>>,
    pub(super) aim:Option<Box<super::spitfire_tactical::niel::Aim>>,
    pub(super) mine:Option<Box<super::spitfire_tactical::Mine>>,
    pub(super) gseries:Option<Box<super::mechanic_gseries::Instance>>,
    pub(super) napalm: Option<Box<super::spitfire_napalm::Bomb>>,
    pub(super) grenade: Option<Box<super::grenade::Parameters>>,
    temporary: Option<super::temporary::Parameters>,
    immediate: Option<Box<(CNTemporaryHitData, bool)>>,
    pub(super) scale: Option<f32>,
    fire_percent: Option<u16>,
    excluded: Option<Identity>,
    excluded_targets: Option<Box<[Identity]>>,
    interval: Option<i32>,
    previous: Option<i32>,
    bonus: Option<i32>,
    lift_up: Option<i32>,
    damage: Option<f32>,
    power: Option<i32>,
    status: Option<AttackActiveStatus>,
    stuck: Option<f32>,
}

impl Parameters {
    /// 5F52C0、650F00、6B8AE0 在读取前区分无数据和有效前缀，半个字段不能作为完整参数。
    pub(super) fn parse(def: &ObjectDefinition, data: &[u8]) -> Result<Self> {
        let mut p = Self::default();
        if data.is_empty() {
            ensure!(!matches!(def.class, Class::TwinBlade(_)), "missing TwinGunblade data");
            ensure!(!matches!(def.class, Class::CNVeiledCut), "missing VeiledCut data");
            return Ok(p);
        }
        let mut r = dnf_protocol::Reader::new(data);
        match &def.class {
            Class::TwinBlade(b) => p.twin=Some(b.read(&mut r)?),
            Class::CNExtruder(_) => p.extruder=Some(super::launcher_extruder::State::read(&mut r)?),
            Class::CNEmp(_) => p.emp=Some(at_spitfire_emp::Storm::read(&mut r)?),
            Class::CNEmpLightningHit(_) => p.emp_timer=Some(Box::new(
                crate::interval_timer::IntervalTimer::new(i32::from(r.u16()?),1,true,false))),
            Class::CNEmpBombExp(_) => {
                let mut origin=[0;3];
                for coord in &mut origin {
                    let v=f32::from_bits(r.u32()?);
                    ensure!(v.is_finite(),"invalid CNEmpBombExp origin");
                    *coord=crate::numeric::truncate_i32(f64::from(v));
                }
                p.emp_origin=Some(origin);
            }
            // 64D850 顺序为单精度概率、有符号等级和毫秒数，各四字节。
            Class::CNBlockBusterSub(..) => {
                let probability=f32::from_bits(r.u32()?);
                ensure!(probability.is_finite(),"invalid BlockBusterSub probability");
                p.status=Some(AttackActiveStatus{
                    status:ActiveStatus::Stun as i32,
                    probability,level:r.u32()? as i32,duration:r.u32()? as i32,parameters:vec![],
                });
            }
            Class::CNNenFlowerBlast(_) => {
                p.flower=Some(super::nen_flower::Blast::read(&mut r)?);
            }
            // 654DF4…654E4C 的附加区只有五字节，命中次数和防御随源物件一起释放。
            Class::CNSpiralNen(_) => {
                let remaining = r.u8()?;
                p.start_interval(i32::from(r.u16()?));
                let defense = r.u16()?;
                p.nen = Some(Box::new(super::nen_guard::Instance::Spiral { remaining, defense, tail: Default::default() }));
            }
            Class::CNEnergyBall(_) => {
                let data=super::fighter::EnergyParameters::read(&mut r)?;
                p.scale=Some(data.scale);
                p.energy=Some(data);
            }
            Class::CNGraspHandOfAnger => {
                p.grasp=Some(Box::new(super::priest_area::Grasp::read(&mut r)?));
            }
            // 6AE610…6AE7B7 的有符号百分比及无符号伤害、浮空力和图形直径。
            Class::CNRisingArea => {
                p.bonus = Some(i32::from(r.u16()? as i16));
                p.damage = Some(r.u32()? as f32);
                p.lift_up = Some(i32::from(r.u16()?));
                p.scale = Some(f32::from(r.u16()?) * 0.005);
            }
            // D7781C +374 → 64E0D0。空数据仍供怪物使用，角色写 BYTE、FLOAT、WORD、WORD。
            Class::CNEarthBreak => {
                let percent = r.u8()?;
                let amount = f32::from_bits(r.u32()?);
                ensure!(amount.is_finite(), "invalid CNEarthBreak damage");
                if percent == 1 {
                    p.bonus = Some(crate::numeric::truncate_i32(f64::from(amount)));
                } else {
                    p.damage = Some(amount);
                }
                p.scale = Some(f32::from(r.u16()?) * 0.01);
                p.lift_up = Some(i32::from(r.u16()?));
            }
            // 67570D、67572E 仅缩放 ETC 1 起的爆炸图层，飞行和滚动保持原尺寸。
            Class::CNGaebolgPunch(_) => p.gaebolg=Some(super::mechanic_gaebolg::Instance::read(&mut r)?),
            Class::GSeries(_) => p.gseries=Some(super::mechanic_gseries::Instance::read(def.index,&mut r)?),
            Class::CNNapalmBomb(resources) => {
                let n=super::spitfire_napalm::Bomb::read(&mut r)?;
                p.scale=Some(n.scale());
                p.napalm=Some(n);
                // 67D271…67D3AE 按 +898 选择 FLOAT、WORD、DWORD 的眩晕尾部。
                if resources.photon {p.status=Some(super::spitfire_tactical::read_stun(&mut r)?);}
            }
            Class::CNNapalmBombExplosion(_) => p.scale=Some(f32::from(r.u16()?) * (1./174.)),
            Class::CNGrenade(_) => p.grenade=Some(super::grenade::Parameters::read(&mut r)?),
            Class::CNC4Remote(_) => p.c4=Some(super::spitfire_tactical::c4::Attachment::read(&mut r)?),
            Class::CNNielSnipingScope(_) => p.aim=Some(super::spitfire_tactical::niel::Aim::read(&mut r)?),
            Class::CNNielSnipingHit(_) => p.status=Some(super::spitfire_tactical::read_stun(&mut r)?),
            Class::CNFlashMine(_) => p.mine=Some(super::spitfire_tactical::Mine::read(&mut r)?),
            Class::CNBlackRoseManager(_) => p.rose=Some(super::spitfire_squad_rose::Team::read(&mut r)?),
            Class::CNBlackRoseBulletShotGun => p.status=Some(super::spitfire_tactical::read_stun(&mut r)?),
            Class::CNBlackRoseBulletGrenade(_) => p.rose_diameter=Some(r.u16()?),
            Class::CNCrossShoot => p.cross_shoot=Some(Box::new(super::spitfire_squad::CrossShoot::read(&mut r)?)),
            Class::TemporaryHit => p.temporary=Some(super::temporary::Parameters::read(&mut r)?),
            Class::Void => {
                p.interval = Some(i32::from(r.u16()?));
                if data.len() > 2 {
                    p.scale = Some(f32::from(r.u16()?) * 0.001);
                }
                if data.len() > 4 {
                    p.power = Some(r.u32()? as i32);
                }
            }
            // 5F81D4…5F81FA 从 WORD 读取直径，D6ADC4 的单精度常数仅作用于主体。
            Class::QuakeArea => p.scale = Some(f32::from(r.u16()?) * (1. / 280.)),
            // 639C50、5FC1B0 从首个 WORD 取缩放百分比，ADDAC0 同时更新图像和判定框。
            Class::AshenForkSub | Class::StandAloneWave => p.scale = Some(f32::from(r.u16()?) * 0.01),
            // 5FD490 的眩晕参数按 float、WORD、DWORD 顺序写入第一个槽。
            // 5FC2ED、5FC3B3 首字段已在 789523 除过百分比，不能再走 Void 的换算。
            // 603B60 的 CNVeiledCut 直接读相同的十四字节出血资料，无伤害前缀与缩放尾部。
            Class::GoreCross | Class::HopSmashSub(_) | Class::CNVeiledCut => {
                if matches!(def.class,Class::GoreCross){p.damage=Some(r.u32()? as f32);}
                let probability=f32::from_bits(r.u32()?);
                ensure!(probability.is_finite(), "invalid bleeding probability");
                p.status=Some(AttackActiveStatus{
                    status:ActiveStatus::Bleeding as i32,
                    probability,level:i32::from(r.u16()?),duration:r.u32()? as i32,
                    parameters:vec![r.u32()? as i32],
                });
                if matches!(def.class,Class::HopSmashSub(_)){
                    p.scale=Some(f32::from(r.u16()?)*(1./292.));
                }
            }
            Class::GuardWave => {
                let probability = f32::from_bits(r.u32()?);
                ensure!(probability.is_finite(), "invalid guard wave probability");
                p.status = Some(AttackActiveStatus {
                    status: ActiveStatus::Stun as i32,
                    probability,
                    level: i32::from(r.u16()?),
                    duration: r.u32()? as i32,
                    parameters: Vec::new(),
                });
            }
            // 603020 → 4FEC00 把产生冲击波的目标登记到命中历史。
            Class::BluntMasterySub => p.excluded = Some([r.u16()?, r.u16()?]),
            Class::MountSub(_) => {
                p.excluded = Some([r.u16()?, r.u16()?]);
                p.scale = Some(f32::from(r.u16()? as i16) * 0.01);
            }
            Class::FireExplosion(_) => {
                let percent = r.u16()?;
                p.fire_percent = Some(percent);
                p.scale = Some(f32::from(percent) * 0.01);
                if data.len() > 2 {
                    p.bonus = Some(i32::from(r.u16()? as i16));
                }
                if data.len() > 4 {
                    let short=matches!((def.index,data.len()),(30550,27)|(30551,21));
                    p.explosion_tail(&mut r,short)?;
                }
            }
            _ => anyhow::bail!("unexpected additional data for OBJ {}", def.index),
        }
        r.finish()?;
        Ok(p)
    }
    /// 6B8C7C…6B9004 直接覆盖第一个状态槽。18 保留原值并跳过八字节。
    fn explosion_tail(&mut self, r: &mut dnf_protocol::Reader<'_>,short:bool) -> Result<()> {
        let status = i32::from(r.u8()?);
        if status == dnf_pvf::active_status::NONE {
            r.take(8)?;
        } else {
            let probability = f32::from_bits(r.u32()?);
            let level = f32::from_bits(r.u32()?);
            ensure!(
                probability.is_finite() && level.is_finite(),
                "invalid explosion status"
            );
            let duration = r.u32()? as i32;
            let parameters = if status == ActiveStatus::Burn as i32 {
                vec![
                    r.u32()? as i32,
                    r.u32()? as i32,
                    i32::from(r.u8()?),
                    // 8298D4 的献祭载荷最后一项只写一字节。
                    if short {i32::from(r.u8()?)}else{r.u32()? as i32},
                ]
            } else {
                // 6B8EA8 的四次写入后继续落入 6B8F8B，43A310 清空向量再写下一项。
                if status == ActiveStatus::Curse as i32 && !short {
                    r.u32()?;
                }
                vec![r.u32()? as i32]
            };
            self.status = Some(AttackActiveStatus {
                status,
                probability,
                level: crate::numeric::truncate_i32(level.into()),
                duration,
                parameters,
            });
        }
        if r.finish().is_err() {
            // 6B9025 → 46F2F0 对 +108 的 STUCK 做加法。
            let delta = f32::from_bits(r.u32()?);
            ensure!(delta.is_finite(), "invalid explosion STUCK");
            self.stuck = Some(delta);
        }
        if r.finish().is_err() {
            if r.u8()? != 0 {
                let hit = CNTemporaryHitData::decode(r.take(18)?)?;
                let reaction = r.finish().is_ok() || r.u8()? != 0;
                self.immediate = Some(Box::new((hit, reaction)));
            }
            if r.finish().is_err() {
                // 6B914C 的 +1B0 与 650F74 共用目标排除入口。
                let id = [r.u16()?, r.u16()?];
                self.excluded = (id[0] != u16::MAX).then_some(id);
            }
        }
        Ok(())
    }

    /// B2FA40 使用延后首发的计时器，首次检查前不消耗间隔。
    pub(super) fn start_interval(&mut self, interval: i32) {
        self.interval = Some(interval);
        self.previous = None;
    }

    /// B2FAA0 首次检查记时。到期只增加一次间隔，长帧不会丢掉下一次应触发的重置。
    pub(super) fn reset_due(&mut self, now: i32) -> bool {
        let Some(interval) = self.interval else {
            return false;
        };
        let previous = self.previous.get_or_insert(now);
        let next = previous.wrapping_add(interval);
        if now.wrapping_sub(next) < 0 {
            return false;
        }
        *previous = next;
        true
    }
}

impl PassiveObject {
    /// 4FEC00 的 +1D4 返回碰撞归属。多个攻击实例仍各用自己的盒、声音和伤害，只有命中历史共用。
    pub(crate) fn bind_collision_history(&mut self,history:Arc<std::sync::Mutex<HitHistory>>){
        self.additional.collision_history=Some(history);
    }

    /// 只对确实有外部归属的实例取共享容器，普通对象沿用原借用路径。
    pub fn with_collision_history<T>(&self,query:impl FnOnce(&HitHistory)->T)->T{
        match &self.additional.collision_history{
            Some(shared)=>query(&shared.lock().unwrap_or_else(|e|e.into_inner())),
            None=>query(&self.history)
        }
    }

    /// 4FECE0 对最终归属登记目标。写入与重置都经同一入口，释放所有节后容器自动回收。
    pub fn with_collision_history_mut<T>(&mut self,update:impl FnOnce(&mut HitHistory)->T)->T{
        match &self.additional.collision_history{
            Some(shared)=>update(&mut shared.lock().unwrap_or_else(|e|e.into_inner())),
            None=>update(&mut self.history)
        }
    }

    /// ADDAC0 改单个实例的帧，不影响共用定义的其他物件。
    pub fn body_scale(&self) -> f32 {
        // 63EDC5..63EDF1 同时缩放罗刹的出现主体和动作 0..2，鬼神两层保持原尺寸。
        if let Class::CNEpidemicRasaCreater(_) = &self.definition.class
            && let Some(scale) = self.field_scale()
        {
            return scale;
        }
        self.additional
            .scale
            .unwrap_or_else(|| self.fairy().map_or(1., |f| f.scale()))
    }

    /// 6B8B1E 保存火焰爆炸 +898 的原始百分比，供 PTL 整数运动参数和新动画共用。
    pub(crate) fn attached_particle_percent(&self) -> Option<u16> {
        self.additional.fire_percent
    }

    /// 5F5358 对第一附层同步应用倍率，其他类仍取独立的附层倍率。
    pub fn layer_scale(&self, layer: i32) -> f32 {
        if self.jol.is_some() || matches!(self.definition.class, Class::CNDragonSpearExplosion | Class::CNWildCannonSpikeExp(_) | Class::CNSuplexCyclonSub)
            || layer == 100 && self.fairy().is_some()
            || matches!(self.definition.class, Class::CNEarthBreak | Class::CNRisingArea | Class::AshenForkSub | Class::HopSmashSub(_) | Class::GrandWave(_) | Class::Hellbenter(..))
            || layer == 1 && matches!(self.definition.class, Class::Void)
        {
            self.body_scale()
        } else {
            self.attached_scale(layer)
        }
    }

    /// 684C00、684D10 记录直接来源抓住的对象，清空命中历史后仍排除该身份。
    pub(crate) fn exclude_target(&mut self, id: Identity) {
        self.additional.excluded = Some(id);
    }
    /// 64DEE0 在创建时复制来源的直击目标列表，独立于自身每轮的碰撞历史。
    pub(crate) fn exclude_targets(&mut self, ids:&[Identity]) {
        self.additional.excluded_targets=Some(ids.into());
    }

    /// 64DE80 收到原受体离场通知后从复制表删除该身份，避免同号再入时被旧实例排除。
    pub(super) fn retire_exclusions(
        &mut self,
        old: &[crate::action::Candidate],
        next: &[crate::action::Candidate],
    ) {
        let Some(ids) = &mut self.additional.excluded_targets else {
            return;
        };
        let removed = |id: &Identity| target_departed(old, next, *id);
        if ids.iter().any(removed) {
            let kept: Vec<_> = ids.iter().copied().filter(|id| !removed(id)).collect();
            self.additional.excluded_targets = (!kept.is_empty()).then(|| kept.into_boxed_slice());
        }
    }

    /// 650F5B、6510A8 在每次清空历史后仍排除预先登记的受击者。
    pub fn excludes_target(&self, id: Identity) -> bool {
        self.single_contact.as_ref().is_some_and(|s| !s.initial && s.target != id)
            || self.additional.excluded == Some(id) || self.kalla_excludes(id)
            || self.additional.excluded_targets.as_ref().is_some_and(|targets|targets.contains(&id))
            || self.shock_excludes(id)
            || self.rasa_binding().is_some_and(|(target,_)|id!=target)
    }

    /// 4FA49B 按创建参数取第二归属。延迟交付时仍取创建时的受体，不重新选择存活对象。
    pub(crate) fn additional_creation_message(
        &self,
        packet: &dnf_protocol::peer::StationaryObjectPacket<0>,
        data: &[u8],
    ) -> dnf_protocol::nudp::PeerMessage {
        match self.c4_secondary() {
            Some(target) => packet.message_with_secondary_and_data(target, data),
            None => packet.message_with_additional_data(data),
        }
    }

    /// 本机和副本共用安装顺序。失败时不允许保留已改写的攻击框。
    pub fn apply_creation_data(&mut self, data: &[u8]) -> Result<()> {
        if matches!(self.definition.class,Class::Potion(_)) {return self.install_potion(data);}
        self.apply_creator_data(data, !self.remote)
    }

    /// 6B90FB 以实际创建端为准。首个房间快照尚未安装时，观察端仍不得主动发起直击。
    pub(crate) fn apply_creator_data(&mut self, data:&[u8], controlling:bool) -> Result<()> {
        self.install_creator_parameters(Parameters::parse(&self.definition, data)?, controlling)
    }

    /// 6B8660…6B86C4 与 641720…641740 只在指定目标的攻击副本上关闭倒地反应。
    pub(crate) fn suppress_blast_reaction(&self, target:Identity) -> bool {
        self.blast_target(target) || self.additional.immediate.as_ref()
            .is_some_and(|pair| !pair.0.reaction && pair.0.target == target)
    }

    /// AD7B20 和 AD7C00 的实例倍率同步应用到显示及两类碰撞框。
    pub(crate) fn scale_motion(&mut self,scale:f32)->Result<()>{
        self.install_parameters(Parameters{scale:Some(scale),..Default::default()})
    }

    /// 5F5398 先用已安装的伤害加成反算攻击力。ADDBEB、ADDC08 同时缩放两类框。
    pub(super) fn install_parameters(&mut self, p: Parameters) -> Result<()> {
        self.install_creator_parameters(p, !self.remote)
    }

    /// 6B90FB、6B9104 将直击资格交给控制席，属性和指定目标仍在观察端保留。
    fn install_creator_parameters(&mut self, mut p: Parameters, controlling:bool) -> Result<()> {
        // 654B95 的计时基准取首次活动时间，安装时 OBJ 的零帧可能已经先于 +374 运行。
        if matches!(self.definition.class, Class::CNSpiralNen(_)) {
            p.reset_due(self.last);
        }
        if let Some(data)=p.energy.as_deref().filter(|v|v.amount==100){
            self.start_charged_ball(data)?;
        }
        if let Some(n)=&p.napalm {n.install(self)?;}
        if matches!(self.definition.class,Class::CNNapalmBombExplosion(_)){
            self.install_napalm_explosion(p.scale.context("missing NapalmBombExplosion size")?)?;
        }
        if let Some(s)=p.emp.as_ref(){self.install_emp(s)?;}
        if let Some(damage) = p.damage {
            self.attack.get_or_insert_with(Default::default).damage = damage;
        }
        if let Some(lift_up) = p.lift_up {
            self.attack.get_or_insert_with(Default::default).lift_up = lift_up;
        }
        if let Some(power) = p.power {
            let divisor = 100i32.wrapping_add(
                self.attack
                    .as_ref()
                    .map_or(0, |a| GetCurrentAttackBonusRate(a)),
            );
            let value = crate::skill::normalized_power(divisor, power)
                .context("invalid Void damage divisor")?;
            self.attack.get_or_insert_with(Default::default).damage = value as f32;
        }
        if let Some(bonus) = p.bonus {
            self.attack
                .get_or_insert_with(Default::default)
                .damage_bonus = bonus;
        }
        if let Some(status) = p.status.take() {
            let attack = self.attack.get_or_insert_with(Default::default);
            // 603BE0、67D2C0 在三个槽里取首个空位，已满时不覆盖前面的异常。
            if matches!(self.definition.class, Class::CNVeiledCut | Class::CNNapalmBomb(_)) {
                if let Some(slot) = attack.first_empty_status() {
                    *slot = status;
                }
            } else {
                attack.active_status[0] = status;
            }
        }
        if let Some(delta) = p.stuck {
            self.attack.get_or_insert_with(Default::default).stuck += delta;
        }
        if let Some(scale) = p.scale
            && let Some(clock) = &mut self.animation
        {
            Arc::make_mut(&mut clock.clip).scale_boxes(scale);
        }
        if let Some(parameters)=p.temporary.take() {self.install_temporary(parameters)?;}
        if let Some(pair) = p.immediate.as_ref() {
            self.bind_initial_contact_flags(&pair.0, controlling, [1, i32::from(pair.1)]);
        }
        if let Some(flower) = p.flower.as_ref() {
            self.start_nen_blast(flower)?;
        }
        if matches!(
            self.definition.class,
            Class::CNBlackRoseBulletRifle | Class::CNBlackRoseBulletShotGun
        ) && let Some(attack) = &mut self.attack
        {
            SetCurrentAttackPower(attack, self.level as f32 * self.fixed_damage_scale);
        }
        if let Some(c) = p.cross_shoot.as_deref_mut() {
            c.install(self)?;
        }
        if let Some(punch) = &p.gaebolg {
            punch.install(self);
        }
        if let Some(g)=p.gseries.as_deref_mut(){self.begin_g(g)?;}
        if let Some(f) = p.twin.as_deref_mut() { f.install(self)?; }
        self.additional = p;
        self.start_scope(controlling)?;
        Ok(())
    }
}
