use super::*;
use dnf_protocol::peer::{ObjectPause, PauseObjectPacket};

/// 1Bh 必须绑定远端施放者及存活怪物，两个对象任一项异常均不能部分提交。
#[test]
fn remote_pause_pair() -> Result<()> {
    let (pvf, _, mut scene, group) = fixture()?;
    scene.install_control(22, Some(group), 0);
    let id = [0x111, 11];
    let target = scene.monsters[0].identity();
    let pair = [id, target].map(|identity| ObjectPause {
        identity,
        kind: 1,
        duration: 200,
    });
    let packet = PauseObjectPacket(pair.to_vec());
    for (job, learned, local) in [
        (0, false, false),
        (1, true, false),
        (0, true, true),
        (0, true, false),
    ] {
        let mut p = PlayerCharacter::load_job(&pvf, job, [180., 60., 0.], 0, 0, 60, 1)?;
        p.runtime.network_identity = Some(id);
        p.runtime.controlling = local;
        if learned {
            p.install_skills(&pvf, &[[7, 1]])?;
        }
        let mp = p.usage.mp.value;
        assert!(!scene.receive_pause(22, &mut p, &packet, 0)?);
        assert!(!scene.receive_pause(11, &mut p, &PauseObjectPacket(vec![pair[0]]), 0)?);
        for n in 0..2 {
            for key in 0..3 {
                let mut bad = packet.clone();
                match key {
                    0 => bad.0[n].kind += 1,
                    1 => bad.0[n].duration -= 1,
                    _ => bad.0[n].identity[0] ^= 1,
                }
                assert!(!scene.receive_pause(11, &mut p, &bad, 0)?);
            }
        }
        assert!(!scene.monsters[0].animation.IsPause());
        let valid = job == 0 && learned && !local;
        for now in [0, 0, 50] {
            let accepted = scene.receive_pause(11, &mut p, &packet, now)?;
            assert_eq!(accepted, valid);
            assert_eq!(scene.monsters[0].animation.IsPause(), valid);
            assert_eq!(mp, p.usage.mp.value);
            println!("P7 pause {job} {learned} {local} {now} {accepted} {mp}");
        }
    }
    Ok(())
}
