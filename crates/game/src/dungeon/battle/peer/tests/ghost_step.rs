//! 鬼影闪的控制端必须经过物件判交再由本体延迟攻击。
use super::*;

/// 使用真实地图和怪物受击框，只固定站位与 STUCK，确保本体一击且拘束按时释放。
#[test]
fn soulbringer_slash_damage() -> Result<()> {
    use crate::character::input::LogicalKey;
    let (pvf, room, mut battle, party) = fixture()?;
    let owner = [0x111, 11];
    battle.install_control(11, Some(party), 0);
    let mut p = PlayerCharacter::load_job(&pvf, 0, [180., 165., 0.], 1, 0, 60, 2)?;
    p.runtime.network_identity = Some(owner);
    p.install_skills(&pvf, &[[18, 5], [60, 1]])?;
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 73,
            id: 3037,
            additional: 1,
            ..Default::default()
        });
    for (slot, id) in [18, 60].into_iter().enumerate() {
        let entries = &mut p.runtime.skill_input.entries;
        let index = entries.iter().position(|s| *s == Some(id)).unwrap();
        entries.swap(index, slot);
    }
    let mut dev = crate::input::BindingInputContext::default();
    let mut held = false;
    let mut cuts = 0;
    let mut stages = vec![];
    let mut started = false;
    let mut used = 0;
    for now in (10..=6100).step_by(10) {
        let target = &battle.monsters[0];
        p.objects.install_scene(
            owner,
            false,
            target.object_candidate().into_iter().collect(),
        );
        p.objects.hold_targets = target.hold_target().into_iter().collect();
        let b = &mut p.skill_environment.bindings;
        dev.primary.set_key(b.shortcuts[0], now == 10);
        dev.primary
            .set_key(b.shortcuts[1], [1800, 2180, 2500].contains(&now));
        dev.primary.set_key(
            b.keys[&(LogicalKey::Right as i32)].key,
            now == 2000 || (2020..=2500).contains(&now),
        );
        let keys = b.sample(&mut dev, &mut p.runtime, true);
        p.update(now, &keys, None)?;
        assert!(p.wave_hold([0x111, 99]).is_none(), "离场目标仍在拘束中");
        if let Some(q) = p.runtime.pending_request() {
            stages.push((now, q.state, q.arguments.clone()));
        }
        p.apply_local_notifications()?;
        if p.skill_environment.inventory.take_request().is_some() {
            assert_eq!(now, 2500);
            used += 1;
        }
        if !started {
            let Some(o) = p
                .objects
                .instances
                .iter_mut()
                .find(|o| o.definition.index == 20026)
            else {
                continue;
            };
            started = true;
            // 登记后在场景中失效的目标不应生成骷髅和斩击，也不能继续拘束。
            p.runtime.record_ghost_slash([0x111, 99], [0; 3], 80, true);
            let dust = p
                .objects
                .effects
                .iter()
                .find(|e| e.path.ends_with("/dust.ani"))
                .unwrap();
            assert!(dust.independent && dust.follow_offset.is_none());
            o.attack.as_mut().unwrap().stuck = -100.;
            let m = &mut battle.monsters[0];
            m.hp = 100000;
            let [x, y, _] = o.position();
            assert_eq!(dust.position, [x, y - 1, 0]);
            assert_eq!(p.runtime.position()[0], x + 300);
            m.position = [(x + 70) as f32, (y - 1) as f32, 0.];
            m.set_master(Some(11), now);
        }
        let id = battle.monsters[0].identity();
        // 788B50 关闭第二击的 STUCK，即使攻击资料的概率为 100% 也不重复抽取。
        p.runtime.resources.motions.attack.stuck = 100.;
        let before = battle.monsters[0].hp;
        battle.update(&mut p, &room.collision, now, &[])?;
        held |= p.wave_hold(id).is_some();
        if p.runtime.common_skills.delayed_hits.striking {
            assert!(battle.monsters[0].hp < before, "{stages:?}");
            let layer = p.effects.mono_layer.as_ref().unwrap();
            assert_eq!(
                (layer.layer, layer.frame, layer.alpha(|| true, now)),
                (dnf_pvf::town::Layer::Close, 1, 255)
            );
            // 即使原点随后离开屏幕，已创建的图层仍按同一时钟淡出。
            assert_eq!(layer.alpha(|| false, now + 150), 127);
            assert_eq!(layer.alpha(|| false, now + 300), 0);
            assert_eq!(
                p.objects
                    .effects
                    .iter()
                    .filter(|e| e.path.contains("/ghoststepslash/slash"))
                    .count(),
                2
            );
            cuts += 1;
        }
    }
    assert!(
        held && cuts == 1 && used == 1,
        "held={held} cuts={cuts} {stages:?}"
    );
    assert!(p.wave_hold(battle.monsters[0].identity()).is_none());
    Ok(())
}
