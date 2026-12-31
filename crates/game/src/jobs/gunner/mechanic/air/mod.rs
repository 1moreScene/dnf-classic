//! 7233FC、726548 的空投和工厂施法，7CFC76 的风暴创建者快照。
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{
    GetAttackBonusRate, GetCastTime, GetIntData, GetLevelData, GetPower, GetSkill,
};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::{
    character::{
        StateRequestQueue,
        action_entry::ActionEntryRequest,
        actions::CommonActionControl,
        casting::Casting,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_availability::{SkillAvailabilityAccess, SkillAvailabilityState},
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        skill_use::SkillUseOptions,
        state::{CastingPhase, CharacterState},
    },
    jobs::{basic, player::PlayerCharacter},
    passive_object::{ObjectDefinition, ObjectWorld},
    skill::{CNRDSkill, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};
use dnf_pvf::Archive;
use std::sync::Arc;

#[cfg(test)]
#[path = "air_test.rs"]
mod tests;

pub(crate) const DROP: u16 = 22223;
pub(crate) const FACTORY: u16 = 22255;
pub(in crate::jobs::gunner) const AIR: i32 = 59;
pub(in crate::jobs::gunner) const SPARROW: i32 = 83;

/// 7CFCE2…7CFF18 固定伤害、发射节拍、持续时间和散布各自按技能调用点读取。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Tempester {
    pub(crate) template: u16,
    pub(crate) gun: i32,
    pub(crate) missile: i32,
    pub(crate) blast: i32,
    pub(crate) self_destruct: i32,
    pub(crate) gun_timer: [i32; 2],
    pub(crate) missile_timer: [i32; 2],
    pub(crate) lifetime: i32,
    pub(crate) distance: i32,
    pub(crate) cooldown: i32,
    pub(crate) radius: i32,
    pub(crate) spread: [i32; 2],
}

/// 7CFC88 确认直接来源是神枪手后，先确定当时等级，再通过公共决斗场换算取得四列固定攻击。
pub(crate) fn tempester(r: &CharacterRuntime, m: &mut SkillModifierChain) -> Result<Tempester> {
    let s = GetSkill(&r.skills, 63)
        .filter(|s| s.level > 0)
        .context("missing Tempester skill")?;
    Ok(Tempester {
        // 7114AD…7114CC 由本次施法者的 +2414 选模板，16h 也验证此值。
        template: if m.job == 5 { 60041 } else { 60018 },
        gun: GetPower(s, 1, Some(m)),
        missile: GetPower(s, 2, Some(m)),
        blast: GetPower(s, 3, Some(m)),
        self_destruct: GetPower(s, 4, Some(m)),
        gun_timer: [0, 1].map(|c| GetIntData(s, c, Some(m))),
        missile_timer: [2, 3].map(|c| GetIntData(s, c, Some(m))),
        lifetime: GetLevelData(s, 5, s.level, Some(m)),
        distance: GetIntData(s, 4, Some(m)),
        cooldown: GetIntData(s, 5, Some(m)),
        radius: GetIntData(s, 6, Some(m)) / 2,
        spread: [7, 8].map(|c| GetIntData(s, c, Some(m))),
    })
}

/// 702420 的普通地面技能只在站立和跑动状态开放，不走普通攻击强制。
pub(in crate::jobs) fn enable(
    s: &SkillAvailabilityState,
    a: &mut impl SkillAvailabilityAccess,
) -> Result<()> {
    for i in [AIR, SPARROW] {
        a.set_optional_skill_enabled(
            i,
            matches!(s.state, CharacterState::Standing | CharacterState::Running),
        )?;
    }
    Ok(())
}

/// 7234A1、7265E7 将未乘施放速度的准备时间和各自的出手时间送入公共动作。
fn arguments(skill: &CNRDSkill, env: &mut PlayerSkillEnvironment) -> [i32; 8] {
    let (col, motion) = if skill.index == AIR { (10, 1) } else { (0, 3) };
    Casting::arguments(
        skill.index,
        GetCastTime(skill, env),
        GetIntData(skill, col, Some(env)),
        motion,
    )
}

/// 7233FC、726548 均先匹配输入，再通过一次公共使用入口扣 MP、材料并登记冷却。
pub(in crate::jobs) fn process(
    c: &CommonActionControl,
    input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
    q: &mut StateRequestQueue,
) -> Result<bool> {
    if !basic::ground_skill_allowed(c) || c.state == CharacterState::NormalAttack {
        return Ok(false);
    }
    for skill in [AIR, SPARROW] {
        if input.match_skill(skill)?.is_some()
            && input.use_skill(skill, SkillUseOptions::STANDARD)?
        {
            let args = arguments(&input.skills.skills[&skill], input.environment);
            return Ok(AddSetStatePacketActiveObject(
                q,
                CharacterState::Casting,
                args.to_vec(),
                1,
                true,
            ));
        }
    }
    Ok(false)
}

#[derive(Debug, Clone, PartialEq)]
struct Delivery {
    packet: StationaryObjectPacket<0>,
    data: Vec<u8>,
}

impl Delivery {
    /// 717ACA、718C0F 按 5E0940 的单字节与 4F2E70 的小端字逐项写入，不复用施法前的角色属性。
    fn read(
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        skill: i32,
        offset: i32,
    ) -> Result<Self> {
        let s = GetSkill(&r.skills, skill)
            .filter(|s| s.level > 0)
            .context("missing robot cast")?;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let mut pos = r.position();
        let mut data = Vec::new();
        let (index, parameter) = match skill {
            AIR => {
                data.extend([0, 1, 2, 3].map(|c| GetIntData(s, c, Some(m)) as u8));
                for c in [0, 1] {
                    data.extend((GetLevelData(s, c, s.level, Some(m)) as u16).to_le_bytes());
                }
                data.extend([2, 3, 4].map(|c| GetLevelData(s, c, s.level, Some(m)) as u8));
                data.push(GetIntData(s, 9, Some(m)) as u8);
                (DROP, GetIntData(s, 8, Some(m)))
            }
            SPARROW => {
                data.extend((GetIntData(s, 1, Some(m)) as u16).to_le_bytes());
                data.push(GetIntData(s, 2, Some(m)) as u8);
                for c in [3, 4] {
                    data.extend(((GetIntData(s, c, Some(m)) / 2) as u16).to_le_bytes());
                }
                for c in [0, 2] {
                    data.extend((GetLevelData(s, c, s.level, Some(m)) as u16).to_le_bytes());
                }
                data.extend(
                    (GetAttackBonusRate(s, 5, Some(m)).wrapping_sub(100) as u16).to_le_bytes(),
                );
                pos[0] += if right { offset } else { -offset };
                (FACTORY, GetLevelData(s, 1, s.level, Some(m)))
            }
            _ => anyhow::bail!("unknown mechanic cast"),
        };
        Ok(Self {
            packet: StationaryObjectPacket {
                index,
                owner: r.network_identity,
                identity: [u16::MAX; 2],
                parameter,
                position: pos.map(|x| x as i16),
                direction: right.into(),
                data: [],
            },
            data,
        })
    }
}

pub(crate) struct Air {
    drop: Arc<ObjectDefinition>,
    factory: Arc<ObjectDefinition>,
    offset: i32,
    expected: Option<Delivery>,
    pub(crate) settings: Arc<crate::passive_object::mechanic_air::Settings>,
}
impl Air {
    /// 4E8AED 动作一由弹药共用，另载投掷动作三和两个派生物件的 ANI 表。
    pub(in crate::jobs) fn load(a: &Archive, r: &mut CharacterRuntime) -> Result<Self> {
        Casting::load_pair(a, r, 1)?;
        Casting::load_pair(a, r, 3)?;
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?;
        let drop = Arc::new(ObjectDefinition::load(a, DROP.into())?);
        let factory = Arc::new(ObjectDefinition::load(a, FACTORY.into())?);
        let settings = Arc::new(crate::passive_object::mechanic_air::Settings::load(
            a, &sd, &drop, &factory,
        )?);
        Ok(Self {
            offset: sd.int("sf x offset")?,
            drop,
            factory,
            settings,
            expected: None,
        })
    }

    /// 退场撤销尚未收到的 15h，已落地物件归当前房间管理。
    pub(in crate::jobs) fn reset(&mut self) {
        self.expected = None;
    }

    /// 717A51、718BC0 只认本次施法。观察席缓存完整的创建参数，不提前创建物件。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
    ) -> Result<bool> {
        if entry.state != CharacterState::Casting {
            return Ok(false);
        }
        let id = match entry.arguments.as_slice() {
            [0, 0, id @ (AIR | SPARROW), ..] => *id,
            [1] if r
                .casting
                .is_some_and(|c| c.item_style == 0 && matches!(c.skill, AIR | SPARROW)) =>
            {
                r.casting.unwrap().skill
            }
            _ => return Ok(false),
        };
        let s = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0 && !r.hp.dead)
            .context("unavailable mechanic cast")?;
        if entry.arguments[0] == 0 {
            ensure!(
                entry.arguments == arguments(s, env),
                "invalid mechanic parameters"
            );
            self.reset();
        }
        let cast = Casting::enter_with_rate(r, entry, 4, if id == AIR { 1 } else { 3 })?;
        match cast.phase {
            CastingPhase::Preparing if id == AIR => {
                // 717A60 女枪跳过男枪的投掷语音，两职业仍共享轰炸机无线电。
                if env.modifier.job == 2 { r.resources.play("GN_THROW"); }
                r.resources.play("R_DROPSHIP_RADIO");
            }
            // 718BCF…718BE7 按 +2414 选 DD701C 或 DD6FF4。
            CastingPhase::Preparing => r.resources.play(if env.modifier.job == 5 {
                "FG_SPARROW_FACTORY"
            } else {
                "GN_SPARROW_FACTORY"
            }),
            CastingPhase::Casting => {
                let d = Delivery::read(r, &mut env.modifier, id, self.offset)?;
                if !IsMyControlObject(r) {
                    self.expected = Some(d);
                } else if w.permits_creation(
                    r.network_identity.map(crate::action::Key::Character),
                    d.packet.index.into(),
                ) {
                    self.create(w, d, r.resources.now_ms, false)?;
                }
            }
            _ => anyhow::bail!("unexpected mechanic phase"),
        }
        Ok(true)
    }

    /// 4FA3A0 角色是直接来源，15h 的参数和附加区在创建处冻结。两端共用同一个对象安装入口。
    fn create(&self, w: &mut ObjectWorld, d: Delivery, now: i32, remote: bool) -> Result<()> {
        let p = d.packet;
        let definition = if p.index == DROP {
            self.drop.clone()
        } else {
            self.factory.clone()
        };
        let (index, parameter) = (p.index, p.parameter);
        crate::global::projectile::SendCreatePassiveObjectPacket(w, definition, p, d.data, now, !remote, |object, bytes| {
            object.install_mechanic_air(self.settings.clone(), index, parameter, bytes, now)
        })?;
        Ok(())
    }
}
impl PlayerCharacter {
    /// 944F0D 收包检查相应状态的唯一出手机会、模板、位置、所有者和整个附加区。
    pub fn receive_mechanic_air(&mut self, body: &[u8], seat: u8, now: i32) -> Result<bool> {
        let Some(air) = self.gunner_actions.mechanic_air.as_mut() else {
            return Ok(false);
        };
        air.receive(&self.runtime, &mut self.objects, body, seat, now)
    }
}

impl Air {
    /// 944F66 按实际出手记录核验并安装空投和工厂，重发不再消耗。
    fn receive(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let Some(expected) = self.expected.as_ref() else {
            return Ok(false);
        };
        if IsMyControlObject(r) || r.hp.dead {
            return Ok(false);
        }
        // 944F66…944FC0 以发射端 15h 的坐标安装空投与工厂。接收端 04 的角色位置可以落后一帧。
        let Ok((packet, data)) = StationaryObjectPacket::<0>::decode_stationary_data(body) else {
            return Ok(false);
        };
        if packet.identity[0] != passive_network(seat)
            || packet.identity[1] == u16::MAX
            || packet.owner.is_none()
            || packet.owner != r.network_identity
            || !packet.matches_creation(&expected.packet)
            || data != expected.data.as_slice()
            || w.instances
                .iter()
                .any(|o| o.peer_id == Some(packet.identity))
        {
            return Ok(false);
        }
        let d = Delivery {
            packet,
            data: data.to_vec(),
        };
        self.create(w, d, now, true)?;
        self.expected = None;
        Ok(true)
    }
}
