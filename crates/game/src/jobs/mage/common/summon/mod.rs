//! 玩家施法声明和 15h/16h 的绑定。召唤物自身沿用 Battle 的装备召唤交付机制。
use crate::jobs::constants::mage as skill_id;
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use super::summoner::{costs, count, spirit_effects};
use crate::{
    character::equipment_effects::summon::{SkillCircle, SummonRequest, Summons},
    jobs::player::PlayerCharacter,
    passive_object::ObjectWorld,
};
use anyhow::{Context, Result};
use dnf_protocol::peer::{StationaryObjectPacket, SummonCircleData, passive_network};
use dnf_pvf::Archive;

/// 733BC0 与 472480。只检查活动物件的当前 ATK 属性，等距时后登记的排在前面。
fn media<'a>(
    worlds: impl Iterator<Item = &'a ObjectWorld>,
    pos: [i32; 3],
    effect: u8,
    diameter: i32,
    max: usize,
) -> Vec<[i32; 3]> {
    let mut points = Vec::new();
    for o in worlds.flat_map(|w| &w.instances) {
        if o.dead
            || o.object_flags() & 0x21 != 0x21
            || !o
                .attack
                .as_ref()
                .is_some_and(|a| a.elemental_properties.contains(&(i32::from(effect) - 1)))
        {
            continue;
        }
        let [x, y, _] = o.position();
        let d = crate::global::motion::GetDistanceObject(pos, [x, y, 0], false);
        if d > diameter / 2 {
            continue;
        }
        let i = points.partition_point(|&(distance, _)| distance < d);
        if i < max {
            points.insert(i, (d, [x, y, 0]));
            points.truncate(max);
        }
    }
    points.into_iter().map(|(_, point)| point).collect()
}

impl PlayerCharacter {
    /// 4FAD0B 和 848F73 读取交付瞬间的四维、技能等级及修正。武器可在法阵生效前更换。
    pub fn refresh_skill_delivery(&self, summons: &mut Summons) -> Result<()> {
        let Some(owner) = self.runtime.network_identity else {
            return Ok(());
        };
        for s in &mut summons.0 {
            // 72C7DA 的变异法阵不携带召唤师 L4…L20，仅在交付时重读力量和智力。
            if s.skill_id == Some(skill_id::TRANSFORM_FLAPPER)
                && s.summoner() == owner
                && s.network.is_none()
                && (!IsMyControlObject(&self.runtime) || s.waiting.is_some())
            {
                s.refresh_inherited(self.runtime.attributes.primary_stats()?);
            }
            if s.summoner() != owner
                || s.network.is_some()
                || s.skill_parameters.is_none()
                || (IsMyControlObject(&self.runtime) && s.waiting.is_none())
            {
                continue;
            }
            let Some(skill) = s.skill_id.and_then(|id| GetSkill(&self.runtime.skills, id)) else {
                continue;
            };
            let mut modifier = self.skill_environment.modifier.clone();
            s.refresh_skill_delivery(
                self.runtime.attributes.primary_stats()?,
                std::array::from_fn(|i| {
                    GetLevelData(skill, i as i32 + 4, skill.level, Some(&mut modifier))
                }),
            );
        }
        Ok(())
    }

    /// 独立玩家场景只提供本人的物件。所有需要消耗精灵的技能必须由 Battle 在场景内交付。
    pub fn create_skill_circle(
        &mut self,
        pvf: &Archive,
        summons: &mut Summons,
        seat: u8,
        team: u16,
        now: i32,
    ) -> Result<()> {
        self.deliver_transformations(pvf, summons, seat, team, now)?;
        if self
            .objects
            .skill_circle
            .as_ref()
            .is_some_and(|v| v.costs != [0; 2])
        {
            return Ok(());
        }
        self.create_circles(pvf, summons, seat, team, now, &[])?;
        Ok(())
    }

    /// 738170 复查本人数量与介质。只在成功创建阵后返回需要进入状态十三的怪物身份。
    pub(crate) fn create_circles(
        &mut self,
        pvf: &Archive,
        summons: &mut Summons,
        seat: u8,
        team: u16,
        now: i32,
        worlds: &[&ObjectWorld],
    ) -> Result<Vec<[u16; 2]>> {
        if !IsMyControlObject(&self.runtime) {
            return Ok(vec![]);
        }
        let Some(SkillCircle {
            skill,
            effect,
            count: batch,
            diameter,
            costs: requirements,
            request,
            options,
            attack,
        }) = self.objects.skill_circle.take()
        else {
            return Ok(vec![]);
        };
        let env = &self.skill_environment;
        let index = request.index as i32;
        let amount = batch.min(request.limit - count(env, index));
        if amount <= 0
            || self.runtime.network_identity != Some(request.owner)
            || self.runtime.hp.dead
        {
            return Ok(vec![]);
        }
        let Some(spent) = costs(env, index, requirements) else {
            return Ok(vec![]);
        };
        let stats = self.runtime.attributes.primary_stats()?;
        let mut points = Vec::new();
        if (1..=4).contains(&effect) {
            points = media(
                std::iter::once(&self.objects).chain(worlds.iter().copied()),
                self.runtime.position(),
                effect,
                diameter,
                amount as usize,
            );
        }
        // 738708 无同属性介质、精灵王或契约都只登记一次，不能把一次召唤量当成保底数。
        if points.is_empty() {
            points.push(request.target);
        }
        let start = summons.0.len();
        let result = (|| -> Result<()> {
            for target in points {
                let req = SummonRequest {
                    target,
                    limit: 0,
                    ..request
                };
                if summons.create_at(pvf, req, now, i32::from(team), true)? {
                    let s = summons.0.last_mut().context("missing skill circle")?;
                    s.set_circle_effect(pvf, effect, now)?;
                    s.skill_parameters = Some(attack);
                    s.skill_id = Some(skill);
                    s.bind_equipment(passive_network(seat), false, options, [stats[0], stats[1]])?;
                }
            }
            if (1..=4).contains(&effect) || skill == skill_id::SUMMON_ECHEVERRA {
                let span = GetIntData(
                    &self.runtime.skills.skills[&skill],
                    5,
                    Some(&mut self.skill_environment.modifier),
                );
                spirit_effects(
                    &self
                        .profession.mage()
                        .context("missing mage summoning")?
                        .summoning,
                    &mut self.objects,
                    now,
                    self.runtime.position(),
                    request.right,
                    span,
                )?;
            }
            Ok(())
        })();
        if let Err(e) = result {
            summons.0.truncate(start);
            return Err(e);
        }
        Ok(spent)
    }

    /// 对应 05 出手回放。位置由控制席确定，错误的 15 不消耗接收资格，成功后禁止换号重放。
    pub fn receive_skill_circle(
        &mut self,
        pvf: &Archive,
        summons: &mut Summons,
        p: &StationaryObjectPacket<17>,
        data: SummonCircleData,
        team: u16,
        now: i32,
    ) -> Result<bool> {
        if IsMyControlObject(&self.runtime) || self.runtime.hp.dead || p.identity[1] == u16::MAX {
            return Ok(false);
        }
        if self.receive_transform_circle(pvf, summons, p, data, team, now)? {
            return Ok(true);
        }
        let Some(declaration) = self.objects.skill_circle.as_ref() else {
            return Ok(false);
        };
        let req = &declaration.request;
        // 后续 05 已让施法者退出该动作时，不能把多重召唤尚未用尽的名额留给迟到的新阵。
        if declaration.count <= 0
            || self.runtime.network_identity != Some(req.owner)
            || self.runtime.casting.is_none_or(|cast| {
                cast.skill != declaration.skill
                    || cast.phase != crate::character::state::CastingPhase::Casting
            })
            || p.data[0] != declaration.effect
            || p.position[2] != 0
            || p.owner != Some(req.owner)
            || u32::from(data.index) != req.index
            || data.options != declaration.options
            || i32::from(data.level) != req.level
            || data.team != team
            || p.direction != req.right.into()
        {
            return Ok(false);
        }
        let stats = self.runtime.attributes.primary_stats()?;
        let request = SummonRequest { limit: 0, ..*req };
        if !summons.receive_skill_circle(
            pvf,
            request,
            declaration.options,
            [stats[0], stats[1]],
            p,
            data,
            team,
            now,
        )? {
            return Ok(false);
        }
        let s = summons
            .0
            .last_mut()
            .context("missing remote skill circle")?;
        s.skill_parameters = Some(declaration.attack);
        s.skill_id = Some(declaration.skill);
        let Some(declaration) = self.objects.skill_circle.as_mut() else {
            unreachable!()
        };
        declaration.count -= 1;
        if declaration.count <= 0 {
            self.objects.skill_circle = None;
        }
        Ok(true)
    }
}
