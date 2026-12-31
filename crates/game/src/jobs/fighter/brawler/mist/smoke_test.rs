/// 652930、6529B0 与 6541E9 检查先启动底层、随后引爆并重复注销时的登记寿命。
#[test]
fn fighter_brawler_venom_smoke_release() -> Result<()> {
    let pvf = super::super::tests::archive()?;
    let mut p = super::super::tests::actor(&pvf, false)?;
    let mut smoke = Smoke::load(&pvf)?;
    smoke.random.clock = || 0;
    let field = Field {
        source: [0x111, 7],
        position: p.runtime.position(),
        radius: crate::global::skill::GetIntData(&p.runtime.skills.skills[&MIST], 0, None) / 2,
        height: crate::global::skill::GetIntData(&p.runtime.skills.skills[&MIST], 1, None),
        poison: Default::default(),
        targets: Default::default(),
    };
    smoke.begin(&mut p.runtime, &field, true, 2)?;
    p.runtime.resources.now_ms = 5000;
    smoke.advance(&mut p.runtime, &mut p.objects, &mut p.effects)?;
    assert_eq!(p.objects.effects.len(), SMALL.len() + BIG.len());
    smoke.fade_bottom(5000);
    let small = smoke.clouds[0].release.unwrap();
    let big = &mut smoke.clouds[SMALL.len()];
    assert!(big.air_release.is_none());
    big.release = Some(5499);
    big.schedule_bottom(5025);
    big.schedule_bottom(5048);
    assert_eq!(big.release, Some(5025));
    smoke.fade_all(5100);
    let seed = smoke.random.state.borrow().seed;
    smoke.fade_all(5200);
    assert_eq!(smoke.random.state.borrow().seed, seed);
    assert_eq!(smoke.clouds[0].release, Some(small));
    let big = &smoke.clouds[SMALL.len()];
    assert_eq!(big.release, Some(5025));
    let air = big.air_release.unwrap();
    assert_eq!(Cloud::fade_value(Some(air), air + 996), Some(1));
    assert!(!big.ended(air + 996));
    assert!(big.ended(air + 997));
    let id = smoke.clouds[0].id.unwrap();
    for (now, registered) in [(small + 996, true), (small + 997, false), (6600, false)] {
        p.runtime.resources.now_ms = now;
        smoke.advance(&mut p.runtime, &mut p.objects, &mut p.effects)?;
        assert_eq!(
            p.objects.effects.iter().any(|e| e.registration == id),
            registered
        );
    }
    assert!(smoke.clouds.is_empty() && p.objects.effects.is_empty());
    Ok(())
}
