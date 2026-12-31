//! 740822、74E681 的魔法星弹。施法状态和被动对象各有自己的时钟。
use crate::character::state::CastingStyle;
use crate::jobs::constants::mage as skill_id;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill};
use super::MAGIC_MISSILE;
use crate::{
    character::{
        casting::Casting, movement::MovementDirection,
        runtime::CharacterRuntime, state::CastingPhase,
    },
    jobs::{basic, player::PlayerEffects},
    passive_object::{AimTarget, DrawTail, EffectClip, ObjectWorld, Projectile, aim_horizontal},
    skill::{CNRDSkill, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{PassiveObjectPacket, StraightParticle};
use dnf_pvf::Archive;

pub(crate) const EFFECTS: &[&str] = &[
    "character/mage/effect/animation/onehandthrow1.ani",
    "character/mage/effect/animation/onehandthrow2.ani",
];

struct MissileAttack {
    level: i32,
    life: i32,
    percent: i32,
    fixed: i32,
    piercing: u8,
    size: Option<u16>,
}
struct MissileColumns {
    level: i32,
    life: [i32; 2],
    percent: [i32; 2],
    fixed: [i32; 2],
    piercing: [i32; 2],
    size: Option<u16>,
}
impl MissileColumns {
    /// 74E81E、74E9B9 与 74EA95 分别读取寿命、两组伤害和贯穿力。装备可独立修改各列。
    fn read(r: &CharacterRuntime, skill: &CNRDSkill, modifier: &mut SkillModifierChain) -> Self {
        let level = skill.level;
        Self {
            level,
            life: [2, 3].map(|i| GetLevelData(skill, i, level, Some(modifier))),
            percent: [0, 1].map(|i| GetAttackBonusRate(skill, i, Some(modifier))),
            fixed: [4, 5].map(|i| GetPower(skill, i, Some(modifier))),
            piercing: [4, 5].map(|i| GetIntData(skill, i, Some(modifier))),
            size: GetSkill(&r.skills, skill_id::FRIENDLY_FLUORESCENT)
                .filter(|s| s.level > 0)
                .map(|s| GetLevelData(s, 8, s.level, Some(modifier)) as u16),
        }
    }
    /// 74E871、74EA0E、74EA73 共享同一个 WORD，唯独贯穿力只在满蓄时换列。
    fn sample(&self, fraction: i32) -> MissileAttack {
        let sample = |[a, b]: [i32; 2]| {
            GetUniformVelocity(a as f32, b as f32, fraction, 1000)
        };
        MissileAttack {
            level: self.level,
            life: sample(self.life),
            percent: sample(self.percent),
            fixed: sample(self.fixed),
            piercing: self.piercing[usize::from(fraction >= 1000)] as u8,
            size: self.size,
        }
    }
    /// 15h 未另传蓄力 WORD。按各列端点方向比较整行，只接受同一比例可同时产生的值。
    fn received(&self, p: &PassiveObjectPacket, charge: bool) -> Option<MissileAttack> {
        let [a, b, c, d, piercing, extra @ ..] = p.data.as_slice() else {
            return None;
        };
        if self.size.map(u16::to_le_bytes).as_ref().map_or(&[][..],|b|b.as_slice()) != extra {
            return None;
        }
        let fixed = i32::from_le_bytes([*a, *b, *c, *d]);
        let mut low = 0;
        let mut high = if charge { 1000 } else { 0 };
        while low <= high {
            let mid = (low + high) / 2;
            let row = self.sample(mid);
            let order = |[first, last]: [i32; 2], v: i32, target: i32| {
                if first <= last {
                    v.cmp(&target)
                } else {
                    target.cmp(&v)
                }
            };
            let cmp = order(self.life, row.life, p.motion.life)
                .then(order(
                    self.percent,
                    row.percent,
                    p.parameter.wrapping_add(100),
                ))
                .then(order(self.fixed, row.fixed, fixed))
                .then(order(
                    self.piercing.map(|v| i32::from(v as u8)),
                    row.piercing.into(),
                    (*piercing).into(),
                ));
            match cmp {
                std::cmp::Ordering::Less => low = mid + 1,
                std::cmp::Ordering::Greater => high = mid - 1,
                std::cmp::Ordering::Equal => return Some(row),
            }
        }
        None
    }
}
impl MissileAttack {
    /// 74EAB6、69D1AA 在固定伤害与贯穿力之后按是否掌握亲和光电鳗追加 WORD。
    fn data(&self) -> Vec<u8> {
        let mut data = self.fixed.to_le_bytes().to_vec();
        data.push(self.piercing);
        if let Some(size) = self.size { data.extend(size.to_le_bytes()); }
        data
    }
}

pub(crate) struct MagicMissile {
    projectile: Projectile,
    layers: std::sync::Arc<Vec<(EffectClip, i32)>>,
    pub targets: Vec<AimTarget>,
}
impl MagicMissile {
    /// 614BBD 的工厂分支与 74E811 的运动脚本。
    pub fn load(a: &Archive, r: &mut CharacterRuntime) -> Result<Self> {
        Casting::load(a, r)?;
        // 69D413..69D455 按编号加载七层，前五层间隔十，最后两层间隔九。
        let mut layers = Vec::new();
        for (i, path) in [
            "passiveobject/character/mage/animation/magicmissiletail0.ani",
            "passiveobject/character/mage/animation/magicmissiletail1.ani",
            "passiveobject/character/mage/animation/magicmissiletail2.ani",
            "passiveobject/character/mage/animation/magicmissiletail3.ani",
            "passiveobject/character/mage/animation/magicmissiletail4.ani",
            "passiveobject/character/mage/animation/magicmissiletail5.ani",
            "passiveobject/character/mage/animation/magicmissiletail6.ani",
        ]
        .into_iter()
        .enumerate()
        {
            layers.push((EffectClip::load(a, path)?, if i < 5 { 10 } else { 9 }));
        }
        Ok(Self {
            layers: std::sync::Arc::new(layers),
            targets: Vec::new(),
            projectile: Projectile::load(a, 23007, "character/mage/particle/magicmissile.ptl")?,
        })
    }
    /// 只有准备中的星弹或在场投射物需要敌方快照，快照仍在公共战斗时点读取。
    pub(in crate::jobs) fn needs_targets(r: &CharacterRuntime, world: &ObjectWorld) -> bool {
        r.casting.is_some_and(|c| {
            c.item_style == CastingStyle::Normal && c.skill == MAGIC_MISSILE && c.phase == CastingPhase::Preparing
        }) || world.has_mage_projectile()
    }
    /// 物件推进后、来源参数安装前，只有控制席初始化尚未瞄准的投射物。
    pub(in crate::jobs) fn initialize_aim(
        &self, r: &CharacterRuntime, world: &mut ObjectWorld, now_ms: i32,
    ) -> Result<()> {
        if IsMyControlObject(r) && world.has_pending_aim() {
            world.initialize_aimed_projectiles(
                &self.targets, GetDirection(&r.resources) == MovementDirection::Right, true, now_ms,
            )?;
        }
        Ok(())
    }
    /// 74E29E 的公共入口已提交动作后，星弹仍由本技能自己的创建器读取参数并发射。
    pub(in crate::jobs) fn entered(
        &self,
        r: &mut CharacterRuntime,
        cast: Casting,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
        fraction: i32,
    ) -> Result<()> {
        ensure!(
            cast.skill == MAGIC_MISSILE,
            "invalid missile casting identity"
        );
        effects.phase(r, cast.phase.native_code() as usize)?;
        if cast.phase == CastingPhase::Preparing {
            return Ok(());
        }
        if IsMyControlObject(r)
            && world.permits_creation(
                r.network_identity.map(crate::action::Key::Character),
                self.projectile.definition.index,
            )
        {
            let skill = GetSkill(&r.skills, cast.skill).context("missing magic missile")?;
            let right = GetDirection(&r.resources) == MovementDirection::Right;
            let [x, y, z] = r.position();
            let position = [if right { x + 44 } else { x - 44 }, y, z + 60];
            let [horizontal, vertical] = r.resources.input_directions;
            let angle = GetIntData(
                skill,
                if horizontal == GetDirection(&r.resources) {
                    1
                } else {
                    2
                },
                Some(modifier),
            );
            let yaw = match vertical {
                MovementDirection::Up => -angle,
                MovementDirection::Down => angle,
                _ => 0,
            };
            let attack = MissileColumns::read(r, skill, modifier).sample(fraction);
            let life = attack.life;
            let range = self.projectile.range(life);
            let yaw = aim_horizontal(&self.targets, position, right, yaw, 15, range, [30; 3]);
            let motion = StraightParticle {
                position,
                right,
                straight_x: true,
                speed: self.projectile.speed(),
                yaw: yaw.try_into()?,
                pitch: 0,
                roll: 0,
                life,
                alpha: self.projectile.alpha(),
            };
            self.spawn(r, world, motion, attack, None)?;
        }
        Ok(())
    }
    /// 69D0E0 从创建参数取得固定伤害和贯穿力，只有控制方产生待发送正文。
    fn spawn(
        &self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        motion: StraightParticle,
        attack: MissileAttack,
        peer: Option<[u16; 2]>,
    ) -> Result<()> {
        let obj = self.projectile.fire(
            world,
            r.resources.now_ms,
            motion.position,
            motion.right,
            motion.life,
            [motion.yaw.into(), 0],
        )?;
        let mut tail = DrawTail::new(self.layers.clone(), obj.motion.position);
        if let Some(size) = attack.size {
            obj.scale_motion(f32::from(size) * 0.01)?;
            tail.resize(size);
        }
        obj.tail = Some(tail);
        obj.level = attack.level;
        obj.piercing_power = Some(attack.piercing.into());
        basic::set_skill_damage(
            obj.attack.as_mut().context("missing missile attack")?,
            attack.percent,
            attack.fixed,
        )?;
        obj.peer_id = peer;
        if IsMyControlObject(r)
            && let Some(owner) = r.network_identity
        {
            obj.register_creation(
                owner,
                [u16::MAX, 0],
                motion,
                attack.percent - 100,
                attack.data(),
            )?;
        }
        r.resources.play("MAGIC_MISSILE");
        Ok(())
    }
}

impl crate::passive_object::ObjectFactory for MagicMissile {
    /// 只匹配当前加载的 OBJ 编号，后续校验使用同一份发射资源。
    fn supports(&self, index: u16) -> bool {
        self.projectile.definition.index == u32::from(index)
    }
    /// 非控制端只消费已验证归属与本地 SKL、PTL 一致的对象参数。
    fn receive(
        &self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        p: PassiveObjectPacket,
    ) -> Result<()> {
        let skill = GetSkill(&r.skills, MAGIC_MISSILE).context("missing magic missile")?;
        ensure!(
            !r.controlling
                && p.owner == r.network_identity.context("missing identity")?
                && u32::from(p.index) == self.projectile.definition.index
                && world.permits_creation(
                    Some(crate::action::Key::Character(p.owner)),
                    self.projectile.definition.index
                )
                && p.identity != p.owner
                && p.identity[1] != u16::MAX
                && !world
                    .instances
                    .iter()
                    .any(|o| o.peer_id == Some(p.identity))
                && skill.level > 0,
            "invalid missile owner or level"
        );
        ensure!(
            p.secondary == [u16::MAX, 0]
                && p.motion.pitch == 0
                && p.motion.roll == 0
                && p.motion.straight_x
                && p.motion.speed == self.projectile.speed()
                && p.motion.alpha == self.projectile.alpha()
                && i32::from(p.motion.yaw).abs()
                    <= crate::global::skill::GetIntData(skill, 2, Some(modifier))
                        .abs()
                        .max(crate::global::skill::GetIntData(skill, 1, Some(modifier)).abs())
                        + 15,
            "invalid missile motion"
        );
        let columns = MissileColumns::read(r, skill, modifier);
        let attack = columns
            .received(&p, GetIntData(skill, 3, Some(modifier)) > 0)
            .context("invalid missile parameters")?;
        self.spawn(r, world, p.motion, attack, Some(p.identity))
    }
}
