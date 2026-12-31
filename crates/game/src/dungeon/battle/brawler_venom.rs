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

/// 按 653505、653520 分开检验留在范围、首次离开和继续远离。观察席仅安装 0E。
#[test]
fn fighter_brawler_venom_poison_area_control() -> Result<()> {
    use crate::{
        character::{StateRequest, state::CharacterState},
        jobs::fighter::FighterState,
        random::SeededRandom,
    };
    let a = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let owner = [0x111, 7];
    let target = [0x111, 9];
    let mut caster = PlayerCharacter::load_job(&a, 1, [400., 230., 0.], 0, 0, 60, 3)?;
    caster.install_skills(&a, &[[64, 1]])?;
    caster.runtime.network_identity = Some(owner);
    caster.objects.install_scene(owner, false, [].into());
    caster.update(0, &Default::default(), None)?;
    caster.runtime.physics.axes[2].position = 120.;
    caster.receive_state(&StateRequest {
        state: CharacterState::for_job(FighterState::PoisonMist),
        arguments: vec![],
        priority: 1,
        sent: false,
    })?;
    for now in (10..=1800).step_by(10) {
        caster.update(now, &Default::default(), None)?;
        caster.apply_local_notifications()?;
    }
    let mut requests = vec![];
    request(&caster, 1, &mut requests)?;
    let req = requests.first().context("毒雾未查询范围")?;
    let field = req.pulse.as_ref().context("毒雾未创建")?;
    let mut victim = PlayerCharacter::load_job(&a, 1, [400., 230., 0.], 0, 0, 60, 3)?;
    let mut peer = PlayerCharacter::load_job(&a, 1, [400., 230., 0.], 0, 0, 60, 3)?;
    for p in [&mut victim, &mut peer] {
        p.runtime.network_identity = Some(target);
        p.update(1800, &Default::default(), None)?;
    }
    peer.runtime.controlling = false;
    victim.runtime.damage.clock = || 0;
    victim.runtime.damage.random.borrow_mut().seed = (0..)
        .find(|&seed| SeededRandom { seed }.next_value() % 10000 < 10)
        .unwrap();
    character(&mut peer, 2, req, 1800)?;
    character(&mut victim, 1, req, 1800)?;
    assert!(!victim.runtime.has_active_status(ActiveStatus::Poison));
    assert!(!peer.runtime.has_active_status(ActiveStatus::Poison));
    character(&mut victim, 2, req, 1800)?;
    let out = &victim.runtime.resources.statuses.outgoing;
    assert_eq!(out.len(), 1);
    assert_eq!(
        (out[0].source, out[0].parent),
        (Some(field.source), Some(owner))
    );
    peer.runtime
        .receive_active_status(&out[0], area_source(req.source, field))?;
    assert!(peer.runtime.has_active_status(ActiveStatus::Poison));
    assert!(peer.runtime.resources.statuses.outgoing.is_empty());
    for (now, x, start) in [(1900, 400., 1800), (2000, 900., 2000), (2100, 900., 2000)] {
        victim.runtime.physics.axes[0].position = x;
        character(&mut victim, 2, req, now)?;
        let states = &victim.runtime.resources.statuses;
        assert_eq!(states.outgoing.len(), 1);
        let slot = &states.get(ActiveStatus::Poison).instances;
        assert_eq!(slot.len(), 1);
        assert_eq!(slot[0].started, start);
    }
    Ok(())
}
