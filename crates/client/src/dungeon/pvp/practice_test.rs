//! 用真人席位、真实地图和 AIC 验证练习局的普通攻击碰撞与接收回调。
use super::*;
use dnf_game::character::input::LogicalKey;
use dnf_protocol::pvp::{OPEN, PRACTICE};

/// 普攻按键产生 13h，接触当帧保留原血量，到期后恰好一次扣血。重设保护不改变待交付顺序。
#[test]
fn practice_delivers_real_contact_after_selected_delay() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[1] = (11, 1);
    let (mut scene, mut actor, _) =
        team_render::setup_players(&mut assets, roster, &maps, 50025, 11, None)?;
    let p = scene.pvp.as_mut().unwrap();
    p.info.state.mode = PRACTICE;
    p.info.seats.mode = PRACTICE;
    scene.install_practice(&mut assets, &maps, &mut actor, 5301, false, 0)?;
    scene.practice_settings(&mut actor, [true; 5], 100)?;
    let p = scene.pvp.as_mut().unwrap();
    p.opening.age = 0;
    p.install_participation(&mut actor, ENTER_MS)?;
    let apc = scene.combat.battle.practice_apc_mut().unwrap();
    for (player, x) in [(&mut actor.player, 300.), (&mut apc.player, 350.)] {
        let r = &mut player.runtime;
        r.damage.clock = || 0;
        r.regeneration_scene.pvp_elapsed_ms = Some(0);
        for (axis, v) in r.physics.axes.iter_mut().zip([x, 300., 0.]) {
            axis.position = v;
            axis.velocity = 0.;
        }
        player.update(
            ENTER_MS,
            &Default::default(),
            Some(scene.world.collision_map()),
        )?;
    }
    actor.player.runtime.resources.facing = MovementDirection::Right;
    let hp = apc.player.runtime.hp.value;
    let mut contact = None;
    for step in 1..=100 {
        let now = ENTER_MS + 10 * step;
        let mut keys = std::collections::BTreeSet::new();
        if step == 1 {
            keys.insert(LogicalKey::Attack as i32);
        }
        actor
            .player
            .update(now, &keys, Some(scene.world.collision_map()))?;
        actor.player.apply_local_notifications()?;
        scene.attack_apcs(&mut actor, now)?;
        let queue = &scene
            .pvp
            .as_ref()
            .unwrap()
            .practice
            .as_ref()
            .unwrap()
            .incoming;
        let current = scene
            .combat
            .battle
            .practice_apc()
            .unwrap()
            .player
            .runtime
            .hp
            .value;
        if !queue.is_empty() {
            assert_eq!(queue.len(), 1);
            contact.get_or_insert(now);
        }
        if contact.is_some_and(|t| now == t + 100) {
            assert!(queue.is_empty());
            assert!(
                current < hp,
                "contact={contact:?}, hp={hp}, current={current}"
            );
            scene.attack_apcs(&mut actor, now)?;
            assert_eq!(
                scene
                    .combat
                    .battle
                    .practice_apc()
                    .unwrap()
                    .player
                    .runtime
                    .hp
                    .value,
                current
            );
            return Ok(());
        }
        assert_eq!(current, hp);
    }
    anyhow::bail!("ordinary attack did not reach the practice opponent")
}
