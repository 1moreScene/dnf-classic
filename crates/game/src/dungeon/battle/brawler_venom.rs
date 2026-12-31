//! 653410 由受击者的控制席结算。按双标识分开判定，避免来源玩家与随身 OBJ 重复处理。
use crate::global::object::IsMyControlObject;
use crate::global::status::{IsSetActiveStatus, ReleaseActiveStatus};
use super::*;
use crate::{
    attack::AttackActiveStatus,
    character::active_status::{ActiveStatus, ActiveStatusSource, ActiveStatuses},
    jobs::fighter::brawler_venom::Field,
};

struct Request {
    source: ActiveStatusSource,
    team: u16,
    pulse: Option<Field>,
    finish: Vec<([u16; 2], [AttackActiveStatus; 2])>,
}

/// 6530A0 只在未找到本雾的中毒记录时尝试 +424。在雾内保留原时钟，离开才调用 +20 重启期限。
fn needs_poison(
    states: Option<&mut ActiveStatuses>,
    field: &Field,
    leaving: bool,
    now: i32,
) -> bool {
    let kind = ActiveStatus::Poison;
    let Some(states) = states else {
        return true;
    };
    let Some(i) = states
        .get(kind)
        .instances
        .iter()
        .position(|v| crate::global::status::GetAppendageAttacker(v) == Some(field.source))
    else {
        return true;
    };
    if leaving {
        states.set_duration(kind, i, field.poison.duration, now);
    }
    false
}

/// 6ECD9C 同一目标只消费一次。离场目标没有对应项，回收时丢弃。
fn request(p: &PlayerCharacter, team: u16, out: &mut Vec<Request>) -> Result<()> {
    let pulse = p.take_mist_pulse();
    let finish = p.take_spin_targets();
    if pulse.is_some() || !finish.is_empty() {
        out.push(Request {
            source: ActiveStatusSource::character(&p.runtime)?,
            team,
            pulse,
            finish,
        });
    }
    Ok(())
}

/// 4BF9E0 的来源是 OBJ，伤害归属是创建者。
fn area_source(mut source: ActiveStatusSource, field: &Field) -> ActiveStatusSource {
    source.parent = source.identity;
    source.identity = Some(field.source);
    source
}

/// 6ECD9C 解除长眩晕后才请求收招眩晕与独立中毒。
fn character(target: &mut PlayerCharacter, team: u16, req: &Request, now: i32) -> Result<()> {
    let r = &mut target.runtime;
    if !IsMyControlObject(r) || r.hp.dead || team == req.team {
        return Ok(());
    }
    if let Some(field) = &req.pulse
        && let Some(id) = r.network_identity
        && let Some(leaving) = field.scan(id, r.position())
        && needs_poison(Some(&mut r.resources.statuses), field, leaving, now)
    {
        IsSetActiveStatus(r, &field.poison, area_source(req.source, field))?;
    }
    for (id, slots) in &req.finish {
        if Some(*id) != r.network_identity {
            continue;
        }
        ReleaseActiveStatus(r, ActiveStatus::Stun, true)?;
        for slot in slots {
            IsSetActiveStatus(r, slot, req.source)?;
        }
    }
    Ok(())
}

impl Battle {
    /// 653528 同队职业 3 的伪装与 653520 敌方的定期范围请求分别执行。接收席不重投控制席的异常。
    pub(super) fn advance_brawler_venom(
        &mut self,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        now: i32,
    ) -> Result<()> {
        let mut requests = vec![];
        let mut fields = vec![];
        let team = player.runtime.combat_team();
        let all = std::iter::once((&*player, team))
            .chain(
                others
                    .iter()
                    .map(|p| (*p, p.runtime.combat_team())),
            )
            .chain(
                self.apcs
                    .iter()
                    .filter(|a| !a.unsummoning() && !a.acknowledged)
                    .map(|a| (&a.player, a.team)),
            );
        for (p, t) in all.clone() {
            request(p, t, &mut requests)?;
            if let Some(field) = p.mist_field() {
                fields.push((t, field));
            }
        }
        for (p, t) in all {
            p.set_mist_hidden(
                fields
                    .iter()
                    .any(|(owner, f)| *owner == t && f.contains(p.runtime.position())),
            );
        }
        for req in &requests {
            character(player, team, req, now)?;
            for a in &mut self.apcs {
                if !a.unsummoning() && !a.acknowledged {
                    character(&mut a.player, a.team, req, now)?;
                }
            }
            for m in &mut self.monsters {
                if !m.active()
                    || m.acknowledged
                    || m.hp <= 0
                    || m.master() != Some(self.roster.local)
                    || m.team() == req.team
                {
                    continue;
                }
                if let Some(field) = &req.pulse
                    && let Some(leaving) = field.scan(m.identity(), m.position())
                    && needs_poison(m.statuses.as_deref_mut(), field, leaving, now)
                {
                    m.install_hit_statuses(
                        &mut player.runtime,
                        std::slice::from_ref(&field.poison),
                        field.source,
                        Some(area_source(req.source, field)),
                        now,
                        None,
                        false,
                        false,
                    )?;
                }
                for (id, slots) in &req.finish {
                    if *id != m.identity() {
                        continue;
                    }
                    let Some(owner) = req.source.identity else {
                        continue;
                    };
                    m.monster_statuses(&player.runtime.resources.statuses)
                        .request_monster_status(
                            *id,
                            ActiveStatus::Stun,
                            &Default::default(),
                            req.source,
                            now,
                        )?;
                    m.install_hit_statuses(
                        &mut player.runtime,
                        slots,
                        owner,
                        Some(req.source),
                        now,
                        None,
                        false,
                        false,
                    )?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
include!("brawler_venom_test.rs");
