//! CNEmp、CNEmpLightningHit、CNEmpBombSub 与 CNEmpBombExp 共用 610710 工厂和 15h 的直接父物件。
/// 663910、665427 的电磁场、放电及终结由同一母体通知。
const EMP_FALLING: u8 = crate::passive_object::state::FIRST_CUSTOM;
pub(super) const EMP_FIELD: u8 = 3;
const EMP_DISCHARGE: u8 = 4;
pub(super) const EMP_END: u8 = 5;

use crate::global::animation::{AnimationSetPause, GetFrameStartTime, IsEnd};
use crate::global::object::GetZPos;
use super::*;
use crate::interval_timer::IntervalTimer;
use factory::Class;
mod graphics;
mod peer;
pub(super) use graphics::Debris;

pub(super) struct Resources {
    clips: Vec<AttachedClip>,
    thunder: [EffectClip; 3],
    electric: [EffectClip; 8],
    floor: EffectClip,
    particle: String,
    children: [Arc<ObjectDefinition>; 3],
}

pub(super) struct Explosion {
    clips: Vec<AttachedClip>,
    sparks: [EffectClip; 2],
    tails: Arc<Vec<(EffectClip, i32)>>,
}

/// 663650、663910 与 663D80 按 [etc motion] 槽取动画；同一层号可同时装入多个实例。
fn clips(
    a: &Archive,
    owner: &str,
    d: &PassiveObjectDocument,
    count: usize,
) -> Result<Vec<AttachedClip>> {
    ensure!(d.motions.len() >= count, "incomplete EMP motions");
    d.motions[..count]
        .iter()
        .map(|name| AttachedClip::load(a, owner, name, 0, 0))
        .collect()
}

macro_rules! emp_clip {
    ($a:expr,$name:literal) => {
        EffectClip::load(
            $a,
            concat!(
                "passiveobject/character/gunner/animation/empstorm/",
                $name,
                ".ani"
            ),
        )?
    };
}

impl Resources {
    /// 602630 → 663650。下落速度和加速度由原 OBJ 决定；子对象分别查询原登记表。
    pub(super) fn load(a: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Box<Self>> {
        ensure!(d.int_data.len() >= 2, "missing CNEmp motion data");
        Ok(Box::new(Self {
            clips: clips(a, owner, d, 40)?,
            particle: relative(owner, "Particle/EmpStormExp.ptl")?,
            thunder: [
                emp_clip!(a, "emp_thunder1"),
                emp_clip!(a, "emp_thunder2"),
                emp_clip!(a, "emp_thunder3"),
            ],
            electric: [
                emp_clip!(a, "elec_dodge1"),
                emp_clip!(a, "elec_dodge2"),
                emp_clip!(a, "elec_dodge3"),
                emp_clip!(a, "elec_dodge4"),
                emp_clip!(a, "elec_dodge5"),
                emp_clip!(a, "elec_dodge6"),
                emp_clip!(a, "elec_dodge7"),
                emp_clip!(a, "elec_dodge8"),
            ],
            floor: emp_clip!(a, "elec_floor_dodge"),
            children: [
                Arc::new(ObjectDefinition::load(a, 22279)?),
                Arc::new(ObjectDefinition::load(a, 22280)?),
                Arc::new(ObjectDefinition::load(a, 22281)?),
            ],
        }))
    }
}

impl Explosion {
    /// 663D80 的爆炸附层和 664420 的四段 CNDrawTail 互不承担碰撞。
    pub(super) fn load(a: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Box<Self>> {
        Ok(Box::new(Self {
            clips: clips(a, owner, d, 10)?,
            sparks: [
                emp_clip!(a, "exp_big_spark_dodge"),
                emp_clip!(a, "exp_small_spark_dodge"),
            ],
            tails: Arc::new(vec![
                (emp_clip!(a, "stone_tail1"), 30),
                (emp_clip!(a, "stone_tail2"), 20),
                (emp_clip!(a, "stone_tail3"), 10),
                (emp_clip!(a, "stone_tail4"), 10),
            ]),
        }))
    }
}

pub(super) struct Storm {
    damage: [f32; 4],
    limit: u8,
    interval: u16,
    duration: u16,
    field: IntervalTimer,
    discharge: IntervalTimer,
    flicker: IntervalTimer,
    flash: IntervalTimer,
    release: Option<i32>,
    light: Option<i32>,
    bolt: Option<Identity>,
    created: [bool; 3],
    landing_shake: bool,
    active: bool,
    frame: Option<usize>,
    zoom: bool,
}

impl Storm {
    /// 664030 依次保存 +880、+884、+888、+88C、+8C4、+8E4、+8E6、+890，禁止对调说明中的列序。
    pub(super) fn read(r: &mut dnf_protocol::Reader<'_>) -> Result<Box<Self>> {
        let mut damage = [0.; 4];
        for value in &mut damage {
            *value = f32::from_bits(r.u32()?);
            ensure!(value.is_finite(), "invalid CNEmp damage");
        }
        let delay = i32::from(r.u16()?);
        Ok(Box::new(Self {
            damage,
            limit: r.u8()?,
            interval: r.u16()?,
            duration: r.u16()?,
            field: IntervalTimer::new(delay, 1, true, false),
            discharge: IntervalTimer::new(180, 16, true, false),
            flicker: IntervalTimer::new(10, -1, true, false),
            flash: IntervalTimer::new(150, -1, true, false),
            release: None,
            light: None,
            bolt: None,
            created: [false; 3],
            landing_shake: false,
            active: false,
            frame: None,
            zoom: false,
        }))
    }
}

impl PassiveObject {
    /// 663650 暂停主动画和 ETC 1，663CB0、663D80、665C00 分别把创建参数写入各自的 ATK。
    pub(super) fn start_emp(&mut self) -> Result<()> {
        let def = self.definition.clone();
        let now = self.last;
        match &def.class {
            Class::CNEmp(res) => {
                self.received_state = Some(EMP_FALLING);
                self.vanish_on_collision = false;
                self.animation
                    .as_mut()
                    .context("missing CNEmp body")?
                    .SetPause(true, now)?;
                for (slot, layer) in [(0, 10), (30, 11), (1, 20)] {
                    self.emp_layer(&res.clips[slot], layer, 0, None, false, now)?;
                }
                AnimationSetPause(&mut self.attached.last_mut().unwrap().clock, true, now)?;
                self.class_sound("EMPSTORM_READY");
                return Ok(());
            }
            Class::CNEmpBombSub(sub) => self.emp_layer(sub, 1, 0, None, false, now)?,
            Class::CNEmpBombExp(exp) => {
                self.class_sound("ATRIGGER_FIN");
                for (i, layer) in [1, -1, -2, -3, 2, 3, 4, 5, 6, 7].into_iter().enumerate() {
                    self.emp_layer(
                        &exp.clips[i],
                        layer,
                        if i == 4 { -104 } else { 0 },
                        (i >= 7).then_some(1),
                        true,
                        now,
                    )?;
                }
            }
            Class::CNEmpLightningHit(_) => {}
            _ => return Ok(()),
        }
        self.attack.as_mut().context("missing EMP ATK")?.damage = self.level as f32;
        Ok(())
    }

    /// 664140…6641C5 的 +1A4 只覆盖自身固定伤害，两个运动字段取所属 OBJ 的前两列。
    pub(super) fn install_emp(&mut self, storm: &Storm) -> Result<()> {
        self.attack.as_mut().context("missing CNEmp attack")?.damage = storm.damage[0];
        let ints = &self.definition.document.int_data;
        self.motion.velocity[2] = ints[0] as f32;
        self.z_acceleration = Some(ints[1]);
        Ok(())
    }

    /// 663760、664396 以实际创建的 CNEmpLightningHit 身份构造附着，不按施法者寻找最近对象。
    pub fn emp_lightning(&self) -> Option<(Identity, u8, u16, u16)> {
        let storm = self.additional.emp.as_ref()?;
        Some((storm.bolt?, storm.limit, storm.interval, storm.duration))
    }

    /// 942C54 只让预期的后继状态进入 663910，同一阶段重复包不能重置声组或时钟。
    pub(crate) fn accepts_emp_state(&self, state: u8) -> bool {
        self.additional.emp.is_some()
            && matches!(
                (self.received_state, state),
                (Some(EMP_FALLING), EMP_FIELD) | (Some(EMP_FIELD), EMP_DISCHARGE) | (Some(EMP_DISCHARGE), EMP_END)
            )
    }

    /// 663910 原状态按 2、3、4、5 顺序转换，收包不能重复装入电磁场或重复启动时钟。
    pub(super) fn emp_state(&mut self, state: u8, now: i32) -> Result<bool> {
        let def = self.definition.clone();
        let Class::CNEmp(res) = &def.class else {
            return Ok(false);
        };
        ensure!(self.accepts_emp_state(state), "invalid CNEmp state");
        self.received_state = Some(state);
        match state {
            EMP_FIELD => {
                self.emp_ground();
                self.class_sound("WC_SPIKE_CRASH");
                self.play_motion_sound(10000, "EMPSTORM_LOOP");
                for i in 3..=22 {
                    self.emp_layer(&res.clips[i], 30, 0, None, false, now)?;
                }
                for i in 35..=39 {
                    self.emp_layer(&res.clips[i], i as i32, 0, None, true, now)?;
                }
                let body = self.animation.as_mut().context("missing CNEmp body")?;
                AnimationSetPause(body, false, now)?;
                body.sample_elapsed(GetFrameStartTime(body, 1), now)?;
                if let Some(upper) = AttachedAnimation::layer_animation_mut(&mut self.attached, 20) {
                    AnimationSetPause(upper, false, now)?;
                }
                self.emp_layer(&res.clips[23], 22, 0, None, true, now)?;
                for (i, layer, flip) in [
                    (24, -1, 1),
                    (25, 40, 1),
                    (26, -1, 1),
                    (27, 40, 1),
                    (28, 24, 3),
                ] {
                    self.emp_layer(&res.clips[i], layer, -80, Some(flip), true, now)?;
                }
                self.emp_layer(&res.clips[29], 25, -80, None, true, now)?;
            }
            EMP_DISCHARGE => {
                self.additional.emp.as_mut().unwrap().release = Some(now);
                for (i, layer) in [(31, 1), (32, 3), (33, 2)] {
                    self.emp_layer(&res.clips[i], layer, -103, None, false, now)?;
                }
            }
            EMP_END => self.stop_motion_sound(),
            _ => unreachable!(),
        }
        Ok(true)
    }

    /// 664B0C…664B54 以高度三十判着地，普通三轴物理归零，接收端即使提前收到 05 也不再继续下落。
    fn emp_ground(&mut self) {
        self.motion.position[2] = 0.;
        self.motion.velocity[2] = 0.;
        self.z_acceleration = Some(0);
    }

    /// 664AD0、663D40、664720、665B60 各自使用原状态或主体结束标记，只有创建者提交后继和销毁。
    pub(super) fn advance_emp(
        &mut self,
        now: i32,
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<bool> {
        let def = self.definition.clone();
        let controls = self.native_controls();
        match &def.class {
            Class::CNEmp(res) if self.additional.emp.is_some() => match self.received_state {
                Some(EMP_FALLING) if GetZPos(self) <= 30 => {
                    self.emp_ground();
                    if controls {
                        self.request_action(ActionTarget::Custom(1), now)?;
                    }
                }
                Some(EMP_FIELD) => {
                    self.emp_field(res, now, effects)?;
                    if self.additional.emp.as_mut().unwrap().field.isOnEvent(now) && controls {
                        self.request_action(ActionTarget::Custom(2), now)?;
                    }
                }
                Some(EMP_DISCHARGE) => {
                    if self.emp_discharge(res, now, effects)? && controls {
                        self.request_action(ActionTarget::Custom(3), now)?;
                    }
                }
                Some(EMP_END) => {
                    if !self.class_emitted {
                        self.class_emitted = true;
                        self.motion_path = None;
                        self.animation = None;
                        self.attached.clear();
                        self.outputs.push((
                            self.id,
                            self.position(),
                            self.motion.right,
                            Command::IndexedParticle(
                                res.particle.clone(),
                                "Character/Gunner/Effect/EmpStorm/emp_part.img".into(),
                            ),
                        ));
                    }
                    if controls {
                        self.destroy()?;
                    }
                }
                _ => {}
            },
            Class::CNEmpLightningHit(_) => {
                if let Some(timer) = &mut self.additional.emp_timer
                    && timer.isOnEvent(now)
                    && controls
                {
                    self.destroy()?;
                }
            }
            Class::CNEmpBombSub(_) => {
                if controls && self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
                    self.destroy()?;
                }
            }
            Class::CNEmpBombExp(exp) => {
                if self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
                    if controls {
                        self.destroy()?;
                    }
                } else {
                    self.emp_sparks(exp, now, effects)?;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

#[cfg(test)]
#[path = "at_spitfire_emp/at_spitfire_emp_test.rs"]
mod tests;
