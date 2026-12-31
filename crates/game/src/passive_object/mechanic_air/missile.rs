//! 5F7EB0 → 6849E0 → 684080 → 684200。飞行、本体触碰和爆炸共用一份 22225 实例。
use crate::global::animation::{IsEnd, SetfRotateAngle};
use crate::global::attack::SetCurrentAttackPower;
use crate::global::object::GetZPos;
use super::*;
use crate::{
    numeric::truncate_i32,
    random::{interpolate_curve, interpolate_range},
};
use dnf_protocol::peer::{ObjectMessage, SetStatePacket};

pub(in crate::passive_object) struct Resources {
    clips: Vec<AttachedClip>,
    explosion: AttackInfo,
}
impl Resources {
    /// 684247、68427C 取空中或地面的一对 ANI，6842A0 从 ETC ATK 取唯一爆炸攻击。
    pub(in crate::passive_object) fn load(
        pvf: &Archive,
        owner: &str,
        d: &PassiveObjectDocument,
    ) -> Result<Box<Self>> {
        let clips = d
            .motions
            .iter()
            .map(|n| AttachedClip::load(pvf, owner, n, 0, -1))
            .collect::<Result<Vec<_>>>()?;
        ensure!(clips.len() >= 5, "missing Tempester missile motions");
        let name = d
            .attacks
            .first()
            .context("missing Tempester missile explosion")?;
        let explosion = ResourceCheck::default()
            .attack(pvf, &relative(owner, name)?)?
            .context("missing Tempester explosion ATK")?;
        Ok(Box::new(Self { clips, explosion }))
    }
}

pub(in crate::passive_object) struct ArcFlight {
    origin: [i32; 3],
    via: [i32; 3],
    target: [i32; 3],
    apex: [i32; 3],
    angles: [f32; 2],
    right: bool,
}
impl ArcFlight {
    /// 68430A 首先判断水平距离与本次发射的第四个 WORD。近距、折返和远距的两段时钟不同。
    fn new(origin: [i32; 3], target: [i32; 3], range: i32, mut right: bool) -> Self {
        let [x, y, z] = origin;
        let [tx, ty, tz] = target;
        let dx = tx - x;
        let behind = if right { dx < 0 } else { dx > 0 };
        let projected = ty - y - tz + z;
        let (mx, apex, wrap_first) = if dx.abs() < range {
            let vx = if right { dx } else { -dx };
            let mx = if behind { tx } else { x } + if right { -100 } else { 100 };
            if vx < projected {
                (mx, [500, 0, 350], true)
            } else {
                (mx, [350, 0, 500], false)
            }
        } else if dx.abs() < 350 {
            right ^= behind;
            let mx = tx + if right { 100 } else { -100 };
            if dx.abs() > -projected {
                (mx, [550, 0, 400], false)
            } else {
                (mx, [400, 0, 550], true)
            }
        } else {
            right ^= behind;
            ((x + tx) / 2, [0, 0, 350], false)
        };
        let via = [mx, (y + ty) / 2, z.max(tz) + 100];
        let angle = |a: [i32; 3], b: [i32; 3]| {
            let dz = (b[2] - a[2]) - (b[1] - a[1]);
            let dx = if right { b[0] - a[0] } else { a[0] - b[0] };
            crate::global::math::Atan2(f64::from(dz), f64::from(dx)) as f32
        };
        let mut angles = [angle(origin, via), angle(via, target)];
        // D4A974 的单精度表项是 6.28。两段角度绕回也使用原字面精度。
        let turn = f32::from_bits(0x40c8_f5c3);
        if wrap_first && angles[1] < angles[0] {
            angles[0] -= turn;
        } else if !wrap_first && angles[1] > angles[0] {
            angles[1] -= turn;
        }
        Self {
            origin,
            via,
            target,
            apex,
            angles,
            right,
        }
    }
    /// 6846E6…684854。三个分量分别调用 BC7400 或 BC7430，角度的曲线在两轴时间的平均值处分段。
    fn sample(&self, age: i32) -> ([i32; 3], f32) {
        let point = std::array::from_fn(|i| {
            let a = self.origin[i] as f32;
            let b = self.via[i] as f32;
            let c = self.target[i] as f32;
            let t = self.apex[i];
            truncate_i32(if t == 0 {
                interpolate_range(a, c, age, 700)
            } else if age <= t {
                interpolate_curve(a, b, age, t, true)
            } else {
                interpolate_curve(b, c, age - t, 700 - t, false)
            })
        });
        let [a, b] = self.angles;
        let mid = (a + b) * 0.5;
        let t = if self.apex[0] == 0 {
            self.apex[2]
        } else {
            (self.apex[0] + self.apex[2]) / 2
        };
        let theta = if age <= t {
            interpolate_curve(a, mid, age, t, false)
        } else {
            interpolate_curve(mid, b, age - t, 700 - t, true)
        };
        (point, theta as f32)
    }
}
impl PassiveObject {
    /// 6840B1 的四个坐标字段均零扩展。6841DB 只在女机械的来源下切换 ETC4 弹体。
    pub(crate) fn install_air_missile(
        &mut self,
        data: &[u8; 8],
        female: bool,
        now: i32,
    ) -> Result<()> {
        let def = self.definition.clone();
        let factory::Class::CNTempesterMissile(res) = &def.class else {
            anyhow::bail!("unexpected missile class")
        };
        let [tx, ty, tz, range] =
            std::array::from_fn(|i| u16::from_le_bytes([data[2 * i], data[2 * i + 1]]) as i32);
        let flight = ArcFlight::new(self.position(), [tx, ty, tz], range, self.motion.right);
        if female {
            let c = &res.clips[4];
            self.install_motion(c.path.clone(), Some(c.clip.clone()), now)?;
        }
        self.motion.right = flight.right;
        self.received_state = Some(2);
        self.additional.tempester = Some(Box::new(flight));
        Ok(())
    }
    /// 68485A、6848F6 和 684917。控制端投递过渡状态或 17h，观察端只推进轨迹。
    pub(in crate::passive_object) fn update_air_missile(&mut self, now: i32) -> Result<()> {
        if self.received_state == Some(3) {
            if self.native_controls() && self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
                self.destroy()?;
            }
            return Ok(());
        }
        let age = now.wrapping_sub(self.motion.spawn.at);
        let flight = self
            .additional
            .tempester
            .as_ref()
            .context("missing Tempester flight")?;
        let (pos, angle) = flight.sample(age);
        self.motion.position = pos.map(|v| v as f32);
        if let Some(ani) = self.animation.as_mut() {
            SetfRotateAngle(ani, angle);
        }
        if age >= 700 {
            self.air_missile_contact(now)?;
        }
        Ok(())
    }
    /// 684930 的命中同样在通用 STUCK 判断前进入状态三。收到 05 前，观察端不自行切换。
    pub(in crate::passive_object) fn air_missile_contact(&mut self, now: i32) -> Result<()> {
        if self.received_state != Some(2) || !self.native_controls() {
            return Ok(());
        }
        let args = [i32::from(GetZPos(self) <= 40)];
        self.air_missile_state(3, &args, now)?;
        if let Some([network_id, object_id]) = self.network_identity() {
            self.messages.push(
                ObjectMessage::State(SetStatePacket {
                    network_id,
                    object_id,
                    state: 3,
                    arguments: args.to_vec(),
                })
                .message()?,
            );
        }
        Ok(())
    }
    /// 684231…6842CC 的地面标志切换双层 ANI 和一次 ETC ATK，不生成额外攻击对象。
    pub(in crate::passive_object) fn air_missile_state(
        &mut self,
        state: u8,
        args: &[i32],
        now: i32,
    ) -> Result<()> {
        ensure!(
            self.received_state == Some(2) && state == 3 && matches!(args, [0 | 1]),
            "invalid Tempester missile state"
        );
        let def = self.definition.clone();
        let factory::Class::CNTempesterMissile(res) = &def.class else {
            anyhow::bail!("unexpected missile class")
        };
        let i = if args[0] == 1 {
            self.motion.position[2] = 0.;
            2
        } else {
            0
        };
        let c = &res.clips[i];
        self.install_motion(c.path.clone(), Some(c.clip.clone()), now)?;
        self.attached.push(res.clips[i + 1].start(now, 0.)?);
        let mut atk = res.explosion.clone();
        SetCurrentAttackPower(&mut atk, self.level as f32);
        self.attack = Some(atk);
        self.attack_enabled = true;
        self.history.reset_for_attack();
        self.pending_impact = false;
        self.received_state = Some(3);
        Ok(())
    }
}

/// 与 6842F7 和 6846DC 的十二组实测逐项比较。奇数横距在 68453C 按世界坐标取整，左右角度会略有差异。
#[test]
fn gunner_mechanic_air_missile() -> Result<()> {
    let data: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../docs/pvf-script/evidence/gunner-mechanic-air.json"
    ))?;
    let cases = data["missiles"]
        .as_array()
        .context("missing missile evidence")?;
    assert_eq!(cases.len(), 12);
    for case in cases {
        let right = case["right"].as_bool().unwrap();
        let target: [i32; 3] = serde_json::from_value(case["target"].clone())?;
        let flight = ArcFlight::new([700, 320, 80], target, 120, right);
        assert_eq!(serde_json::to_value(flight.via)?, case["via"]);
        assert_eq!(serde_json::to_value(flight.apex)?, case["apex"]);
        let samples: Vec<[i64; 5]> = serde_json::from_value(case["samples"].clone())?;
        for [t, x, y, z, rotation] in samples {
            let (pos, angle) = flight.sample(t as i32);
            let reference = f32::from_bits(rotation as u32);
            assert_eq!(pos.map(i64::from), [x, y, z], "t={t} {target:?} {right}");
            assert!(
                (angle - reference).abs() < 0.00001,
                "t={t} {target:?} {right} {angle} {reference}"
            );
        }
        assert_eq!(flight.sample(0).0, flight.origin);
        assert_eq!(flight.sample(700).0, target);
        assert!(flight.sample(350).0[2] > flight.origin[2]);
    }
    Ok(())
}
