//! Python 离线回归探针。对固定 PVF 中每个展开动画驱动真实职业动作与粒子实例。
use anyhow::{Context, Result, ensure};
use dnf_game::{character::action_entry::ActionMotion, jobs::player::PlayerCharacter};
use dnf_pvf::{
    Archive,
    character::Document,
    equipment::{Catalog, JOBS},
};

/// 逐件应用每个选择项，再将每种徽章放入真实方案允许的孔，检查属性接收端。
fn probe_bonuses(archive: &Archive, catalog: &Catalog) -> Result<[usize; 3]> {
    use dnf_game::character::{attributes::CharacterAttributes, avatar::Bonuses};
    use dnf_protocol::player::EquippedItem;
    let mut bases = Vec::new();
    for job in 0..JOBS.len() as u8 {
        bases.push(CharacterAttributes::from_initial(
            &Document::for_job(archive, job)?.1,
        )?);
    }
    let mut count = 0;
    let mut options = 0;
    let mut targets = std::collections::BTreeMap::new();
    for (&id, e) in &catalog.0 {
        let Some(a) = &e.avatar else { continue };
        let job = (0..JOBS.len() as u8)
            .find(|&j| e.check_job(j).is_ok())
            .context("no playable job")?;
        let mut item = EquippedItem {
            slot: e.slot,
            id,
            additional: 0,
            attribute: 0,
            durability: 0,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![0; 30],
        };
        count += 1;
        for option in 0..a.select_ability.len().max(1) {
            item.durability = u16::try_from(option)?;
            Bonuses::collect(catalog, job, std::slice::from_ref(&item))?
                .apply(&mut bases[job as usize].clone())
                .with_context(|| format!("avatar {id} option {option}"))?;
            options += 1;
        }
        for plan in a.socket_plans()? {
            for (slot, &mask) in plan.iter().enumerate().filter(|(_, m)| **m != 0) {
                targets
                    .entry(mask)
                    .or_insert_with(|| (job, item.clone(), plan, slot));
            }
        }
    }
    for (&id, jewel) in &catalog.1.jewels {
        let (job, mut item, plan, slot) = targets
            .iter()
            .find(|(mask, _)| **mask & jewel.mask != 0)
            .with_context(|| format!("no socket for jewel {id}"))?
            .1
            .clone();
        for (cell, mask) in item.avatar_sockets.chunks_exact_mut(6).zip(plan) {
            cell[..2].copy_from_slice(&mask.to_le_bytes());
        }
        item.avatar_sockets[slot * 6 + 2..slot * 6 + 6].copy_from_slice(&id.to_le_bytes());
        Bonuses::collect(catalog, job, &[item])?
            .apply(&mut bases[job as usize].clone())
            .with_context(|| format!("jewel {id}"))?;
    }
    Ok([count, options, catalog.1.jewels.len()])
}

/// 用真实稀有上衣和白金徽章对比原程序的逐条结算，包括临时记录的恢复。
fn probe_levels(archive: &Archive, catalog: &Catalog) -> Result<()> {
    use dnf_game::character::{avatar::Bonuses, character_entry::SkillLevelAdjustment};
    use dnf_protocol::player::EquippedItem;
    let mut player = PlayerCharacter::load_initial(archive, [0.; 3], 0, 0)?;
    let mut item = EquippedItem {
        slot: 3,
        id: 40681,
        additional: 1,
        attribute: 0,
        durability: 0,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![0; 30],
    };
    let plans = catalog
        .get(item.id)?
        .avatar
        .as_ref()
        .context("coat")?
        .socket_plans()?;
    let plan = plans
        .iter()
        .find(|p| p[0] & catalog.1.jewels[&2054].mask != 0)
        .context("socket")?;
    for (cell, mask) in item.avatar_sockets.chunks_exact_mut(6).zip(plan) {
        cell[..2].copy_from_slice(&mask.to_le_bytes());
    }
    item.avatar_sockets[2..6].copy_from_slice(&2054u32.to_le_bytes());
    for offset in [8, 14] {
        item.avatar_sockets[offset..offset + 4].copy_from_slice(&2057u32.to_le_bytes());
    }
    let bonus = Bonuses::collect(catalog, 0, &[item])?;
    let mut attributes = player.runtime.attributes.clone();
    let tags = [
        "[mp regen speed]",
        "[move speed]",
        "[attack speed]",
        "[cast speed]",
    ];
    let base = [0.9, 1.0, 1.1, 1.2];
    for (tag, initial) in tags.iter().zip(base) {
        attributes.set_multiplier(tag, initial)?;
    }
    bonus.apply(&mut attributes)?;
    let rates = tags
        .iter()
        .map(|tag| Ok(attributes.get(tag)?.multiplier.to_bits()))
        .collect::<Result<Vec<_>>>()?;
    let mut cases = Vec::new();
    for (learned, amount) in [(1, 0), (0, 0), (19, -1), (20, 0), (1, -5)] {
        let temporary = vec![SkillLevelAdjustment {
            job: SkillLevelAdjustment::COMMON_JOB,
            skill: 46,
            amount,
        }];
        player.runtime.character.temporary_skill_levels = temporary.clone();
        for _ in 0..2 {
            player.install_skills_with_equipment(
                archive,
                &[[46, learned], [5, 1]],
                &bonus.skills,
            )?;
            // 同一编号也出现在格斗家的徽章记录中，鬼剑士只能得到上衣的一级。
            ensure!(
                player.runtime.skills.skills[&5].level == 2,
                "wrong job bonus"
            );
        }
        let current = player.runtime.skills.skills[&46].levels();
        player.runtime.enter_common_action(
            dnf_game::character::action_entry::ActionEntryRequest {
                state: dnf_game::character::state::CharacterState::Standing,
                arguments: Vec::new(),
                reset_state_timer: true,
                reset_body_motion: true,
            },
        )?;
        ensure!(
            player.runtime.character.temporary_skill_levels.is_empty(),
            "temporary levels not cleared"
        );
        let worn = player.runtime.skills.skills[&46].levels();
        player.install_skills(archive, &[[46, learned]])?;
        let removed = player.runtime.skills.skills[&46].levels();
        let rows: Vec<_> = bonus
            .skills
            .iter()
            .chain(&temporary)
            .map(|r| (r.job, r.skill, r.amount))
            .collect();
        cases.push((
            learned,
            player.skill_environment.skill_maximum_levels[&46],
            rows,
            current,
            worn,
            removed,
        ));
    }
    println!("{}", serde_json::to_string(&(base, rates, cases))?);
    Ok(())
}

/// 对全部职业逐件装卸，重复同帧检查只允许发射一批。
fn main() -> Result<()> {
    let archive = Archive::from_bytes(
        std::fs::read(std::env::args().nth(1).context("PVF")?)?,
        &Default::default(),
    )?;
    let catalog = Catalog::load(&archive)?;
    if std::env::args().nth(2).as_deref() == Some("levels") {
        return probe_levels(&archive, &catalog);
    }
    let checked = probe_bonuses(&archive, &catalog)?;
    let mut records = Vec::new();
    for (&id, e) in &catalog.0 {
        let Some(a) = &e.avatar else { continue };
        let Some(expand) = &a.expand_ani else {
            continue;
        };
        let job = JOBS.iter().position(|&j| j == e.jobs[0]).context("job")? as u8;
        let (_, doc) = Document::for_job(&archive, job)?;
        let mut player = PlayerCharacter::load_job(&archive, job, [0.; 3], 0, 0, 1, 0)?;
        let original = player.runtime.resources.weapon_wav.clone();
        player
            .avatar_effect
            .install(&archive, &mut player.runtime, Some(a), &doc)
            .with_context(|| format!("effect {id}"))?;
        let motions = &mut player.runtime.resources.motions;
        let body = motions
            .body_motion(ActionMotion::NormalAttack, 0)
            .context("attack")?;
        motions.setCurrentAnimation(Some(body))?;
        motions.restart(0)?;
        motions.seek_frame(a.int_data[2], 0)?;
        motions.advance(0)?;
        ensure!(
            motions.getCurrentAnimation().and_then(|(_, ani)| ani.frame) == Some(a.int_data[2].try_into()?),
            "attack frame mismatch {id}"
        );
        player
            .advance_particles(&archive)
            .with_context(|| format!("advance {id}"))?;
        let count = player.particles.particles.len();
        player.advance_particles(&archive)?;
        ensure!(
            player.particles.particles.len() == count,
            "repeated effect {id}"
        );
        if !expand.custom_wav.is_empty() {
            ensure!(
                player.runtime.resources.weapon_wav == expand.custom_wav,
                "custom wav"
            );
        }
        player
            .avatar_effect
            .install(&archive, &mut player.runtime, None, &doc)?;
        ensure!(
            player.runtime.resources.weapon_wav == original,
            "sound not restored"
        );
        records.push((id, count));
    }
    println!("{}", serde_json::to_string(&(checked, records))?);
    Ok(())
}
