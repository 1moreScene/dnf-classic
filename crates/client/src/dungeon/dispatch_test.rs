use super::*;
use dnf_game::character::{StateRequest, casting::Casting, state::CharacterState};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, HP_DAMAGE, SET_STATE, USE_SKILL,
};

/// 在原技能建立的母弹和子物件上派发本机包，混入创建、动作、销毁和用技回送。
fn mixed(stop: bool, silver: bool, two_targets: bool) -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let count = if two_targets { 2 } else { 1 };
    let (mut room, mut active) = at_spitfire_test::setup_targets(&mut assets, 98, true, count)?;
    let battle = &mut room.combat.battle;
    let m = battle.monsters.first_mut().context("missing target")?;
    let target = m.identity();
    assert_eq!(m.master(), Some(active.actor_id));
    m.hp = 1000000;
    let p = &mut active.player;
    let owner = p.runtime.network_identity.unwrap();
    if silver {
        p.install_skills(&assets.pvf, &[[30, 1], [57, 5], [98, 1], [99, 1]])?;
        p.runtime.skill_input.entries[0] = Some(30);
        let mut keys = BindingInputContext::default();
        for t in (0..=1500).step_by(10) {
            keys.primary
                .set_key(p.skill_environment.bindings.shortcuts[0], t == 10);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut keys, &mut p.runtime, true);
            p.update(t, &held, None)?;
            p.apply_local_notifications()?;
        }
        assert!(p.runtime.common_skills.active(30));
    }
    let skill = &p.runtime.skills.skills[&98];
    let prep = Casting::arguments(
        98,
        skill.casting_time(&mut p.skill_environment),
        skill.static_data(0, Some(&mut p.skill_environment)),
        1,
    );
    for arguments in [prep.to_vec(), vec![1]] {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    let mut landed = None;
    let start = p.runtime.resources.now_ms;
    for now in (start..=start + 5000).step_by(20) {
        let p = &mut active.player;
        p.runtime.resources.now_ms = now;
        p.objects.advance(now, [0; 3], true)?;
        let mut created = Vec::new();
        p.objects.publish_creations(0, &mut created)?;
        if landed.is_some_and(|t| now < t) {
            continue;
        }
        if silver && landed.is_some() {
            // 银弹只固定测试输入，弹体、物件 15h 和接触参数来自正式的装填及普攻。
            for (state, arguments) in [
                (CharacterState::Standing, vec![]),
                (CharacterState::NormalAttack, vec![0, 0]),
            ] {
                p.receive_state(&StateRequest {
                    state,
                    arguments,
                    priority: 1,
                    sent: true,
                })?;
            }
            for t in (now + 5..now + 900).step_by(5) {
                p.update(t, &Default::default(), None)?;
                p.apply_local_notifications()?;
                p.objects.publish_creations(0, &mut created)?;
                if p.objects.instances.iter().any(|o| o.silver_bullet()) {
                    break;
                }
            }
            assert!(p.objects.instances.iter().any(|o| o.silver_bullet()));
        }
        let index = if landed.is_none() { 22278 } else { 22280 };
        let Some(o) = p.objects.instances.iter().find(|o| {
            if silver && landed.is_some() {
                o.silver_bullet()
            } else {
                o.definition.index == index && !o.attack_boxes().is_empty()
            }
        }) else {
            continue;
        };
        let source = o.id;
        let entry_identity = o
            .local_identity()
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        let packet = HitPacket {
            attacker: o.local_identity(),
            target,
            contact_x_bits: 480f32.to_bits(),
            contact_remaining: [60, 20, 1, 1, 1],
            stuck: false,
            random_seed: 128,
        };
        let entry = SubmittedContact::capture(o, owner, packet);
        let stopped = stop && landed.is_some();
        let o = p
            .objects
            .instances
            .iter_mut()
            .find(|o| o.id == source)
            .unwrap();
        o.piercing_power = stopped.then_some(0);
        let bolt = p
            .objects
            .instances
            .iter_mut()
            .find(|o| o.triggered_contact())
            .unwrap();
        bolt.attack.as_mut().unwrap().stuck = -1000.;
        let id = bolt.local_identity();
        let app = &mut room.combat.application;
        app.received.clear();
        app.display.clear();
        if two_targets && landed.is_some() {
            // 原 51CC50 仍能查到已申请 17h 的弹。第二个目标未附着雷击。
            let other = &mut room.combat.battle.monsters[1];
            other.hp = 1000000;
            let other_id = other.identity();
            let mut packet = entry.packet.clone();
            packet.target = other_id;
            let o = p.objects.instances.iter().find(|o| o.id == source).unwrap();
            app.local.post(Delivery::Contact(entry));
            app.local.post(Delivery::Contact(SubmittedContact::capture(
                o, owner, packet,
            )));
            room.dispatch_local(&mut active, &assets.pvf)?;
            let app = &mut room.combat.application;
            assert_eq!(
                std::mem::take(&mut app.received),
                [HIT, HIT, DESTROY_OBJECT, HP_DAMAGE]
            );
            assert_eq!(app.local.pending(), 2);
            let second_hp = room.combat.battle.monsters[1].hp;
            assert!(second_hp < 1000000);
            active.player.objects.advance(now + 1, [0; 3], true)?;
            room.dispatch_local(&mut active, &assets.pvf)?;
            let app = &room.combat.application;
            assert_eq!(app.received, [HIT, HP_DAMAGE, HP_DAMAGE]);
            assert_eq!(app.display[1].0.target, other_id);
            assert_eq!(app.display[1].0.hp, second_hp);
            assert_eq!(app.display[2].0.attacker, id);
            assert_eq!(app.local.pending(), 0);
            return Ok(());
        }
        if silver && landed.is_some() {
            app.local.post(Delivery::Contact(entry));
            for (expected, left) in [
                (vec![HIT, CREATE_PASSIVE_OBJECT, DESTROY_OBJECT], 3),
                (vec![HP_DAMAGE, HIT, HIT, HP_DAMAGE, DESTROY_OBJECT], 1),
                (vec![HP_DAMAGE], 0),
            ] {
                room.dispatch_local(&mut active, &assets.pvf)?;
                let app = &mut room.combat.application;
                assert_eq!(std::mem::take(&mut app.received), expected);
                assert_eq!(app.local.pending(), left);
            }
            let app = &room.combat.application;
            assert_eq!(app.display.len(), 3);
            assert_eq!(app.display[1].0.attacker, id);
            assert_eq!(app.display[2].0.hp, room.combat.battle.monsters[0].hp);
            return Ok(());
        }
        app.local.post(Delivery::Applied(SET_STATE));
        app.local.post(Delivery::Applied(CREATE_PASSIVE_OBJECT));
        app.local.post(Delivery::Contact(entry));
        app.local.post(Delivery::Applied(DESTROY_OBJECT));
        app.local.post(Delivery::Applied(USE_SKILL));
        let before = room.combat.battle.monsters[0].hp;
        room.dispatch_local(&mut active, &assets.pvf)?;
        let app = &mut room.combat.application;
        let mut expected = vec![
            SET_STATE,
            CREATE_PASSIVE_OBJECT,
            HIT,
            DESTROY_OBJECT,
            USE_SKILL,
        ];
        if stopped {
            expected.push(DESTROY_OBJECT);
        }
        expected.push(HP_DAMAGE);
        if landed.is_some() && !stopped {
            expected.push(HIT);
        }
        assert_eq!(app.received, expected);
        assert_eq!(app.display.len(), 1);
        let hp = room.combat.battle.monsters[0].hp;
        assert!(hp < before);
        if landed.is_none() {
            landed = Some(now + 200);
            continue;
        }
        assert_eq!(app.local.pending(), 1);
        assert_eq!(hp == app.display[0].0.hp, stopped);
        app.received.clear();
        if stopped {
            // 此刻 17h 已回送，51DE10 尚未摘除。下一次场景更新才回收，不能重复发布 17h。
            let p = &mut active.player;
            assert!(p.objects.instances.iter().any(|o| o.id == source
                && !o.dead
                && !o.attack_enabled
                && !o.damage_box_enabled
                && o.attack_boxes().is_empty()
                && o.damage_boxes().is_empty()));
            p.objects.advance(now + 1, [0; 3], true)?;
            assert!(!p.objects.instances.iter().any(|o| o.id == source));
            let mut messages = Vec::new();
            p.objects.publish_removals(&mut messages)?;
            assert!(
                !messages
                    .iter()
                    .any(|m| m.opcode == DESTROY_OBJECT && m.body == entry_identity)
            );
        }
        room.dispatch_local(&mut active, &assets.pvf)?;
        let app = &room.combat.application;
        assert_eq!(
            app.received,
            if stopped {
                vec![HIT, HP_DAMAGE]
            } else {
                vec![HP_DAMAGE]
            }
        );
        assert_eq!(app.display[1].0.attacker, id);
        let after = room.combat.battle.monsters[0].hp;
        assert_eq!(app.display[1].0.hp, after);
        assert_eq!(after < hp, stopped);
        assert_eq!(app.local.pending(), 0);
        return Ok(());
    }
    anyhow::bail!("no secondary hit")
}

/// 桌面和移动共用的客户端收件，首轮按初始长度加二，末尾的伤害只在下一轮显示一次。
#[test]
fn at_spitfire_emp_mixed_dispatch() -> Result<()> {
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(|| {
            mixed(false, false, false)?;
            mixed(true, false, false)?;
            mixed(true, true, false)?;
            mixed(true, false, true)
        })?
        .join()
        .unwrap()
}
