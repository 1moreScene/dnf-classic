//! 94500B 将 15 的附加字节交给构造类。宽度、符号和可选尾部由各类读取函数决定。
use super::*;
use crate::attack::AttackActiveStatus;
use factory::Class;

#[derive(Default)]
pub(super) struct Parameters {
    temporary: Option<super::temporary::Parameters>,
    scale: Option<f32>,
    fire_percent: Option<u16>,
    excluded: Option<Identity>,
    interval: Option<i32>,
    previous: Option<i32>,
    bonus: Option<i32>,
    power: Option<i32>,
    fixed: Option<u32>,
    status: Option<AttackActiveStatus>,
    stuck: Option<f32>,
}

impl Parameters {
    /// 5F52C0、650F00、6B8AE0 在读取前区分无数据和有效前缀，半个字段不能作为完整参数。
    pub(super) fn parse(def: &ObjectDefinition, data: &[u8]) -> Result<Self> {
        let mut p = Self::default();
        if data.is_empty() {
            return Ok(p);
        }
        let mut r = dnf_protocol::Reader::new(data);
        match &def.class {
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
            // 639C50、5FC1B0 从首个 WORD 取缩放百分比，ADDAC0 同时更新图像和判定框。
            Class::AshenForkSub | Class::StandAloneWave => p.scale = Some(f32::from(r.u16()?) * 0.01),
            // 5FD490 的眩晕参数按 float、WORD、DWORD 顺序写入第一个槽。
            // 5FC2ED、5FC3B3 首字段已在 789523 除过百分比，不能再走 Void 的换算。
            Class::GoreCross | Class::HopSmashSub(_) => {
                if matches!(def.class,Class::GoreCross){p.fixed=Some(r.u32()?);}
                let probability=f32::from_bits(r.u32()?);
                ensure!(probability.is_finite(), "invalid bleeding probability");
                p.status=Some(AttackActiveStatus{
                    status:11,probability,level:i32::from(r.u16()?),duration:r.u32()? as i32,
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
                    status: 3,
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
                    p.explosion_tail(&mut r)?;
                }
            }
            _ => anyhow::bail!("unexpected additional data for OBJ {}", def.index),
        }
        r.finish()?;
        Ok(p)
    }
    /// 6B8C7C…6B9004 直接覆盖第一个状态槽。18 保留原值并跳过八字节。
    fn explosion_tail(&mut self, r: &mut dnf_protocol::Reader<'_>) -> Result<()> {
        let status = i32::from(r.u8()?);
        if status == 18 {
            r.take(8)?;
        } else {
            let probability = f32::from_bits(r.u32()?);
            let level = f32::from_bits(r.u32()?);
            ensure!(
                probability.is_finite() && level.is_finite(),
                "invalid explosion status"
            );
            let duration = r.u32()? as i32;
            let parameters = if status == 9 {
                vec![
                    r.u32()? as i32,
                    r.u32()? as i32,
                    i32::from(r.u8()?),
                    r.u32()? as i32,
                ]
            } else {
                // 6B8EA8 的四次写入后继续落入 6B8F8B，43A310 清空向量再写下一项。
                if status == 4 {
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
            ensure!(r.u8()? == 0, "unsupported explosion immediate hit");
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
        if self.jol.is_some() || layer == 100 && self.fairy().is_some()
            || matches!(self.definition.class, Class::AshenForkSub | Class::HopSmashSub(_) | Class::GrandWave(_) | Class::Hellbenter(..))
            || layer == 1 && matches!(self.definition.class, Class::Void)
        {
            self.body_scale()
        } else {
            self.attached_scale(layer)
        }
    }

    /// 650F5B、6510A8 在每次清空历史后仍排除预先登记的受击者。
    pub fn excludes_target(&self, id: Identity) -> bool {
        self.additional.excluded == Some(id) || self.kalla_excludes(id)
            || self.shock_excludes(id)
            || self.rasa_binding().is_some_and(|(target,_)|id!=target)
    }

    /// 本机和副本共用安装顺序。失败时不允许保留已改写的攻击框。
    pub fn apply_creation_data(&mut self, data: &[u8]) -> Result<()> {
        self.install_parameters(Parameters::parse(&self.definition, data)?)
    }

    /// AD7B20 和 AD7C00 的实例倍率同步应用到显示及两类碰撞框。
    pub(crate) fn scale_motion(&mut self,scale:f32)->Result<()>{
        self.install_parameters(Parameters{scale:Some(scale),..Default::default()})
    }

    /// 5F5398 先用已安装的伤害加成反算攻击力。ADDBEB、ADDC08 同时缩放两类框。
    pub(super) fn install_parameters(&mut self, mut p: Parameters) -> Result<()> {
        if let Some(fixed)=p.fixed {
            self.attack.get_or_insert_with(Default::default).damage=fixed as f32;
        }
        if let Some(power) = p.power {
            let divisor = 100i32.wrapping_add(self.attack.as_ref().map_or(0, |a| a.damage_bonus));
            let value = power
                .wrapping_mul(100)
                .checked_div(divisor)
                .context("invalid Void damage divisor")?;
            self.attack.get_or_insert_with(Default::default).damage = value as f32;
        }
        if let Some(bonus) = p.bonus {
            self.attack
                .get_or_insert_with(Default::default)
                .damage_bonus = bonus;
        }
        if let Some(status) = p.status.take() {
            self.attack
                .get_or_insert_with(Default::default)
                .active_status[0] = status;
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
        self.additional = p;
        Ok(())
    }
}
