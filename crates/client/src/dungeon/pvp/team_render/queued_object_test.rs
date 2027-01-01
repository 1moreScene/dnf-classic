//! 练习场的 13h 到期时，判交所用的短时物件可能已经从场景回收。
use super::*;
use dnf_game::{
    character::{StateRequest, state::CharacterState},
    jobs::fighter::FighterState,
};
use dnf_protocol::pvp::PRACTICE;

/// 从金刚碎的实际落地动作产生内外圈，只让外圈命中，返回相对落地的扣血时刻和扣血量。
fn earth_break(assets: &mut Assets, maps: &MapCatalog, delay: u32) -> Result<(i32, i32)> {
    let mut roster = [(EMPTY, OPEN); 8];
    roster[1] = (11, 1);
    let skills = Some((11, 1, 0, vec![[86, 1]]));
    let (mut room, mut actor, _) = setup_players(assets, roster, maps, 50025, 11, skills)?;
    let p = room.pvp.as_mut().unwrap();
    p.info.state.mode = PRACTICE;
    p.info.seats.mode = PRACTICE;
    room.install_practice(assets, maps, &mut actor, 5301, false, 0)?;
    room.practice_settings(&mut actor, [true; 5], delay)?;
    let p = room.pvp.as_mut().unwrap();
    p.opening.age = START_MS;
    p.install_participation(&mut actor, 41000)?;
    let apc = room.combat.battle.practice_apc_mut().unwrap();
    for player in [&mut actor.player, &mut apc.player] {
        let r = &mut player.runtime;
        r.damage.clock = || 0;
        r.damage.random.borrow_mut().seed = dnf_game::random::INITIAL_GLOBAL_RANDOM_SEED;
        r.regeneration_scene.pvp_elapsed_ms = Some(41000);
        r.set_pvp_standing_protection(false);
        r.attributes.set_base("[stuck resistance]", -100000)?;
        r.attributes.set_base("[hp max]", 100000)?;
        r.assign_hp(100000, true);
        for (axis, pos) in r.physics.axes.iter_mut().zip([300., 300., 0.]) {
            axis.position = pos;
            axis.velocity = 0.;
        }
        player.update(41000, &Default::default(), None)?;
    }
    actor.player.runtime.resources.facing = MovementDirection::Right;
    actor.player.receive_state(&StateRequest {
        state: CharacterState::for_job(FighterState::EarthBreak),
        arguments: vec![4],
        priority: 1,
        sent: true,
    })?;
    let mut now = 41000;
    let (id, x, y) = loop {
        now += 10;
        assert!(now <= 43200, "未创建金刚碎外圈");
        actor.player.update(now, &Default::default(), None)?;
        actor.player.apply_local_notifications()?;
        if let Some(o) = actor
            .player
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 21032)
        {
            // EarthBreakIn 和 EarthBreakOut 的首帧横向半径分别为 50 和 125。
            let [x, y, _] = o.position();
            break (o.local_identity(), x as f32 + 100. * o.body_scale(), y);
        }
    };
    apc.player.runtime.physics.axes[0].position = x;
    apc.player.runtime.physics.axes[1].position = y as f32;
    apc.player.runtime.resources.facing = MovementDirection::Left;
    let initial = apc.player.runtime.hp.value;
    let mut hp = initial;
    let mut contact = None;
    let mut loss = None;
    for age in (0..=900).step_by(10) {
        let time = now + age;
        if age != 0 {
            actor.player.update(time, &Default::default(), None)?;
            actor.player.apply_local_notifications()?;
        }
        actor.player.runtime.attributes.stuck_on_attack = -1000.;
        // 外圈 130ms 后不再有攻击框，260ms 自然移除。交付前后及同帧重扫均不能恢复它。
        for _ in 0..2 {
            if delay != 0 && age >= 260 {
                assert!(
                    actor
                        .player
                        .objects
                        .instances
                        .iter()
                        .all(|o| o.definition.index != 21032),
                    "外圈未回收或重新出现，age={age}"
                );
            }
            room.attack_apcs(&mut actor, time)?;
            let queue = &room
                .pvp
                .as_ref()
                .unwrap()
                .practice
                .as_ref()
                .unwrap()
                .incoming;
            let apc = room.combat.battle.practice_apc().unwrap();
            let r = &apc.player.runtime;
            if !queue.is_empty() {
                assert_eq!(queue.len(), 1);
                assert_eq!(r.hp.value, initial);
                contact.get_or_insert(age);
            }
            if hp != r.hp.value {
                assert!(queue.is_empty());
                assert_eq!(r.damage.last_collision, Some(id));
                assert!(r.hp.value < hp);
                assert!(loss.replace((age, hp - r.hp.value)).is_none(), "重复扣血");
                hp = r.hp.value;
            }
        }
    }
    let loss = loss.context("金刚碎外圈没有结算伤害")?;
    let apc = room.combat.battle.practice_apc().unwrap();
    let reports = &apc.player.runtime.damage.reports;
    assert_eq!(reports.len(), 1, "单次外圈接触只应产生一份 14h");
    assert_eq!(
        (reports[0].attacker, reports[0].target),
        (id, apc.identity())
    );
    assert_eq!((reports[0].hp, reports[0].applied), (hp, loss.1));
    if delay != 0 {
        assert_eq!(loss.0, contact.context("未登记外圈接触")? + delay as i32);
    }
    Ok(loss)
}

/// 300ms 延迟仅改变到达时刻，已回收的外圈仍须按最初的接触恰好扣一次血。
#[test]
fn fighter_earth_break_practice_queued_object() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let (at, damage) = earth_break(&mut assets, &maps, 0)?;
    assert_eq!(earth_break(&mut assets, &maps, 300)?, (at + 300, damage));
    Ok(())
}

/// 按键装填银弹后普攻一次。父弹交付时才产生 42006，两个接触分别经过练习延迟。
#[test]
fn at_spitfire_silver_practice_queued_object() -> Result<()> {
    use dnf_game::{character::input::LogicalKey, input::BindingInputContext};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[1] = (11, 1);
    let mut baseline = None;
    for delay in [0, 300] {
        let skills = Some((11, 5, 0x14, vec![[30, 5], [99, 1]]));
        let (mut room, mut actor, _) =
            setup_players(&mut assets, roster, &maps, 50025, 11, skills)?;
        let p = room.pvp.as_mut().unwrap();
        p.info.state.mode = PRACTICE;
        p.info.seats.mode = PRACTICE;
        room.install_practice(&mut assets, &maps, &mut actor, 5301, false, 0)?;
        room.practice_settings(&mut actor, [true; 5], delay)?;
        let p = room.pvp.as_mut().unwrap();
        p.opening.age = START_MS;
        p.install_participation(&mut actor, 41000)?;
        let apc = room.combat.battle.practice_apc_mut().unwrap();
        for (player, x) in [(&mut actor.player, 360.), (&mut apc.player, 510.)] {
            let r = &mut player.runtime;
            r.damage.clock = || 0;
            r.damage.random.borrow_mut().seed = dnf_game::random::INITIAL_GLOBAL_RANDOM_SEED;
            r.regeneration_scene.pvp_elapsed_ms = Some(41000);
            r.set_pvp_standing_protection(false);
            r.attributes.set_base("[stuck resistance]", -100000)?;
            for (axis, pos) in r.physics.axes.iter_mut().zip([x, 300., 0.]) {
                axis.position = pos;
                axis.velocity = 0.;
            }
            player.update(41000, &Default::default(), None)?;
        }
        let mut hp = apc.player.runtime.hp.value;
        let mut keyboard = BindingInputContext::default();
        actor.player.runtime.resources.facing = MovementDirection::Right;
        actor.player.runtime.skill_input.entries[0] = Some(30);
        let (mut parent, mut child) = (None, None);
        let mut losses = vec![];
        for now in (41010..=44500).step_by(10) {
            let gunner = &mut actor.player;
            let b = &mut gunner.skill_environment.bindings;
            keyboard.primary.set_key(b.shortcuts[0], now == 41010);
            keyboard
                .primary
                .set_key(b.keys[&(LogicalKey::Attack as i32)].key, now == 42610);
            let keys = b.sample(&mut keyboard, &mut gunner.runtime, true);
            gunner.update(now, &keys, None)?;
            room.combat
                .battle
                .install_player_native_targets(&mut [&mut *gunner])?;
            gunner.apply_local_notifications()?;
            gunner.runtime.attributes.stuck_on_attack = -1000.;
            if let Some(o) = gunner.objects.instances.iter().find(|o| o.silver_bullet()) {
                parent.get_or_insert(o.local_identity());
            }
            // 第二遍扫描可拾取刚创建的子物件，但不可再次命中同一父弹。
            for _ in 0..2 {
                room.attack_apcs(&mut actor, now)?;
                if let Some(o) = actor
                    .player
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 42006)
                {
                    assert_eq!(*child.get_or_insert(o.local_identity()), o.local_identity());
                }
                let a = room.combat.battle.practice_apc().unwrap();
                let r = &a.player.runtime;
                for report in r.damage.reports.iter().skip(losses.len()) {
                    assert_eq!(report.target, a.identity());
                    assert!(report.applied > 0);
                    assert_eq!(report.hp, hp - report.applied);
                    losses.push((now, report.applied));
                    hp = report.hp;
                }
                assert_eq!(hp, r.hp.value);
            }
        }
        let a = room.combat.battle.practice_apc().unwrap();
        let reports = &a.player.runtime.damage.reports;
        assert_eq!(
            reports.len(),
            2,
            "delay={delay} 父弹={parent:?} 子弹={child:?} 实扣={losses:?}"
        );
        assert_ne!(parent, child);
        assert_eq!(Some(reports[0].attacker), parent);
        assert_eq!(Some(reports[1].attacker), child);
        let elapsed = delay as i32;
        let amounts = [
            (losses[0].0 - elapsed, losses[0].1),
            (losses[1].0 - 2 * elapsed, losses[1].1),
        ];
        assert_eq!(*baseline.get_or_insert(amounts), amounts, "delay={delay}");
    }
    Ok(())
}
