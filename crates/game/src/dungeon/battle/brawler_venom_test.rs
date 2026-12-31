/// 按 653505、653520 分开检验留在范围、首次离开和继续远离。观察席仅安装 0E。
#[test]
fn fighter_brawler_venom_poison_area_control() -> Result<()> {
    use crate::{
        character::{StateRequest, state::CharacterState},
        jobs::fighter::FighterState,
        random::SeededRandom,
    };
    let a = crate::test_archive()?;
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
