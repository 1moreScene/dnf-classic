//! 740822、74E681 的魔法星弹。施法状态和被动对象各有自己的时钟。
use super::MAGIC_MISSILE;
use crate::{
    character::{
        action_entry::ActionEntryRequest, casting::Casting, movement::MovementDirection,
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
    percent: i32,
    fixed: i32,
    piercing: u8,
}
impl MissileAttack {
    /// 发射与接收共用同一组 SKL 等级列和静态列，按当前技能等级应用修正。
    fn read(skill: &CNRDSkill, modifier: &mut SkillModifierChain) -> Result<Self> {
        let level = skill.level;
        Ok(Self {
            level,
            percent: skill.attack_percent(0, Some(modifier)),
            fixed: skill.fixed_damage(4, Some(modifier)),
            piercing: skill.static_data(4, Some(modifier)).try_into()?,
        })
    }
    /// 69D0E0 的附加数据依次为四字节固定伤害和一字节贯穿力。
    fn data(&self) -> Vec<u8> {
        let mut data = self.fixed.to_le_bytes().to_vec();
        data.push(self.piercing);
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
    /// 仅控制端采样方向。初始角色没有额外蓄力时间，取三个插值区间的起点。
    pub fn enter(
        &self,
        r: &mut CharacterRuntime,
        request: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        ensure!(
            request
                .arguments
                .get(2)
                .is_none_or(|id| *id == MAGIC_MISSILE),
            "unknown mage spell"
        );
        let cast = Casting::enter_mage(r, request)?;
        self.entered(r,cast,modifier,effects,world,true)
    }
    /// 74E29E 的公共入口已提交动作后，星弹仍由本技能自己的创建器读取参数并发射。
    pub(in crate::jobs) fn entered(&self,r:&mut CharacterRuntime,cast:Casting,modifier:&mut SkillModifierChain,
        effects:&mut PlayerEffects,world:&mut ObjectWorld,voice:bool)->Result<()> {
        ensure!(cast.skill==MAGIC_MISSILE,"invalid missile casting identity");
        effects.phase(r, cast.phase.native_code() as usize)?;
        if cast.phase == CastingPhase::Preparing {
            if voice {r.resources.play("R_WZ_MAGIC_MISSILE_READY");}
            return Ok(());
        }
        if r.controlling {
            let skill = r
                .skills
                .skills
                .get(&cast.skill)
                .context("missing magic missile")?;
            let right = r.resources.facing == MovementDirection::Right;
            let [x, y, z] = r.position();
            let position = [if right { x + 44 } else { x - 44 }, y, z + 60];
            let [horizontal, vertical] = r.resources.input_directions;
            let angle = skill.static_data(
                if horizontal == r.resources.facing {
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
            let life = skill.level_data(2, skill.level, Some(modifier));
            let range = self.projectile.range(life);
            let yaw = aim_horizontal(&self.targets, position, right, yaw, 15, range, [30; 3]);
            let attack = MissileAttack::read(skill, modifier)?;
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
        if voice {r.resources.play("R_WZ_MAGIC_MISSILE");}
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
        obj.tail = Some(DrawTail::new(self.layers.clone(), obj.motion.position));
        obj.level = attack.level;
        obj.piercing_power = Some(attack.piercing.into());
        basic::set_skill_damage(
            obj.attack.as_mut().context("missing missile attack")?,
            attack.percent,
            attack.fixed,
        )?;
        obj.peer_id = peer;
        if r.controlling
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
        let skill = r
            .skills
            .skills
            .get(&MAGIC_MISSILE)
            .context("missing magic missile")?;
        ensure!(
            !r.controlling
                && p.owner == r.network_identity.context("missing identity")?
                && u32::from(p.index) == self.projectile.definition.index
                && skill.level > 0,
            "invalid missile owner or level"
        );
        let attack = MissileAttack::read(skill, modifier)?;
        ensure!(
            p.parameter == attack.percent - 100,
            "invalid missile attack percentage"
        );
        ensure!(
            p.secondary == [u16::MAX, 0]
                && p.motion.pitch == 0
                && p.motion.roll == 0
                && p.motion.straight_x
                && p.motion.speed == self.projectile.speed()
                && p.motion.life == skill.level_data(2, skill.level, Some(modifier))
                && p.motion.alpha == self.projectile.alpha()
                && i32::from(p.motion.yaw).abs() <= skill.static_data(2, Some(modifier)) + 15,
            "invalid missile motion"
        );
        ensure!(p.data == attack.data(), "invalid missile parameters");
        self.spawn(r, world, p.motion, attack, Some(p.identity))
    }
}
