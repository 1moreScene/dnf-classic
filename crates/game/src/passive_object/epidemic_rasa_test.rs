/// 预警、附身和两次异常通知之间更换装备并改变有效等级，确认每个读取时点独立。
#[test]
fn epidemic_rasa_live_skill() -> Result<()> {
    use crate::skill::{SkillDataSource, SkillModification};
    let pvf = crate::test_archive()?;
    let mut actor = crate::jobs::player::PlayerCharacter::load_job(&pvf, 0, [0.; 3], 0, 0, 60, 2)?;
    actor.install_skills(&pvf, &[[75,1]])?;
    let skill = &actor.runtime.skills.skills[&75];
    let mut data = [0;12];
    let lifetime = crate::global::skill::GetLevelData(skill, 1, 1, None);
    let interval = crate::global::skill::GetLevelData(skill, 5, 1, None);
    data[..2].copy_from_slice(&(lifetime as u16).to_le_bytes());
    data[2..4].copy_from_slice(&(interval as u16).to_le_bytes());
    let id = actor.objects.create(Arc::new(ObjectDefinition::load(&pvf, 20042)?), [0.;3], true, 0)?;
    actor.objects.start_rasa(id, Box::new(Parameters { data, seed:0 }), 0)?;
    let equip = |index, amount| SkillModification {
        job:0, mode:14, source:SkillDataSource::LevelInfo, skill:75, index, operation:0, amount,
    };
    let modifier = &mut actor.skill_environment.modifier;
    let skills = &mut actor.runtime.skills;
    skills.skills.get_mut(&75).unwrap().level = 2;
    modifier.slots[0].equipment = vec![equip(3, 97), equip(19, 123), equip(5, 99)];
    let child = &mut actor.objects.instances[0];
    let r = child.rasa.as_deref().unwrap();
    assert_eq!((r.expires, r.interval), (lifetime, interval));
    let recipient = [0x111, 2];
    child.bind_rasa(recipient, TargetKind::Normal, [1.;2], 90, 1000, &mut SkillSource { skills, modifier })?;
    let skill = &skills.skills[&75];
    let duration = crate::global::skill::GetLevelData(skill, 19, 2, None) + 123;
    let defense = -(crate::global::skill::GetLevelData(skill, 3, 2, None) + 97) as f32;
    let r = child.rasa.as_deref().unwrap();
    assert_eq!(r.expires, 1000 + duration);
    assert_eq!(r.bound.as_ref().unwrap().effects[1].value, defense);
    child.rasa_state(&[], 1100, None)?;
    for (now, rank, delta) in [(1200, 3, 51), (1300, 1, 20)] {
        skills.skills.get_mut(&75).unwrap().level = rank;
        modifier.slots[0].equipment = vec![equip(9,delta)];
        child.rasa_state(&[2], now, Some(&mut SkillSource { skills, modifier }))?;
        let status = &child.attack.as_ref().unwrap().active_status[0];
        let skill = &skills.skills[&75];
        assert_eq!(status.level, crate::global::skill::GetLevelData(skill, 7,rank,None));
        assert_eq!(status.parameters, [crate::global::skill::GetLevelData(skill, 9,rank,None)+delta]);
        let r = child.rasa.as_deref().unwrap();
        assert_eq!(r.bound.as_ref().unwrap().effects[1].value, defense);
        assert_eq!(r.interval, interval);
    }
    let mut fields = crate::character::equipment_effects::AuraChanges::default();
    fields.character(recipient, &actor.runtime);
    actor.objects.collect_rasa(&mut Vec::new(), &mut fields);
    let rows = fields.status_changes(Some(recipient), 1300).collect::<Vec<_>>();
    assert_eq!(rows.iter().map(|(change, _)| change.kind).collect::<Vec<_>>(), [10, 5, 34]);
    assert_eq!(rows[1].0.value, defense);
    assert!(rows.iter().all(|(_, ms)| *ms == duration - 300));
    assert_eq!(fields.status_changes(Some(recipient), 1000 + duration).count(), 0);
    assert_eq!(fields.status_changes(Some([0x111, 1]), 1300).count(), 0);
    Ok(())
}

/// 检查实物 SKL 三组列号和等级倍率顺序，避免仅覆盖当前房间种子命中的一个分支。
#[test]
fn epidemic_rasa_status_columns() -> Result<()> {
    let pvf = crate::test_archive()?;
    let mut player = crate::jobs::player::PlayerCharacter::load_job(&pvf, 0, [0.; 3], 0, 0, 60, 2)?;
    player.install_skills(&pvf, &[[75, 1]])?;
    let mut params = SkillSource {
        skills: &player.runtime.skills,
        modifier: &mut player.skill_environment.modifier,
    };
    for (status, extra) in [(2, vec![350]), (5, vec![80, 3]), (11, vec![350])] {
        let a = params.status(status)?;
        assert_eq!(
            (a.status, a.probability, a.level, a.duration, a.parameters),
            (status, 100., 36, 10000, extra)
        );
    }
    assert!(params.status(18).is_err());
    for (kind, effect) in [
        (TargetKind::Normal, -3000.),
        (TargetKind::Champion, -2400.),
        (TargetKind::Hell, -1500.),
        (TargetKind::Special, -1800.),
        (TargetKind::Boss, -1500.),
    ] {
        assert_eq!(params.changes(kind, [1.; 2])[1].value, effect);
    }
    assert_eq!(
        params
            .changes(TargetKind::Normal, [1., 7.])
            .map(|c| c.value),
        [-40., -428., -25.]
    );
    Ok(())
}

impl ObjectWorld {
    /// 双端测试按身份读取与选择器共用的一次扫描结果。
    pub(crate) fn rasa_slots(&self, id: Identity) -> [bool; 3] {
        self.rasa_occupancy().get(&id).copied().unwrap_or_default()
    }
}
