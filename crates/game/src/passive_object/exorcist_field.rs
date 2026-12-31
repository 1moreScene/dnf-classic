//! 76620C、778749 的 15h 定点对象，受体和父子关系由每个物件自己维护。
use dnf_pvf::equipment::change_status as stat;
use super::*;
use crate::{
    character::{
        equipment_effects::{AuraActor, AuraChanges, AuraSource, CNRDAuraModule},
        runtime::CharacterRuntime,
    },
    combat::target_kind::TargetKind,
};
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};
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
#[path = "exorcist_field/exorcist_field_test.rs"]
mod tests;

pub(crate) const OPPRESSION: u16 = 24010;
pub(crate) const THUNDER: u16 = 24011;
pub(crate) const HYUNMOO: u16 = 24019;
pub(crate) const BAEKHO: u16 = 24020;
pub(crate) const BOLT: u16 = 24013;
pub(crate) const ORB: u16 = 24021;

/// 76620C、778749 由角色直接创建的场地对象，子落雷和白虎球不经过这里。
pub(crate) fn root(index:u16)->bool {
    matches!(index,OPPRESSION | THUNDER | HYUNMOO | BAEKHO)
}

/// 预警要核对 24 字节附加区指向落雷，不能提前认领其他 48012。
pub fn priest_field_object(h:&dnf_protocol::peer::PassiveObjectHeader,body:&[u8])->bool {
    !h.moving && (root(h.index) || h.index==BOLT)
        || h.index==48012 && StationaryObjectPacket::<24>::decode_body(body)
            .is_ok_and(|p|p.data[..2]==BOLT.to_le_bytes())
        || h.moving && h.index==ORB
}

impl ObjectWorld {
    /// 5C9A10 只有存活的压制符和玄武要读目标的种类及标签。
    pub(crate) fn needs_field_target_kinds(&self)->bool {
        self.instances.iter().any(|o|!o.dead &&
            (o.definition.index==u32::from(OPPRESSION) || o.definition.index==u32::from(HYUNMOO)))
    }

    /// 预警结束前落雷符可先退场，子落雷仍按预警登记的父物件交付。
    pub fn owns_field_parent(&self,h:&dnf_protocol::peer::PassiveObjectHeader)->bool {
        self.instances.iter().any(|o|o.network_identity()==h.owner)
            || h.owner.is_some_and(|id|h.index==BOLT && self.has_warning_owner(id))
    }
}

/// 角色按技能列构造的 15h 头部与附加参数，接收端使用同一内容核对。
pub(crate) struct Delivery {
    pub(crate) packet: StationaryObjectPacket<0>,
    pub(crate) bytes: Vec<u8>,
}

/// 同一角色共用的四种场地资源，物件持有实际使用项，随各自寿命销毁。
pub(crate) struct FieldSources(BTreeMap<u16, Arc<Resources>>);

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

impl FieldSources {
    /// 白虎放置检查与四类物件的创建都按标号读取同一份 SD 偏移。
    pub(crate) fn offset(&self, index: u16) -> i32 {
        self.0[&index].offset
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
        Ok(Self(sources))
    }

    /// 94500B 先解完整附加区，再注册物件。控制端和接收端进入相同的状态二。
    pub(crate) fn create(&self, w: &mut ObjectWorld, d: Delivery, now: i32, control: bool) -> Result<()> {
        let res = self.0[&d.packet.index].clone();
        let instance = Field::read(res.clone(), &d, now)?;
        crate::global::projectile::SendCreatePassiveObjectPacket(w, res.def.clone(), d.packet, d.bytes, now, control, |o, _| {
            o.hp = Some(instance.max_hp);
            o.attack_enabled = false;
            o.additional.priest_field = Some(Box::new(instance));
            o.priest_state(crate::passive_object::state::FIRST_CUSTOM, &[], now)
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
                    change(stat::MOVE_SPEED, true, -(f32::from(reader.u16()?) * 0.1)),
                    change(stat::JUMP_POWER, true, -(f32::from(reader.u16()?) * 0.1)),
                    change(stat::STUCK, false, f32::from(reader.u16()?) * 0.1),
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
                    change(stat::STRENGTH, false, 0.),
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
