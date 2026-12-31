//! 750877、751FF8。目标施法的恢复队列和范围施法的双标识表。
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData};
use super::*;
use crate::jobs::player::PlayerCharacter;
use crate::character::{
    casting::Casting,
    equipment_effects::Restore,
    movement::MovementDirection,
    state::CastingPhase,
};
use crate::jobs::common::PartyEffect;
use anyhow::ensure;
use dnf_protocol::peer::SkillTargetPacket;

/// 7397F4 收到的名单只消费一次，接收时取当前等级，场景随后按原顺序解除附加。
pub(crate) struct Dispel {
    pub targets: Vec<[u16; 2]>,
    pub limit: i32,
    pub slow: Vec<ChangeStatus>,
    pub duration: i32,
    boost: [i32; 3],
}

impl Dispel {
    /// 7398C7..739979 三项速度共同计时，每个目标独立拥有解除上限。
    fn new(targets: Vec<[u16; 2]>, r: &CharacterRuntime, m: &mut SkillModifierChain) -> Self {
        let s = &r.skills.skills[&28];
        let mut value = |i| GetLevelData(s, i, s.level, Some(m));
        Self {
            targets,
            limit: value(1),
            boost: [2, 3, 4].map(&mut value),
            slow: (5..=7)
                .map(|i| crate::global::status::CreateChangeStatus(i + 5, false, -value(i) as f32))
                .collect(),
            duration: value(8),
        }
    }
    /// 739A93 统计实际成功解除的总数，再按等级列 1 截顶，给施放者一次性增加力智。
    pub(crate) fn finish(&self, r: &mut CharacterRuntime, count: i32) {
        if count <= 0 || r.hp.dead {
            return;
        }
        let count = count.min(self.limit);
        let changes = (0..2)
            .map(|i| crate::global::status::CreateChangeStatus(
                i as i32,
                false,
                self.boost[i].wrapping_mul(count) as f32,
            ))
            .collect();
        // 739AC5 每次成功都新建附加，739BCA 的类别为 0，FD63D8[0] 不限制份数。
        r.common_skills
            .append_projection(28, r.resources.now_ms, self.boost[2], changes)
            .register_skill(0);
    }
}
impl Buffs {
    /// 过图后旧目标表失效，连续发射器留在旧场景的实例由场景统一释放。
    pub fn leave_room(&mut self) {
        self.awaiting = false;
        for (_, timer) in &mut self.particles {
            *timer = None;
        }
    }
    /// 普通技能和装备触发共用恢复的起始、持续动画。
    pub(super) fn load_book(&mut self,a:&dnf_pvf::Archive)->Result<()> {
        if self.book_clips.is_none() {
            self.book_clips=Some([
                EffectClip::load(a,"character/mage/effect/animation/mpregenrateupstart.ani")?,
                EffectClip::load(a,"character/mage/effect/animation/mpregenrateuploop.ani")?,
            ]);
        }
        Ok(())
    }
    /// 5A1E60 固定施法者本人。不向未学技能表中写入临时等级。
    pub(in crate::jobs) fn equipment_book(&mut self,pvf:&dnf_pvf::Archive,r:&mut CharacterRuntime,m:&mut SkillModifierChain,s:&crate::skill::CNRDSkill,level:i32)->Result<()> {
        self.load_book(pvf)?;
        self.book_values(
            r,
            r.network_identity,
            [0, 1, 2, 3].map(|i| GetLevelData(s, i, level, Some(m))),
        )
    }
    /// 75209D 第一份恢复指向所选目标。智力增益始终有施法者一份，选中队友再给队友一份。
    fn book(
        &self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        args: &[i32],
    ) -> Result<()> {
        let target = if let [1, object] = args {
            let (id, pos) = r
                .common_skills
                .party_targets
                .iter()
                .find(|(id, _)| i32::from(id[1]) == *object)
                .context("missing book target")?;
            let s = &r.skills.skills[&41];
            let need = GetIntData(s, 1, Some(m));
            ensure!(
                r.skills.skills.get(&86).is_some_and(|v| v.level >= need)
                    && crate::global::motion::GetDistanceObject(r.position(), *pos, false) < crate::global::skill::GetIntData(s, 2, Some(m)) / 2,
                "invalid book target"
            );
            Some(*id)
        } else {
            r.network_identity
        };
        let s = &r.skills.skills[&41];
        let values = [0, 1, 2, 3].map(|i| GetLevelData(s, i, s.level, Some(m)));
        self.book_values(r, target, values)
    }
    /// 75209D 后半段统一挂接智力、恢复和图标。
    fn book_values(&self,r:&mut CharacterRuntime,target:Option<[u16;2]>,[time,mp,duration,intelligence]:[i32;4])->Result<()> {
        let now=r.resources.now_ms;
        let changes = vec![crate::global::status::CreateChangeStatus(1, false, intelligence as f32)];
        let restore = Restore::new(false, false, mp, 0, time, now);
        let clips = self.book_clips.as_ref().context("missing book layers")?;
        let layer = |clip: &EffectClip| -> Result<_> {
            Ok(crate::jobs::common::Visual {
                projected_height: 0.,
                path: clip.path,
                animation: clip.start(now)?,
                icon: None,
                alpha: None,
                offset: [0; 3],
            })
        };
        let recovery_visual = Box::new(crate::jobs::common::RecoveryVisual {
            initial: layer(&clips[0])?,
            repeat: layer(&clips[1])?,
            end: now.wrapping_add(time),
            icon: 29,
            layers: None,
        });
        r.common_skills
            .personal_changes(0xb1, 41, now, duration, changes.clone(), true)
            .dispellable = false;
        if let Some(target) = target.filter(|id| Some(*id) != r.network_identity) {
            r.common_skills.party_effect = Some(PartyEffect {
                priest: None,
                nen: None,
                target,
                skill: 41,
                changes,
                duration,
                restore: Some(restore),
                sound: "",
                bullets: None,
                recovery_visual: Some(recovery_visual),
            });
        } else {
            r.common_skills
                .begin_recovery(recovery_visual, now, r.height)?;
            r.damage.delayed.push(restore);
        }
        Ok(())
    }
    /// 750BF3 仅控制端按 4EA230 取敌对目标。施放后独立图形不再跟随角色。
    pub fn cast(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        cast: Casting,
        args: &[i32],
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        match (cast.skill, cast.phase) {
            (97, CastingPhase::Preparing) => {}
            (97, CastingPhase::Casting) => self.candy.begin(r, m, fx)?,
            (41, CastingPhase::Preparing) => {
                r.resources
                    .play(if r.common_skills.substitute_hp.is_some() {
                        "WZ_TEANA_ANCIENT_LIBRARY"
                    } else {
                        "WZ_ANCIENT_LIBRARY"
                    })
            }
            (41, CastingPhase::Casting) => self.book(r, m, args)?,
            (28, CastingPhase::Preparing) => {
                self.play(fx, "disenchantcast1", [0; 2], now)?;
                r.resources.play("WZ_DISENCHANT");
                r.resources.play("DISENCHANT");
            }
            (28, CastingPhase::Casting) => {
                self.hide(fx, "disenchantcast1");
                let s = &r.skills.skills[&28];
                let diameter = GetLevelData(s, 0, s.level, Some(m));
                let (cast, areas) = self
                    .dispel_clips
                    .as_ref()
                    .context("missing disenchant layers")?;
                let right = GetDirection(&r.resources) == MovementDirection::Right;
                world
                    .effects
                    .push(cast.CreateDrawOnlyObject(now, r.position(), right)?);
                for clip in areas {
                    let mut e = clip.CreateDrawOnlyObject(now, r.position(), right)?;
                    e.animation.setImageRate([diameter as f32 * (1. / 530.); 2]);
                    world.effects.push(e);
                }
                self.awaiting = !IsMyControlObject(r);
                if IsMyControlObject(r)
                    && let Some(identity) = r.network_identity
                {
                    let targets = world.collect_area(
                        identity,
                        r.position(),
                        diameter / 2,
                        false,
                        |c, ally| if ally { None } else { c.network },
                    );
                    r.common_skills.dispel = Some(Dispel::new(targets.clone(), r, m));
                    r.common_skills.area_packet = Some(SkillTargetPacket {
                        identity,
                        skill: PlayerCharacter::DISPEL_EFFECT,
                        targets,
                    });
                }
            }
            _ => {}
        }
        Ok(())
    }
    /// 945CFC → 7397B0，名单不会因飞行时间重新按距离采样。离场项忽略，重复、自己和队友拒收。
    pub fn receive(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        world: &ObjectWorld,
        p: SkillTargetPacket,
    ) -> Result<bool> {
        if !self.awaiting
            || IsMyControlObject(r)
            || r.network_identity != Some(p.identity)
            || p.skill != PlayerCharacter::DISPEL_EFFECT
        {
            return Ok(false);
        }
        let mut ids = std::collections::BTreeSet::new();
        if p.targets
            .iter()
            .any(|&id| id == p.identity || !ids.insert(id))
        {
            return Ok(false);
        }
        let team = world
            .action_scene()
            .iter()
            .find(|x| x.network == Some(p.identity))
            .and_then(|x| x.team);
        for c in world.action_scene() {
            if c.network.is_some_and(|id| ids.contains(&id))
                && (matches!(c.kind, crate::action::Kind::Passive(_))
                    || team.is_some() && c.team == team)
            {
                return Ok(false);
            }
        }
        self.awaiting = false;
        r.common_skills.dispel = Some(Dispel::new(p.targets, r, m));
        Ok(true)
    }
}
