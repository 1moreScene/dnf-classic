//! 94 隐匿切割的正式判交、出血和 854×480 合成验证。
use super::*;
use crate::actor_hit::{HitTiming, attempt_player_hit};
use dnf_game::{
    character::{StateRequest, active_status::ActiveStatus, state::CharacterState},
    combat::{character_hit::receive_attack_hit, damage::DamageRules},
    jobs::gunner::GunnerState,
};

/// 使用 05 的普攻转刺踢触发 22265，测试模式只修改出血率与等级列。
fn cast(p: &mut PlayerCharacter, force_bleed: bool) -> Result<()> {
    if force_bleed {
        let columns = &mut p
            .runtime
            .skills
            .skills
            .get_mut(&94)
            .unwrap()
            .data
            .level_info;
        columns[0][0] = 1000;
        columns[1][0] = 90;
    }
    for (state, arguments) in [
        (CharacterState::NormalAttack, vec![0]),
        (CharacterState::for_job(GunnerState::FastKnee), vec![]),
    ] {
        p.receive_state(&StateRequest {
            state,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    assert_eq!(p.objects.instances.len(), 1);
    assert_eq!(p.objects.instances[0].definition.index, 22265);
    Ok(())
}

/// 同一切割穿过两名实际角色，既有历史拦截重复命中，独立的受体各消费一次出血。
#[test]
fn at_ranger_cut_hits() -> Result<()> {
    let pvf = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let rules = DamageRules::load(&pvf)?;
    for right in [true, false] {
        let mut a = PlayerCharacter::load_job(&pvf, 5, [300., 300., 0.], 0, 0, 60, 1)?;
        a.runtime.network_identity = Some([0x111, 10000]);
        a.objects.install_scene([0x111, 10000], false, [].into());
        a.runtime.resources.facing = if right {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        a.runtime.damage.clock = || 0;
        a.skill_environment.modifier.ai = Some(Default::default());
        a.install_skills(&pvf, &[[7, 5], [18, 1], [94, 1]])?;
        a.update(0, &Default::default(), None)?;
        cast(&mut a, true)?;
        a.runtime.attributes.stuck_on_attack = -1000.;
        a.runtime.controlling = false;
        let mut objects = std::mem::take(&mut a.objects.instances);
        let o = &mut objects[0];
        for (id, dx) in [(11, 45.), (12, 85.)] {
            let x = if right { 300. + dx } else { 300. - dx };
            let mut b = PlayerCharacter::load_job(&pvf, 0, [x, 300., 0.], 0, 0, 60, 0)?;
            b.runtime.network_identity = Some([0x111, id]);
            b.runtime.damage.clock = || 0;
            b.update(0, &Default::default(), None)?;
            let mut stuck = -1;
            let mut clock: fn() -> u32 = || 0;
            let hp = b.runtime.hp.value;
            let mut packets = 0;
            for (control, expected) in [(false, false), (true, true), (true, false)] {
                b.runtime.controlling = control;
                let result = attempt_player_hit(
                    &mut a,
                    &mut b,
                    Some(o),
                    None,
                    [100, 0],
                    HitTiming {
                        last_hit: None,
                        last_stuck: &mut stuck,
                        clock: &mut clock,
                    },
                )?;
                assert_eq!(
                    result.is_some(),
                    expected,
                    "target {id} controller={control}"
                );
                if let Some(packet) = result {
                    packets += 1;
                    let packet = dnf_protocol::peer::HitPacket::decode_body(&packet.encode_body())?;
                    assert_eq!(packet.attacker, o.local_identity());
                    assert!(!packet.stuck);
                    let feedback = receive_attack_hit(&packet, &mut a, &mut b, &rules, Some(o))?;
                    assert!(feedback.received && feedback.effect.is_some());
                }
            }
            assert_eq!(packets, 1, "target {id}");
            assert!(b.runtime.hp.value < hp);
            assert!(b.runtime.has_active_status(ActiveStatus::Bleeding));
            assert_eq!(
                b.runtime
                    .resources
                    .statuses
                    .outgoing
                    .iter()
                    .filter(|p| p.status == ActiveStatus::Bleeding as u8)
                    .count(),
                1
            );
            assert!(!o.dead);
        }
    }
    Ok(())
}

/// 左右朝向从起手跟踪到消失。对照去掉物件后的实际像素，同时比较局部重绘和完整帧。
#[test]
fn at_ranger_cut_render() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.mount("dungeon-noirpera-apc-resources.json")?;
    assets.mount("town-area-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let frames = std::env::var_os("DNF_AT_RANGER_CUT_FRAMES").map(PathBuf::from);
    if let Some(dir) = &frames {
        fs::create_dir_all(dir)?;
    }
    for right in [false, true] {
        let mut game =
            at_ranger_sonic::setup(&mut assets, 5, 1, 0, right, &[[7, 5], [18, 1], [94, 1]])?;
        game.appearance.character.growth = 0x11;
        let mut retained = Canvas::desktop()?;
        assert_eq!([retained.width, retained.height], [854, 480]);
        let mut shown = 0;
        let mut finished = false;
        let mut last = None;
        for now in (0..800).step_by(10) {
            if now == 10 {
                cast(&mut game.actor, false)?;
            }
            if now != 0 {
                game.actor
                    .update(now, &Default::default(), Some(game.world.collision_map()))?;
                game.actor.apply_local_notifications()?;
            }
            // 每 10 毫秒推进一次。每个 ANI 新帧、同帧停留、首帧与消失帧分别完整校验。
            let frame = game
                .actor
                .objects
                .instances
                .first()
                .map(|o| o.animation.as_ref().and_then(|ani| ani.frame));
            if frame.is_some() && last == frame && now % 70 != 0 {
                continue;
            }
            last = frame;
            let mut scene = game.scene(&mut assets, &mut font)?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            let mut full = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            assert!(
                full.pixels == retained.pixels,
                "direction {right} time {now}"
            );
            if !game.actor.objects.instances.is_empty() {
                let objects = std::mem::take(&mut game.actor.objects.instances);
                let mut without = game.scene(&mut assets, &mut font)?;
                let mut control = Canvas::desktop()?;
                without.render(&mut assets, &mut font, &mut control)?;
                game.actor.objects.instances = objects;
                shown += usize::from(control.pixels != full.pixels);
            } else if shown > 0 {
                finished = true;
            }
            if let Some(dir) = &frames {
                full.save(&dir.join(format!("cut-{right}-{now:03}.png")))?;
            }
            if finished {
                break;
            }
        }
        assert!(shown > 1 && finished, "direction {right}, visible {shown}");
    }
    Ok(())
}
