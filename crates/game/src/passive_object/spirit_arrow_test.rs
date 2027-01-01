use super::*;
use crate::character::active_status::ActiveStatus;
use crate::particle_scene::{ParticleScene, Visual};
use dnf_protocol::peer::{HitPacket, passive_network};

/// 实际裸 PTL 在严格越过 200 毫秒后才为下轮指定速度，受体报告包括 STUCK 的命中。
#[test]
fn spirit_arrow_contact() -> Result<()> {
    let pvf = crate::test_archive()?;
    let shot = Projectile::load(
        &pvf,
        30570,
        "monster/darkelf/particle/spirithunterarrow.ptl",
    )?;
    let owner = [0x211, 10000];
    let target = [0x111, 11];
    let attacker = [passive_network(0), 5];
    let point = [600, 180, 80];
    for remote in [false, true] {
        for stuck in [false, true] {
            let mut world = ObjectWorld::default();
            let mut scene = ParticleScene::default();
            let arrow = shot.fire(&mut world, 0, point, true, shot.lifetime().unwrap(), [0; 2])?;
            arrow.peer_id = Some(attacker);
            let mut victim = Candidate {
                key: Key::Character(target),
                kind: Kind::Character(0),
                network: Some(target),
                position: [400, 180, 0],
                master: None,
                ..arrow.candidate()
            };
            arrow.set_throw_creator(owner, Some(victim.key));
            let atk = arrow.attack.as_ref().unwrap();
            assert!(!atk.has_damage());
            assert_eq!(atk.active_status[0].status, ActiveStatus::ArmorBreak as i32);
            assert_eq!(atk.active_status[0].duration, 6000);
            world.install_scene(owner, remote, Arc::from([victim]));
            for (now, count) in [(20, 0), (21, 1), (41, 1), (42, 2)] {
                world.advance(now, point, true)?;
                world.instances[0].native_particles(&mut scene, now)?;
                assert_eq!(scene.particles.len(), count);
            }
            assert!(
                matches!(&scene.particles[0].visual, Visual::Animation(path, _)
                if path.ends_with("spirithunterarrowparticle.ani"))
            );
            world.advance(200, point, true)?;
            assert_eq!(world.instances[0].motion.velocity, [0.; 3]);
            world.advance(201, point, true)?;
            assert_eq!(world.instances[0].motion.velocity, [-200., 0., 0.]);
            assert_eq!(world.instances[0].position(), point);
            world.advance(401, point, true)?;
            let [x, y, z] = world.instances[0].position();
            assert_eq!([x, y, z], [560, 180, 80]);
            victim.position = [x, y + 29, 0];
            world.install_scene(owner, remote, Arc::from([victim]));
            world.advance(402, point, true)?;
            let velocity = world.instances[0].motion.velocity;
            assert!(velocity[1] > 0. && velocity[1] < 200.);
            world.install_scene(owner, remote, Arc::from([]));
            world.advance(604, point, true)?;
            let arrow = &mut world.instances[0];
            assert_eq!(arrow.motion.velocity, velocity);
            assert!(arrow.target_reports_contact() && !arrow.attack_boxes().is_empty());
            let packet = HitPacket {
                attacker,
                target,
                stuck,
                contact_x_bits: 0,
                contact_remaining: [0; 5],
                random_seed: 0,
            };
            arrow.target_reported_hit(&packet, 604, || 0)?;
            assert_eq!(arrow.dead, !remote);
            scene.advance_instances(&mut world, 604)?;
            assert!(scene.particles.is_empty());
        }
    }
    Ok(())
}
