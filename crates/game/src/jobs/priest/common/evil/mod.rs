//! 777ABF、7785E9。普通施法读表，出手产生一份有独立生命周期的定点对象。
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetLevelData, GetPower, GetSkill};
use crate::{
    character::{movement::MovementDirection, runtime::CharacterRuntime},
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    passive_object::{EffectClip, ObjectDefinition, ObjectWorld},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::StationaryObjectPacket;
use dnf_pvf::Archive;
use std::sync::Arc;

const HAND: i32 = 64;
const AREA: i32 = 99;
pub(super) const GRASP: u16 = 24003;
pub(super) const RISING: u16 = 24032;

/// 4FA3A0 的定点创建头和对应类的附加区。观察者只保留出手瞬间的校验值。
struct Creation {
    packet: StationaryObjectPacket<0>,
    data: Vec<u8>,
}

#[derive(Default)]
pub(in crate::jobs) struct Evil {
    hand: Option<(Arc<ObjectDefinition>, usize)>,
    area: Option<Arc<ObjectDefinition>>,
    pending: Option<Creation>,
}

/// 777B23、777B7B 的缓存仅随已装载的技能分配，重新穿戴装备沿用同一份时钟。
pub(in crate::jobs) fn load(
    a: &Archive,
    r: &CharacterRuntime,
    effects: &mut PlayerEffects,
) -> Result<()> {
    let has = |id| r.skills.skills.contains_key(&id);
    if !has(HAND) && !has(AREA) {
        return Ok(());
    }
    let cache = effects.priest_evil.get_or_insert_with(Default::default);
    if has(HAND) && cache.hand.is_none() {
        let definition = Arc::new(ObjectDefinition::load(a, GRASP.into())?);
        let start = effects.animations.len();
        for (path, layer, blast) in [
            (
                "character/priest/effect/animation/grasphandofanger/cast1.ani",
                2,
                false,
            ),
            (
                "character/priest/effect/animation/grasphandofanger/cast2.ani",
                1,
                false,
            ),
            (
                "character/priest/effect/animation/grasphandofanger/blast1.ani",
                2,
                true,
            ),
            (
                "character/priest/effect/animation/grasphandofanger/blast2.ani",
                1,
                true,
            ),
        ] {
            let mut animation = EffectClip::load(a, path)?.start(r.resources.now_ms)?;
            animation.detach_on_finish = blast;
            effects.animations.push(EffectAnimation {
                variation: None,
                ground: false,
                alpha: None,
                layer,
                path: path.to_owned(),
                animation,
                attached: false,
                offset: [0; 2],
                scale: 1.,
            });
        }
        cache.hand = Some((definition, start));
    }
    if has(AREA) && cache.area.is_none() {
        cache.area = Some(Arc::new(ObjectDefinition::load(a, RISING.into())?));
    }
    Ok(())
}

/// 76BA1F…76BA93 撤下本次施法的角色附层。已登记的 OBJ 仍独立播放和结算。
pub(in crate::jobs) fn leave(effects: &mut PlayerEffects) {
    if let Some(cache) = effects.priest_evil.as_mut() {
        cache.pending = None;
        if let Some((_, first)) = &cache.hand {
            for layer in &mut effects.animations[*first..*first + 4] {
                layer.attached = false;
            }
        }
    }
}

impl Creation {
    /// 777CBD、778646 分开用 4D9B00 攻击参数和 562690 普通列，决斗场绝不重复折算。
    fn read(r: &CharacterRuntime, id: i32, m: &mut SkillModifierChain) -> Result<Self> {
        let s = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0)
            .context("missing priest spell")?;
        let mut data = Vec::new();
        let (index, parameter, dx, dz) = match id {
            HAND => {
                let first = GetPower(s, 0, Some(m));
                data.extend(GetPower(s, 1, Some(m)).to_le_bytes());
                data.extend((GetLevelData(s, 2, s.level, Some(m)) as f32 * 0.1).to_le_bytes());
                data.extend((GetLevelData(s, 3, s.level, Some(m)) as f32).to_le_bytes());
                data.extend(GetLevelData(s, 4, s.level, Some(m)).to_le_bytes());
                (GRASP, first, 60, 60)
            }
            AREA => {
                let (bonus, fixed) = basic::skill_damage_parts(
                    GetAttackBonusRate(s, 0, Some(m)),
                    GetPower(s, 1, Some(m)),
                )?;
                let lift = GetLevelData(s, 2, s.level, Some(m));
                let diameter = GetLevelData(s, 3, s.level, Some(m));
                data.extend((bonus as i16).to_le_bytes());
                data.extend(fixed.to_le_bytes());
                data.extend((lift as u16).to_le_bytes());
                data.extend((diameter as u16).to_le_bytes());
                (RISING, 0, diameter / 2 + 20, 0)
            }
            _ => anyhow::bail!("invalid priest spell"),
        };
        // 4FA927 方向 4 在这里换成角色当前朝向，X 偏移也随之取正负。
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let [x, y, z] = r.position();
        Ok(Self {
            packet: StationaryObjectPacket {
                owner: r.network_identity,
                identity: [u16::MAX, 0],
                index,
                parameter,
                direction: right.into(),
                position: [x + if right { dx } else { -dx }, y, z + dz].map(|v| v as i16),
                data: [],
            },
            data,
        })
    }
}

impl Evil {
    /// 4FA3A0、94500B 通过同一个 OBJ 构造与附加区解析入口。控制端才登记创建通知。
    fn create(
        &self,
        world: &mut ObjectWorld,
        c: Creation,
        now: i32,
        controlling: bool,
    ) -> Result<()> {
        let definition = match c.packet.index {
            GRASP => self.hand.as_ref().map(|(d, _)| d),
            RISING => self.area.as_ref(),
            _ => None,
        }
        .context("missing priest OBJ")?;
        crate::global::projectile::SendCreatePassiveObjectPacketPos(world, definition.clone(), c.packet, c.data, now, controlling)?;
        Ok(())
    }

    /// 仅接受已收到出手状态的施法者的一次创建，不能重复回放同一阶段或更换对象参数。
    pub(in crate::jobs) fn receive<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<bool> {
        let Some(c) = &self.pending else {
            return Ok(false);
        };
        if IsMyControlObject(r)
            || r.hp.dead
            || p.owner.is_none()
            || p.owner != r.network_identity
            || p.index != c.packet.index
            || p.parameter != c.packet.parameter
            || p.direction != c.packet.direction
            || p.data.as_slice() != c.data
        {
            return Ok(false);
        }
        let mut c = self.pending.take().context("missing priest release")?;
        // 94500B 的绝对坐标来自控制席。角色位移 04h 延迟时不能按观察席显示位置重算。
        c.packet.position = p.position;
        c.packet.identity = p.identity;
        self.create(world, c, now, false)?;
        Ok(true)
    }
}

/// 777BD8、777C57 及 778565。状态 10 准备和出手各进入一次，远端等待原 15h。
pub(in crate::jobs) fn enter(
    r: &mut CharacterRuntime,
    id: i32,
    releasing: bool,
    modifier: &mut SkillModifierChain,
    effects: &mut PlayerEffects,
    world: &mut ObjectWorld,
) -> Result<()> {
    ensure!(matches!(id, HAND | AREA), "invalid priest area skill");
    let cache = effects
        .priest_evil
        .as_mut()
        .context("missing priest area resources")?;
    if id == HAND {
        let start =
            cache.hand.as_ref().context("missing GraspHandOfAnger")?.1 + usize::from(releasing) * 2;
        PlayerEffects::start(&mut effects.animations[start..start + 2], r, 1., 0, [0; 2])?;
        if releasing {
            r.resources.play("GHOANGER");
        } else {
            r.resources.play("PR_LAUGH_01");
            r.resources.play("GHOANGER_GET");
        }
    } else if !releasing {
        r.resources.play("PR_SCHUN");
    }
    if releasing {
        let creation = Creation::read(r, id, modifier)?;
        if IsMyControlObject(r) {
            cache.create(world, creation, r.resources.now_ms, true)?;
        } else {
            cache.pending = Some(creation);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "evil_test.rs"]
mod tests;
