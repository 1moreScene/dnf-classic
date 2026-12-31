//! 4EA230、4EA520 的所属队伍与受体。名单只由控制端圈选，受体不再回读施法者的技能实例。
use dnf_pvf::equipment::change_status as stat;
use crate::character::runtime::skill_on::buff_category;
use crate::jobs::constants::priest as skill_id;
use crate::global::object::{GetDirection, IsMyControlObject, getJob};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use super::{Blessings, protection::Protection};
use crate::{
    character::{equipment_effects::Restore, skill_use::SkillUseOptions, state::CharacterState},
    jobs::{common::ICON_SOUND, player::PlayerCharacter, priest::blessing},
    numeric::truncate_i32,
    passive_object::EffectClip,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{nudp::PeerMessage, peer::SkillTargetPacket};
type Id = [u16; 2];

use crate::jobs::constants::priest::HEAVENLY_MELODY;
pub(in crate::jobs::priest) use crate::jobs::constants::priest::HEAVENLY_HARMONY;
use crate::jobs::constants::priest::SOUL_SACRIFICE;
pub(super) use crate::jobs::constants::priest::HEAL_WIND;
use crate::jobs::constants::priest::GLORY_BLESSING;
use dnf_protocol::peer::heal_wind;
/// 4EA230 的普通队伍名单没有额外的阶段字节。
pub(super) const SINGLE_DELIVERY: u8 = 0;

/// 仅在同一次施放的合法阶段接受一次名单。离开房间时不带走待分发的报文。
#[derive(Default)]
pub(super) struct Party {
    pub(super) pending: Option<(u8, u8)>,
    pub(super) out: Vec<PeerMessage>,
}

/// 个人保护和范围恢复共享实际受体的时钟。受体自己的同号技能不作为附加来源。
pub(crate) struct Gift {
    target: Id,
    id: i32,
    kind: Benefit,
}

enum Benefit {
    Maxima {
        duration: i32,
        values: [i32; 2],
        reference: bool,
    },
    Glory {
        duration: i32,
        values: [i32; 2],
    },
    Recover {
        duration: i32,
        hp: i32,
        mp: i32,
        templates: std::sync::Arc<blessing::Templates>,
        layer: Option<std::sync::Arc<EffectClip>>,
    },
    Protection(Protection),
}

impl Gift {
    /// D34AFC 的 +0C 直接修改上限，D20144 的 +0C 写能力行。只有后者登记下栏图标。
    fn apply(self, p: &mut PlayerCharacter) -> Result<()> {
        let r = &mut p.runtime;
        if !r.live_on_field() {
            return Ok(());
        }
        let now = r.resources.now_ms;
        let c = &mut r.common_skills;
        match self.kind {
            Benefit::Maxima {
                duration,
                values,
                reference,
            } => {
                let e = c.replace_foreign(buff_category::HEAVENLY_MELODY, self.id, now, duration, Vec::new());
                e.parameters = values;
                e.reference_hp = reference;
                c.show_timed_icon(self.id, if self.id == HEAVENLY_MELODY { 43 } else { 38 }, now, r.height)?;
                r.resources.play(ICON_SOUND);
            }
            Benefit::Glory { duration, values } => {
                let changes = values
                    .into_iter()
                    .zip([stat::STRENGTH, stat::INTELLIGENCE])
                    .map(|(value, kind)| crate::global::status::CreateChangeStatus(
                        kind,
                        false,
                        value as f32,
                    ))
                    .collect();
                c.capped_foreign_changes(buff_category::GLORY_BLESSING, 1, self.id, now, duration, changes);
            }
            Benefit::Recover {
                duration,
                hp,
                mp,
                layer,
                templates,
            } => {
                blessing::restore_hp(
                    r,
                    &templates,
                    crate::character::equipment_effects::ChangeHpEffect::FastHeal,
                    hp,
                    now,
                    duration,
                )?;
                if mp != 0 {
                    r.damage
                        .delayed
                        .push(Restore::attached_recovery(false, mp, duration, now));
                    // 5AFE70、5AFEAA 的模式一仅在正恢复时创建。5AFCAC 的第四帧由原恢复时钟发声。
                    if mp > 0 {
                        p.effects.recovery.push(
                            crate::character::recovery::RecoveryVisual::from_clip(
                                &templates.mp,
                                false,
                                r.height,
                                now,
                            )?,
                        );
                    }
                }
                if let Some(layer) = layer {
                    let mut pos = r.position();
                    pos[2] += r.height;
                    layer.emit(
                        &mut p.particles,
                        pos,
                        GetDirection(&r.resources)
                            == crate::character::movement::MovementDirection::Right,
                        None,
                        now,
                    )?;
                }
            }
            Benefit::Protection(protection) => protection.apply(r, now)?,
        }
        Ok(())
    }
}

/// Battle 已去除离场角色和召回中的 APC。用双标识定位实际受体，切勿给未选中的施放者补发。
pub(crate) fn deliver(players: &mut [&mut PlayerCharacter]) -> Result<()> {
    for i in 0..players.len() {
        let gifts = std::mem::take(&mut players[i].runtime.common_skills.priest_gifts);
        for gift in gifts {
            if let Some(target) = players
                .iter_mut()
                .find(|p| p.runtime.network_identity == Some(gift.target))
            {
                gift.apply(target)?;
            }
        }
    }
    Ok(())
}

impl PlayerCharacter {
    /// 1A 的范围祝福入口使用此处的技能编号，具体名单和阶段仍在 Party 校验。
    pub(in crate::jobs) const AREA_BLESSINGS: [i32; 4] =
        [HEAVENLY_HARMONY, SOUL_SACRIFICE, HEAL_WIND, GLORY_BLESSING];


    /// 05 和 1A 在当前帧交付。先取走一次性参数，再重新借用场景中的实际受体和独立粒子时钟。
    pub fn take_party_delivery(
        &mut self,
        now: i32,
    ) -> Option<(Id, impl FnOnce(&mut PlayerCharacter) -> Result<()> + use<>)> {
        let personal = self.runtime.take_party_effect();
        let gift = if personal.is_none() {
            self.runtime.common_skills.priest_gifts.pop_front()
        } else {
            None
        };
        let id = personal
            .as_ref()
            .map(|p| p.target)
            .or_else(|| gift.as_ref().map(|g| g.target))?;
        Some((id, move |p: &mut PlayerCharacter| {
            if let Some(effect) = personal {
                p.runtime.apply_party_effect(effect, now);
            }
            if let Some(gift) = gift {
                gift.apply(p)?;
            }
            Ok(())
        }))
    }

    /// 75BEA0、760A7F、760541。等级、装备修正、体力和精神取本次施放者。圣愈之风不给自身回 MP。
    pub(super) fn give_blessing(&mut self, id: i32, phase: u8, target: Option<Id>) -> Result<()> {
        let (gift,own)=Gift::from_skill(&self.runtime,&mut self.skill_environment.modifier,self.priest_actions.blessings.as_deref(),id,phase,target)?;
        if own {
            gift.apply(self)?;
        } else {
            self.runtime.common_skills.priest_gifts.push_back(gift);
        }
        Ok(())
    }

    /// 7761BE、776ABD、7791E8、771BF9、764D84 各自只截取一次名单。死亡施法者不参加自己的灵魂牺牲。
    pub(super) fn send_blessing_list(&mut self, id: i32, phase: u8, radius: i32) -> Result<()> {
        let b = self.priest_actions.blessings.as_mut().context("missing blessing source")?;
        let Some(list)=b.party.collect(&self.runtime,&self.objects,id,phase,radius)? else {return Ok(())};
        self.resolve_blessing(list, phase)
    }

    /// 7603ED 按阶段分派，2 没有名单。恢复与保护按两份名单分别投递，允许在两段之间离开范围。
    fn resolve_blessing(&mut self, list: SkillTargetPacket, phase: u8) -> Result<()> {
        let id = i32::from(list.skill);
        for target in list.targets {
            self.give_blessing(id, phase, (target != list.identity).then_some(target))?;
        }
        let b = self.priest_actions.blessings.as_mut().context("missing blessing source")?;
        if id == SOUL_SACRIFICE {
            b.visuals.soul(&mut self.runtime, &mut self.particles)?;
        } else if id == HEAL_WIND && phase == heal_wind::END {
            let diameter = GetIntData(
                &self.runtime.skills.skills[&HEAL_WIND],
                1,
                Some(&mut self.skill_environment.modifier),
            );
            b.visuals
                .end_wind(&self.runtime, &mut self.particles, diameter)?;
        }
        if !IsMyControlObject(&self.runtime) {
            b.party.pending = if id == HEAL_WIND && phase < heal_wind::END {
                Some((HEAL_WIND as u8, phase + 1))
            } else {
                None
            };
        }
        Ok(())
    }

    /// 945CFC 先校验职业与来源。4EA520 按双标识还原，不使用传输后的新位置；重复名单不能重新恢复。
    pub fn receive_priest_blessing<'a>(&mut self, body: impl dnf_protocol::peer::ReadSkillEffect<'a>) -> Result<bool> {
        let Some(b)=&self.priest_actions.blessings else {return Ok(false)};
        let Some((list,phase))=b.party.receive(&self.runtime,&self.objects,&self.skill_environment,body)? else {return Ok(false)};
        self.resolve_blessing(list, phase)?;
        Ok(true)
    }

    /// 779171 死亡状态在普通死亡处理之后只由控制者使用一次，仍受 SKL 次数限制。
    pub(crate) fn sacrifice_soul(&mut self) -> Result<()> {
        let Some(radius)=Blessings::sacrifice_soul(&self.runtime,&mut self.usage,&mut self.skill_environment)? else {return Ok(())};
        self.send_blessing_list(SOUL_SACRIFICE, SINGLE_DELIVERY, radius)
    }

    /// 05 动作之后发 1A，保留同一帧多次变更的原始次序。
    pub(crate) fn take_blessing_packets(&mut self) -> Vec<PeerMessage> {
        self.priest_actions.blessings
            .as_mut()
            .map_or_else(Vec::new, |b| std::mem::take(&mut b.party.out))
    }
}

impl Blessings {
    /// 受体的已生效附加跟随受体；施法者只清除旧房间的目标和动作进度。
    pub(crate) fn leave_room(&mut self, fx: &mut crate::jobs::player::PlayerEffects) {
        self.party = Party::default();
        self.wind.reset();
        self.visuals.leave_room(fx);
    }
}

use super::{CharacterRuntime, PlayerSkillEnvironment, SkillModifierChain, SkillUseState};
use crate::passive_object::ObjectWorld;

impl Gift {
    /// 4EA230 按施法者当前有效技能和原受体构造这一次的恢复或保护，跨席时不用受体技能表重算。
    fn from_skill(
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        source: Option<&Blessings>,
        id: i32,
        phase: u8,
        target: Option<Id>,
    ) -> Result<(Self, bool)> {
        let s = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0)
            .context("missing blessing skill")?;
        let own = target.is_none() || target == r.network_identity;
        let kind = match id {
            HEAVENLY_MELODY | HEAVENLY_HARMONY => {
                let first = GetSkill(&r.skills, HEAVENLY_MELODY)
                    .filter(|s| s.level > 0)
                    .context("missing personal melody")?;
                let mut values = [0; 3];
                for (i, v) in values.iter_mut().enumerate() {
                    *v = GetLevelData(first, i as i32, first.level, Some(m));
                    if i < 2 {
                        let stat = i as i32 + 2;
                        *v = blessing::scale(r, *v, stat, GetIntData(first, stat, Some(m)))?;
                    }
                    if id == HEAVENLY_HARMONY {
                        *v = v.wrapping_mul(GetLevelData(s, i as i32, s.level, Some(m))) / 100;
                    }
                }
                Benefit::Maxima {
                    duration: values[2],
                    values: [values[0], values[1]],
                    reference: r.resources.statuses.mode == 4,
                }
            }
            skill_id::EMBLEM..=skill_id::REVENGE => Benefit::Protection(Protection::from_skill(r, m, id)?),
            GLORY_BLESSING => {
                let duration = GetLevelData(s, 0, s.level, Some(m));
                let mut values = [0; 2];
                for (i, v) in values.iter_mut().enumerate() {
                    let category = if r.resources.statuses.mode == 4 {
                        13
                    } else {
                        [3, 5][i]
                    };
                    let base =
                        s.scaled_level_data(i as i32 + 1, i32::from(r.level), category, Some(m));
                    let stat = i as i32 + 2;
                    *v = blessing::scale(r, base, stat, GetIntData(s, stat, Some(m)))?;
                }
                Benefit::Glory { duration, values }
            }
            HEAL_WIND if phase == heal_wind::PROTECTION => {
                let base = truncate_i32(
                    f64::from(GetLevelData(s, 3, s.level, Some(m)) as f32)
                        * r.attributes.scaling(2),
                );
                let divisor = GetIntData(s, 4, Some(m)).wrapping_mul(2);
                let hp = blessing::scale(r, base, 2, divisor)?;
                let mp = f64::from(base as f32) * f64::from(blessing::rate(r, 3, divisor)?);
                let capacity = truncate_i32(f64::from(hp) + mp - f64::from(base));
                Benefit::Protection(Protection::heal_wind(
                    r,
                    GetLevelData(s, 4, s.level, Some(m)),
                    capacity,
                ))
            }
            SOUL_SACRIFICE | HEAL_WIND => {
                let b = source.context("missing recovery source")?;
                let duration = GetLevelData(s, 0, s.level, Some(m));
                let base = GetLevelData(s, 1, s.level, Some(m));
                let div = if id == SOUL_SACRIFICE { 1 } else { 2 };
                let rate = blessing::rate(r, 2, GetIntData(s, div, Some(m)))?;
                let templates = r
                    .common_skills
                    .blessing_templates
                    .clone()
                    .context("missing priest recovery")?;
                let variation = if id == HEAL_WIND {
                    blessing::variation(r, templates.heal_range)
                } else {
                    1.
                };
                let hp = truncate_i32(f64::from(base as f32) * f64::from(rate) * variation);
                let mp = if id == HEAL_WIND && own {
                    0
                } else {
                    blessing::scale(
                        r,
                        GetLevelData(s, 2, s.level, Some(m)),
                        3,
                        GetIntData(s, div + 1, Some(m)),
                    )?
                };
                let layer = if id == SOUL_SACRIFICE {
                    b.visuals.soul_buff.clone()
                } else {
                    None
                };
                Benefit::Recover {
                    duration,
                    hp,
                    mp,
                    templates,
                    layer,
                }
            }
            _ => anyhow::bail!("invalid priest blessing"),
        };
        let gift = Gift {
            target: target.unwrap_or_default(),
            id,
            kind,
        };

        Ok((gift, own))
    }
}
/// 776ABD 的受体只包括玩家和 APC，发送和接收共用同一类型限制。
fn blessing_target(kind: crate::action::Kind) -> bool {
    matches!(kind, crate::action::Kind::Character(_) | crate::action::Kind::Apc)
}

impl Party {
    /// 7761BE、771BF9、764D84。仅由控制席圈选本阶段的受体，观察席登记期望的技能和阶段。
    fn collect(
        &mut self,
        r: &CharacterRuntime,
        world: &ObjectWorld,
        id: i32,
        phase: u8,
        radius: i32,
    ) -> Result<Option<SkillTargetPacket>> {
        if !IsMyControlObject(r) {
            self.pending = Some((id as u8, phase));
            return Ok(None);
        }
        let identity = r.network_identity.unwrap_or_default();
        let mut targets = Vec::new();
        if phase != heal_wind::END {
            targets = world.collect_area(identity, r.position(), radius, true, |c, ally| {
                (ally && blessing_target(c.kind)).then_some(c.network).flatten()
            });
            if id == SOUL_SACRIFICE {
                targets.retain(|t| *t != identity);
            } else if !r.hp.dead && !targets.contains(&identity) {
                targets.push(identity);
            }
        }
        let list = SkillTargetPacket {
            identity,
            skill: id as u8,
            targets,
        };
        if r.network_identity.is_some() {
            self.out.push(if id == HEAL_WIND {
                list.heal_wind_message(phase)?
            } else {
                list.message()?
            });
        }

        Ok(Some(list))
    }
    /// 检查名单的技能、阶段、身份、队伍和重复项。验证失败不清空待接收记录。
    fn receive<'a>(
        &self,
        r: &CharacterRuntime,
        world: &ObjectWorld,
        env: &PlayerSkillEnvironment,
        body: impl dnf_protocol::peer::ReadSkillEffect<'a>,
    ) -> Result<Option<(SkillTargetPacket, u8)>> {
        let Some((skill, expected)) = self.pending else {
            return Ok(None);
        };
        let body = body.read_skill_effect()?;
        if IsMyControlObject(r) || getJob(env) != crate::jobs::constants::job::PRIEST || body.parts().0.skill != skill {
            return Ok(None);
        }
        let (mut list, phase) = if i32::from(skill) == HEAL_WIND {
            SkillTargetPacket::decode_heal_wind(body)?
        } else {
            (SkillTargetPacket::decode_body(body)?, SINGLE_DELIVERY)
        };
        if expected != phase
            || r.network_identity != Some(list.identity)
            || (phase != heal_wind::END && list.targets.contains(&list.identity) != (i32::from(skill) != SOUL_SACRIFICE))
        {
            return Ok(None);
        }
        let Some(live) = world.live_area_targets(&list, |other, team| {
            team.is_some() && other.team == team && blessing_target(other.kind)
        }) else {
            return Ok(None);
        };
        list.targets = live;

        Ok(Some((list, phase)))
    }
}
impl Blessings {
    /// 779171 普通死亡处理后仅由控制席检查灵魂牺牲的可用次数和消耗。
    fn sacrifice_soul(
        r: &CharacterRuntime,
        usage: &mut SkillUseState,
        env: &mut PlayerSkillEnvironment,
    ) -> Result<Option<i32>> {
        let Some(s) = GetSkill(&r.skills, SOUL_SACRIFICE).filter(|s| s.level > 0) else {
            return Ok(None);
        };
        ensure!(
            r.action.state == CharacterState::Dead,
            "invalid sacrifice state"
        );
        if IsMyControlObject(r)
            && !usage.try_use_skill(SOUL_SACRIFICE, Some(s), SkillUseOptions::STANDARD, env)?
        {
            return Ok(None);
        }
        let radius = GetIntData(s, 0, Some(&mut env.modifier)) / 2;

        Ok(Some(radius))
    }
}
