//! 74F1F2、750579、750C5E 的施法与 15h 接收。创建和判定共用职业资源及物件工厂。
use crate::jobs::constants::mage::{self as skill_id, VOID_SKILL};

use crate::global::animation::{GetAniFrameNumber, ProcAnimation, Rewind};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::spells::{Spells, Template};
use crate::{
    character::{
        casting::Casting,
        movement::MovementDirection,
        runtime::CharacterRuntime,
        state::{CastingPhase, CharacterState},
    },
    jobs::player::{EffectAnimation, PlayerEffects},
    passive_object::{EffectClip, ObjectDefinition, ObjectWorld, StationaryCreation, moving},
    skill::{CNRDSkill, SkillModifierChain, SkillSource},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{
    ParticleMovement, PassiveObjectPacket, StationaryObjectPacket, passive_network,
};
use dnf_pvf::Archive;
use std::{collections::BTreeMap, ops::Range, sync::Arc};

#[derive(Default)]
pub(in crate::jobs) struct Dark {
    spells: BTreeMap<i32, Template>,
    offsets: [i32; 2],
    preparation: Range<usize>,
    floor: Option<EffectClip>,
    sunburst: Option<u32>,
}

/// 43F720 先将当前技能的整数列转为单精度，经过 BC7400 后向零截断。
fn at([first, last]: [i32; 2], fraction: i32) -> i32 {
    GetUniformVelocity(first as f32, last as f32, fraction, 1000)
}

/// 562690 的普通等级列不参与决斗场伤害换算。
fn values(s: &CNRDSkill, column: i32, m: &mut SkillModifierChain) -> [i32; 2] {
    [column, column + 1].map(|i| GetLevelData(s, i, s.level, Some(m)))
}

/// 4D9B00、68EEB0 的先后顺序决定小于百分百的武器伤害是否仍为负加成。
fn damage(
    r: &CharacterRuntime,
    id: i32,
    column: i32,
    fraction: i32,
    m: &mut SkillModifierChain,
) -> i32 {
    let s = &r.skills.skills[&id];
    let percent = at(
        [column, column + 1].map(|i| GetAttackBonusRate(s, i, Some(m))),
        fraction,
    );
    SkillSource {
        skills: &r.skills,
        modifier: m,
    }
    .element_mastery(2, id, percent.wrapping_sub(100))
}

/// 74F299 的寿命额外保留最后 300 毫秒退场，附加区只写击打间隔与缩放千分比。
fn void_data(
    r: &CharacterRuntime,
    fraction: i32,
    m: &mut SkillModifierChain,
) -> (i32, i32, [u8; 4]) {
    let s = &r.skills.skills[&VOID_SKILL];
    let life = at(values(s, 2, m), fraction).wrapping_add(300);
    let mut data = [0; 4];
    data[..2].copy_from_slice(&(GetIntData(s, 1, Some(m)) as u16).to_le_bytes());
    data[2..].copy_from_slice(&(at(values(s, 4, m), fraction) as u16).to_le_bytes());
    (damage(r, skill_id::VOID_SKILL, 0, fraction, m), life, data)
}

/// 7505D0..7507B7。出手时长及范围参数为 WORD，持续时间为 DWORD，爆炸加成为有符号 WORD。
fn black_hole_data(
    r: &CharacterRuntime,
    release: i32,
    fraction: i32,
    m: &mut SkillModifierChain,
) -> (i32, [u8; 18]) {
    let s = &r.skills.skills[&skill_id::BLACK_HOLE];
    let mut data = [0; 18];
    let fields = [
        release,
        GetIntData(s, 2, Some(m)),
        GetIntData(s, 3, Some(m)),
        GetIntData(s, 4, Some(m)),
        at(values(s, 0, m), fraction),
        at(values(s, 2, m), fraction),
    ];
    for (slot, value) in data.chunks_exact_mut(2).zip(fields) {
        slot.copy_from_slice(&(value as u16).to_le_bytes());
    }
    data[12..16].copy_from_slice(&at(values(s, 4, m), fraction).to_le_bytes());
    data[16..].copy_from_slice(&(damage(r, skill_id::BLACK_HOLE, 8, fraction, m) as i16).to_le_bytes());
    (damage(r, skill_id::BLACK_HOLE, 6, fraction, m), data)
}

/// 15h 没有重复发送蓄力值。先从寿命定位候选区间，再验同一蓄力的全部字段。
fn matching_charge(range: [i32; 2], life: i32, mut matches: impl FnMut(i32) -> bool) -> bool {
    let mut low = 0;
    let mut high = 1001;
    while low < high {
        let mid = (low + high) / 2;
        let value = at(range, mid);
        if if range[0] <= range[1] {
            value < life
        } else {
            value > life
        } {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    (low..=1000)
        .take_while(|&n| at(range, n) == life)
        .any(&mut matches)
}

pub(in crate::jobs::mage) const VOID: u16 = 23012;
pub(in crate::jobs::mage) const SUN_BURST: u16 = 23015;
pub(in crate::jobs::mage) const BLACK_HOLE: u16 = 23025;

impl Dark {
    /// 只为已学技能加载 OBJ、动态 PTL、SD 偏移以及独立地面图形。
    pub fn load(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        for (id, index) in [(skill_id::VOID_SKILL, VOID), (skill_id::SUN_BURST, SUN_BURST), (skill_id::BLACK_HOLE, BLACK_HOLE)] {
            if GetSkillLevel(&r.skills, id) <= 0 {
                continue;
            }
            let particle = (id == skill_id::VOID_SKILL)
                .then(|| moving::load_motion(a, "character/mage/particle/void.ptl"))
                .transpose()?;
            self.spells.insert(
                id,
                Template {
                    definition: ObjectDefinition::load(a, u32::from(index))?.into(),
                    particle,
                },
            );
            if id == skill_id::BLACK_HOLE {
                let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/mage.sd")?)?;
                self.offsets = [sd.int("bh x offset")?, sd.int("bh z offset")?];
            }
            if id == skill_id::SUN_BURST && self.floor.is_none() {
                self.floor = Some(EffectClip::load(
                    a,
                    "character/mage/effect/animation/sunburstfloor2.ani",
                )?);
                let start = effects.animations.len();
                for (path, ground, layer) in [
                    (
                        "character/mage/effect/animation/sunburstcast1.ani",
                        false,
                        1,
                    ),
                    (
                        "character/mage/effect/animation/sunburstcast2.ani",
                        false,
                        2,
                    ),
                    (
                        "character/mage/effect/animation/sunburstfloor1.ani",
                        true,
                        1,
                    ),
                ] {
                    effects.animations.push(EffectAnimation {
                        path: path.into(),
                        ground,
                        layer,
                        scale: 1.,
                        variation: None,
                        animation: EffectClip::load(a, path)?.start(r.resources.now_ms)?,
                        attached: false,
                        offset: [0; 2],
                        alpha: None,
                    });
                }
                self.preparation = start..effects.animations.len();
            }
        }
        Ok(())
    }

    /// 750D63..750E72 按第一张 ANI 的总帧数写三张图的逐帧延迟，读的是当前 +2D04。
    fn prepare_sunburst(&self, r: &CharacterRuntime, effects: &mut PlayerEffects) -> Result<()> {
        let layers = &mut effects.animations[self.preparation.clone()];
        let count = GetAniFrameNumber(
            &layers
                .first()
                .context("missing SunBurst preparation")?
                .animation,
        ) as i32;
        let delay = r
            .casting
            .context("missing SunBurst casting")?
            .getThrowChargeTime()
            .wrapping_mul(r.movement.animation_rate)
            / 1000
            / count;
        for layer in layers {
            for frame in &mut Arc::make_mut(&mut layer.animation.clip).frames {
                crate::global::animation::SetFrameDelayTime(frame, delay);
            }
            layer.offset = [0, if layer.ground { 0 } else { -r.height }];
            Rewind(&mut layer.animation, r.resources.now_ms)?;
            ProcAnimation(&mut layer.animation, r.resources.now_ms)?;
            layer.attached = true;
        }
        Ok(())
    }

    /// 4FA8F0 将相对横向偏移按朝向展开，只有控制席送出物件；750EDA 两端均登记独立地面层。
    pub fn cast(
        &mut self,
        r: &mut CharacterRuntime,
        cast: Casting,
        fraction: i32,
        _args: &[i32],
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        if cast.phase == CastingPhase::Preparing {
            if cast.skill == skill_id::SUN_BURST {
                self.prepare_sunburst(r, effects)?;
            }
            return Ok(());
        }
        let t = self
            .spells
            .get(&cast.skill)
            .context("unloaded mage spell")?;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let [x, y, z] = r.position();
        let position = |dx: i32, dz: i32| {
            [
                x.wrapping_add(if right { dx } else { -dx }),
                y,
                z.wrapping_add(dz),
            ]
        };
        ensure!((0..=1000).contains(&fraction), "invalid mage charge");
        match cast.skill {
            skill_id::VOID_SKILL if IsMyControlObject(r) => {
                let (parameter, life, data) = void_data(r, fraction, modifier);
                let mut doc = t.particle.as_deref().context("missing Void PTL")?.clone();
                doc.life = Some(life);
                let p = PassiveObjectPacket {
                    owner: r.network_identity.unwrap_or([u16::MAX, 0]),
                    identity: [u16::MAX, 0],
                    secondary: [u16::MAX, 0],
                    index: VOID,
                    parameter,
                    motion: moving::movement(&doc, position(38, 62), right)?,
                    data: data.to_vec(),
                };
                Spells::moving(t, r, world, doc.into(), p, modifier, false)?;
            }
            skill_id::SUN_BURST => {
                if IsMyControlObject(r) {
                    let before = world.instances.len();
                    Spells::stationary(
                        t,
                        r,
                        world,
                        r.skills.skills[&skill_id::SUN_BURST].level,
                        position(0, r.height),
                        right.into(),
                        &(fraction as u16).to_le_bytes(),
                        modifier,
                        None,
                    )?;
                    if let Some(o) = world.instances.get_mut(before) {
                        self.sunburst = Some(o.id);
                        // 750EB6 将自身作为 +528，4FA49B 发送第二份角色标识。
                        if let Some(creation) = o.stationary_creation.as_deref_mut()
                            && let StationaryCreation::Additional(p, bytes) = creation
                            && let Some(owner) = p.owner
                        {
                            *creation = StationaryCreation::SunBurst(
                                StationaryObjectPacket {
                                    owner: p.owner,
                                    identity: p.identity,
                                    position: p.position,
                                    index: p.index,
                                    direction: p.direction,
                                    parameter: p.parameter,
                                    data: bytes.as_slice().try_into()?,
                                },
                                owner,
                            );
                        }
                    }
                }
                // 750F4A..750F66 在独立节点的 +28 返回记录上写 +0C=2，先于普通层提交。
                let mut floor = self
                    .floor
                    .as_ref()
                    .context("missing SunBurst floor")?
                    .CreateDrawOnlyObject(r.resources.now_ms, r.position(), right)?;
                floor.ground = true;
                world.effects.push(floor);
            }
            skill_id::BLACK_HOLE if IsMyControlObject(r) => {
                let (parameter, data) = black_hole_data(r, cast.getThrowShootTime(), fraction, modifier);
                Spells::stationary(
                    t,
                    r,
                    world,
                    parameter,
                    position(self.offsets[0], self.offsets[1]),
                    right.into(),
                    &data,
                    modifier,
                    None,
                )?;
            }
            _ => {}
        }
        Ok(())
    }

    /// 5F5E1D、5F5820 互相检查施放状态与雷旋寿命。只有来源仍在本次释放时才请求站立。
    pub fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        _modifier: &mut SkillModifierChain,
        _effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let Some(id) = self.sunburst else {
            return Ok(());
        };
        let active = GetState(&r.action) == CharacterState::Casting
            && r.casting
                .is_some_and(|c| c.skill == skill_id::SUN_BURST && c.phase == CastingPhase::Casting);
        if let Some(o) = world
            .instances
            .iter_mut()
            .find(|o| o.id == id && !o.dead && o.definition.index == u32::from(SUN_BURST))
        {
            if active {
                return Ok(());
            }
            o.destroy()?;
        } else if active && IsMyControlObject(r) {
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
        }
        self.sunburst = None;
        Ok(())
    }

    /// 角色离开施法只拆准备附层，虚无之球、湮灭黑洞由各自生命周期继续推进。
    pub fn clear(&mut self, _r: &mut CharacterRuntime, effects: &mut PlayerEffects) {
        for layer in &mut effects.animations[self.preparation.clone()] {
            layer.attached = false;
        }
    }

    /// 944CEE 按当前技能的同一组等级列同时核对 PTL、两项 WORD 和伤害参数。
    pub fn receive_moving(
        &self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: PassiveObjectPacket<ParticleMovement>,
        seat: u8,
    ) -> Result<bool> {
        let Some(t) = self.spells.get(&skill_id::VOID_SKILL) else {
            return Ok(false);
        };
        if IsMyControlObject(r)
            || Some(p.owner) != r.network_identity
            || !world.permits_creation(
                Some(crate::action::Key::Character(p.owner)),
                t.definition.index,
            )
            || p.secondary != [u16::MAX, 0]
            || p.index != VOID
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.identity == p.owner
            || p.data.len() != 4
            || world
                .instances
                .iter()
                .any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        let Some(s) = GetSkill(&r.skills, VOID_SKILL).filter(|s| s.level > 0) else {
            return Ok(false);
        };
        if !matching_charge(values(s, 2, m), p.motion.life.wrapping_sub(300), |n| {
            let (bonus, _, data) = void_data(r, n, m);
            p.parameter == bonus && p.data == data
        }) {
            return Ok(false);
        }
        let mut doc = t.particle.as_deref().context("missing Void PTL")?.clone();
        doc.life = Some(p.motion.life);
        if moving::movement(&doc, p.motion.position, p.motion.right)? != p.motion {
            return Ok(false);
        }
        Spells::moving(t, r, world, doc.into(), p, m, true)?;
        Ok(true)
    }

    /// 23015 的第二归属由 decode_with_secondary 在读取报头时校验，23025 的 18 字节共同验证。
    pub fn receive_stationary<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: StationaryObjectPacket<N>,
        seat: u8,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || p.owner != r.network_identity
            || p.owner.is_none()
            || !world.permits_creation(
                p.owner.map(crate::action::Key::Character),
                u32::from(p.index),
            )
            || !p.direction.horizontal()
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.owner == Some(p.identity)
            || world
                .instances
                .iter()
                .any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        let id = match (p.index, N) {
            (SUN_BURST, 2) => skill_id::SUN_BURST,
            (BLACK_HOLE, 18) => skill_id::BLACK_HOLE,
            _ => return Ok(false),
        };
        let Some(t) = self.spells.get(&id) else {
            return Ok(false);
        };
        let Some(s) = GetSkill(&r.skills, id).filter(|s| s.level > 0) else {
            return Ok(false);
        };
        if id == skill_id::SUN_BURST {
            if p.parameter != s.level || u16::from_le_bytes(p.data[..].try_into()?) > 1000 {
                return Ok(false);
            }
        } else {
            let life = i32::from_le_bytes(p.data[12..16].try_into()?);
            let release = GetIntData(s, 0, Some(m));
            if !matching_charge(values(s, 4, m), life, |n| {
                let (bonus, data) = black_hole_data(r, release, n, m);
                p.parameter == bonus && p.data.as_slice() == data
            }) {
                return Ok(false);
            }
        }
        let before = world.instances.len();
        Spells::stationary(
            t,
            r,
            world,
            p.parameter,
            p.position.map(i32::from),
            p.direction,
            &p.data,
            m,
            Some(p.identity),
        )?;
        if id == skill_id::SUN_BURST {
            self.sunburst = world.instances.get(before).map(|o| o.id);
        }
        Ok(true)
    }
}
