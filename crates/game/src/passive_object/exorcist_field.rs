//! 76620C、778749 的 15h 定点对象，受体和父子关系由每个物件自己维护。
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill};
use super::*;
use crate::{
    character::{
        equipment_effects::{AuraActor, AuraChanges, AuraSource, CNRDAuraModule},
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
    },
    combat::target_kind::TargetKind,
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket, passive_network};
use dnf_pvf::equipment::{ChangeStatus, ItemAura};

mod baekho;
mod field;
mod hyunmoo;
use baekho::BaekHo;
pub(crate) use baekho::Node;
pub(super) use baekho::Orb;
use hyunmoo::HyunMoo;
pub(crate) use hyunmoo::HyunMooTargets;

#[cfg(test)]
mod tests;

const OPPRESSION: u16 = 24010;
const THUNDER: u16 = 24011;
const HYUNMOO: u16 = 24019;
const BAEKHO: u16 = 24020;
const BOLT: u16 = 24013;
const ORB: u16 = 24021;

struct Delivery {
    packet: StationaryObjectPacket<0>,
    bytes: Vec<u8>,
}

pub(crate) struct PriestFields {
    sources: BTreeMap<u16, Arc<Resources>>,
    expected: Option<i32>,
}

struct Resources {
    def: Arc<ObjectDefinition>,
    clips: Vec<Option<AttachedClip>>,
    offset: i32,
    child: Option<Arc<ObjectDefinition>>,
    orb: Option<Arc<baekho::OrbResources>>,
    sd: Arc<dnf_pvf::sd::Document>,
    particle: Option<Arc<ParticleDocument>>,
    warning: Option<MonsterWarning>,
}

impl PriestFields {
    /// 75C197 的技能检查和 778A0B 的实际放置读取同一个偏移。
    pub(crate) fn baekho_x(&self) -> i32 {
        self.sources[&BAEKHO].offset
    }

    /// 4F2E70、5C42C0、5E0940 各有独立宽度。状态一从当时的有效等级取值。
    fn delivery(
        &self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        skill: i32,
    ) -> Result<Delivery> {
        let s = GetSkill(&r.skills, skill)
            .filter(|s| s.level > 0)
            .context("missing Priest field skill")?;
        let m = &mut env.modifier;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let mut bytes = Vec::new();
        let word = |out: &mut Vec<u8>, v: i32| out.extend((v as u16).to_le_bytes());
        let (index, parameter, direction) = match skill {
            39 => {
                word(&mut bytes, GetIntData(s, 1, Some(m)));
                bytes.extend(GetLevelData(s, 4, s.level, Some(m)).to_le_bytes());
                for c in 1..=3 {
                    word(&mut bytes, GetLevelData(s, c, s.level, Some(m)));
                }
                for c in 2..=4 {
                    bytes.push(GetIntData(s, c, Some(m)) as u8);
                }
                (
                    OPPRESSION,
                    GetLevelData(s, 0, s.level, Some(m)),
                    ObjectDirection::Neutral,
                )
            }
            40 => {
                word(&mut bytes, GetIntData(s, 1, Some(m)));
                bytes.extend(GetLevelData(s, 3, s.level, Some(m)).to_le_bytes());
                for c in 2..=3 {
                    word(&mut bytes, GetIntData(s, c, Some(m)));
                }
                word(
                    &mut bytes,
                    GetAttackBonusRate(s, 1, Some(m)).wrapping_sub(100),
                );
                bytes.push(GetLevelData(s, 2, s.level, Some(m)) as u8);
                (THUNDER, GetLevelData(s, 0, s.level, Some(m)), right.into())
            }
            69 => {
                for c in 1..=5 {
                    word(&mut bytes, GetIntData(s, c, Some(m)));
                }
                for c in 6..=10 {
                    bytes.push(GetIntData(s, c, Some(m)) as u8);
                }
                bytes.push((GetIntData(s, 11, Some(m)) / 3) as u8);
                bytes.extend(GetLevelData(s, 0, s.level, Some(m)).to_le_bytes());
                for c in [1, 3] {
                    word(&mut bytes, GetLevelData(s, c, s.level, Some(m)));
                }
                for c in [4, 5] {
                    let base = GetLevelData(s, c, s.level, Some(m)) as f32;
                    let value =
                        crate::numeric::truncate_i32(f64::from(base) * r.attributes.scaling(1));
                    bytes.extend(value.to_le_bytes());
                }
                (
                    HYUNMOO,
                    GetLevelData(s, 2, s.level, Some(m)),
                    ObjectDirection::Neutral,
                )
            }
            70 => {
                for c in 2..=5 {
                    word(&mut bytes, GetIntData(s, c, Some(m)));
                }
                bytes.push(GetIntData(s, 6, Some(m)) as u8);
                for c in 7..=13 {
                    word(&mut bytes, GetIntData(s, c, Some(m)));
                }
                bytes.extend(GetLevelData(s, 0, s.level, Some(m)).to_le_bytes());
                word(&mut bytes, GetLevelData(s, 2, s.level, Some(m)));
                bytes.extend(
                    GetAttackBonusRate(s, 3, Some(m))
                        .wrapping_sub(100)
                        .to_le_bytes(),
                );
                (
                    BAEKHO,
                    GetLevelData(s, 1, s.level, Some(m)),
                    ObjectDirection::Neutral,
                )
            }
            _ => anyhow::bail!("invalid Priest field skill"),
        };
        let offset = self.sources[&index].offset;
        let mut pos = r.position();
        pos[0] += if right { offset } else { -offset };
        Ok(Delivery {
            packet: StationaryObjectPacket {
                index,
                parameter,
                direction,
                position: pos.map(|v| v as i16),
                owner: r.network_identity,
                identity: [u16::MAX; 2],
                data: [],
            },
            bytes,
        })
    }

    /// 615B13、615B4F、615CE5、615D1F 以各自的 OBJ 动作表预读，空槽不移动下标。
    pub(crate) fn load(a: &Archive) -> Result<Self> {
        let sd = Arc::new(dnf_pvf::sd::Document::parse(
            &a.read("data/skill/priest.sd")?,
        )?);
        let mut sources = BTreeMap::new();
        for (index, key, child) in [
            (OPPRESSION, "ot create x offset", None),
            (THUNDER, "tt create x offset", Some(BOLT)),
            (HYUNMOO, "hm x offset", None),
            (BAEKHO, "bh x offset", Some(ORB)),
        ] {
            let def = Arc::new(ObjectDefinition::load(a, index.into())?);
            let clips = def
                .document
                .motions
                .iter()
                .map(|name| {
                    if name.is_empty() {
                        Ok(None)
                    } else {
                        AttachedClip::load(a, &def.owner, name, 0, 0).map(Some)
                    }
                })
                .collect::<Result<Vec<_>>>()?;
            let particle = if index == BAEKHO {
                Some(load_motion(
                    a,
                    &relative(&def.owner, "Particle/BaekHo.ptl")?,
                )?)
            } else {
                None
            };
            let warning = if index == THUNDER {
                Some(MonsterWarning::load(
                    a,
                    &[0, 0, 0, 1].map(crate::action::Number::Fixed),
                )?)
            } else {
                None
            };
            let child = child
                .map(|i| ObjectDefinition::load(a, i.into()).map(Arc::new))
                .transpose()?;
            let orb = if index == BAEKHO {
                Some(baekho::OrbResources::load(
                    a,
                    child.as_deref().context("missing BaekHoThunder")?,
                    &sd,
                )?)
            } else {
                None
            };
            sources.insert(
                index,
                Arc::new(Resources {
                    def,
                    clips,
                    warning,
                    offset: sd.int(key)?,
                    sd: sd.clone(),
                    particle,
                    child,
                    orb,
                }),
            );
        }
        Ok(Self {
            sources,
            expected: None,
        })
    }

    /// 771CDF 的第二段进入即允许接收 15h，动画第二帧晚到不能再授予第二次创建许可。
    pub(crate) fn expect_talisman(&mut self, r: &CharacterRuntime, skill: i32) {
        self.expected = (!IsMyControlObject(r) && matches!(skill, 39 | 40)).then_some(skill);
    }

    /// 施放者在出手点请求创建，式神在双方同一个 [1] 施法状态提交。
    pub(crate) fn cast(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        skill: i32,
    ) -> Result<()> {
        if !IsMyControlObject(r) {
            if matches!(skill, 69 | 70) {
                self.expected = Some(skill);
            }
            return Ok(());
        }
        let d = self.delivery(r, env, skill)?;
        if w.permits_creation(
            r.network_identity.map(Key::Character),
            d.packet.index.into(),
        ) {
            self.create(w, d, r.resources.now_ms, true)?;
        }
        Ok(())
    }

    /// 离房后不能把上次施放的消息补入下个房间。
    pub(crate) fn reset(&mut self) {
        self.expected = None;
    }

    /// 94500B 先解完整附加区，再注册物件。控制端和接收端进入相同的状态二。
    fn create(&self, w: &mut ObjectWorld, d: Delivery, now: i32, control: bool) -> Result<()> {
        let res = self.sources[&d.packet.index].clone();
        let instance = Field::read(res.clone(), &d, now)?;
        crate::global::projectile::SendCreatePassiveObjectPacket(w, res.def.clone(), d.packet, d.bytes, now, control, |o, _| {
            o.hp = Some(instance.max_hp);
            o.attack_enabled = false;
            o.additional.priest_field = Some(Box::new(instance));
            o.priest_state(2, &[], now)
        })?;
        Ok(())
    }
}

impl PassiveObject {
    /// 物件耐久采用生成时解出的上限，不由后续装备变化重置。
    pub(super) fn priest_hp(&self) -> Option<i32> {
        Some(self.additional.priest_field.as_ref()?.max_hp)
    }
    /// 场景只通过原范围模块更新成员，附加行由对应的对象回调处理。
    pub(super) fn priest_aura(&self) -> Option<&CNRDAuraModule> {
        Some(&self.additional.priest_field.as_ref()?.aura)
    }
}

impl PlayerCharacter {
    /// 944CEE 核实施法者、控制席和创建参数，位置使用控制端量化值，禁止重放。
    pub fn receive_priest_field(&mut self, body: &[u8], seat: u8, now: i32) -> Result<bool> {
        if IsMyControlObject(&self.runtime) {
            return Ok(false);
        }
        let Some(ex) = self.exorcist.as_mut() else {
            return Ok(false);
        };
        let fields = &mut ex.fields;
        // 4FA5CA 的预警子件额外附带单位比例，不能交给无附加选项的普通定点解码器。
        if dnf_protocol::peer::PassiveObjectHeader::decode(body)
            .is_ok_and(|header| header.index == BOLT)
        {
            use dnf_protocol::peer::WarningChild;
            let Ok(shot @ WarningChild::Stationary(_)) = WarningChild::decode(body) else {
                return Ok(false);
            };
            let WarningChild::Stationary(p) = &shot else {
                unreachable!()
            };
            if p.identity[0] != passive_network(seat) || p.identity[1] == u16::MAX {
                return Ok(false);
            }
            return self.objects.receive_warning_child(&shot, now);
        }
        let Ok((p, data)) = StationaryObjectPacket::<0>::decode_stationary_data(body) else {
            return Ok(false);
        };
        if p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.owner.is_none()
            || self
                .objects
                .instances
                .iter()
                .any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        if p.index == warning::MAGIC_TARGET_WARNING as u16 {
            return self.objects.receive_talisman_warning(p, data, now);
        }
        if self.runtime.hp.dead {
            return Ok(false);
        }
        let Some(skill) = fields.expected else {
            return Ok(false);
        };
        let Ok(d) = fields.delivery(&self.runtime, &mut self.skill_environment, skill) else {
            return Ok(false);
        };
        if p.owner != self.runtime.network_identity
            || !p.matches_creation(&d.packet)
            || data != d.bytes
        {
            return Ok(false);
        }
        fields.create(
            &mut self.objects,
            Delivery {
                packet: p,
                bytes: data.to_vec(),
            },
            now,
            false,
        )?;
        fields.reset();
        Ok(true)
    }
}

pub(super) struct Field {
    res: Arc<Resources>,
    max_hp: i32,
    duration: i32,
    phase_at: i32,
    mode: Mode,
    pending: Vec<[i32; 3]>,
    looping: bool,
    slots: Vec<usize>,
    aura: CNRDAuraModule,
}

enum Mode {
    Oppression {
        rates: [i32; 3],
        changes: [ChangeStatus; 3],
    },
    Thunder {
        timer: crate::interval_timer::IntervalTimer,
        delay: i32,
        bonus: i32,
        limit: usize,
        remaining: usize,
    },
    HyunMoo(HyunMoo),
    BaekHo(BaekHo),
}

/// 能力行种类及百分比位来自对应的范围附加回调。
fn change(kind: i32, percent: bool, value: f32) -> ChangeStatus {
    crate::global::status::CreateChangeStatus(kind, percent, value)
}

impl Field {
    /// 6A2E00、6AA590、6A40E0 共用直径转半径的分支，主参数分别为时长或耐久。
    fn read(res: Arc<Resources>, d: &Delivery, now: i32) -> Result<Self> {
        let mut reader = dnf_protocol::Reader::new(&d.bytes);
        let radius = i32::from(reader.u16()?) / 2;
        let parameter = d.packet.parameter;
        let (max_hp, duration, mode, first) = match d.packet.index {
            OPPRESSION => {
                let hp = reader.u32()? as i32;
                let changes = [
                    change(11, true, -(f32::from(reader.u16()?) * 0.1)),
                    change(8, true, -(f32::from(reader.u16()?) * 0.1)),
                    change(33, false, f32::from(reader.u16()?) * 0.1),
                ];
                let rates = [reader.u8()?, reader.u8()?, reader.u8()?].map(i32::from);
                let first = changes[0].clone();
                (hp, parameter, Mode::Oppression { rates, changes }, first)
            }
            THUNDER => {
                let hp = reader.u32()? as i32;
                let interval = i32::from(reader.u16()?);
                let delay = i32::from(reader.u16()?);
                let bonus = i32::from(reader.u16()? as i16);
                let limit = usize::from(reader.u8()?);
                (
                    hp,
                    parameter,
                    Mode::Thunder {
                        timer: crate::interval_timer::IntervalTimer::new(interval, -1, false, true),
                        delay,
                        bonus,
                        limit,
                        remaining: limit,
                    },
                    change(0, false, 0.),
                )
            }
            HYUNMOO => HyunMoo::read(&mut reader, parameter)?,
            BAEKHO => BaekHo::read(&mut reader, parameter)?,
            _ => anyhow::bail!("invalid Priest field index"),
        };
        reader.finish()?;
        let aura = CNRDAuraModule::new(
            ItemAura {
                change: first,
                radius,
            },
            None,
            Some(now.wrapping_add(duration)),
        );
        Ok(Self {
            res,
            max_hp,
            duration,
            phase_at: now,
            mode,
            aura,
            pending: Vec::new(),
            looping: false,
            slots: Vec::new(),
        })
    }
}
