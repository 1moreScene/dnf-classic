//! 暗影迷宫第 7011 图。固定原攻击槽，使用怪物的真实创建、判交和角色受击流程。
use super::*;
use crate::character::active_status::ActiveStatus;

/// 回旋镖去程和返程都应实际扣血。破甲箭接触后只挂异常，不能为其补武器伤害。
#[test]
fn spirit_arrow_and_boomerang_battle() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for (slot, index) in [(0, 30570), (1, 30571)] {
        let (room, mut battle, _) = placement_with_maps(pvf, maps, 7011, 5, 48)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, 1098);
        m.set_master(Some(11), 0);
        m.right = true;
        let [x, y, _] = m.position();
        let target = super::candidate_test::character(11, 0, [x + 160, y, 0]);
        let mut player = actor(pvf, 11, target.position)?;
        player
            .runtime
            .attributes
            .set_base("[stuck resistance]", -100_000)?;
        player.runtime.attributes.set_base("[hp max]", 1_000_000)?;
        let hp = player.runtime.attributes.integer("[hp max]")?;
        player.runtime.assign_hp(hp, true);
        m.control.target = Some(target.key);
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        let mut start = None;
        let mut moved = false;
        let mut hits = vec![];
        let mut broken = false;
        let mut end = None;
        let mut passes = vec![];
        for now in (0..=5000).step_by(10) {
            // 推进角色的受击硬直；以固定 X 和创建者所在的 Y 比较去程与回程。
            player.update(now, &Default::default(), Some(&room.collision))?;
            let point = [x + 160, battle.monsters[0].position()[1], 0];
            for (axis, n) in player.runtime.physics.axes.iter_mut().zip(point) {
                axis.position = n as f32;
            }
            player.objects.install_scene(
                [0x111, 11],
                false,
                Arc::from([super::candidate_test::character(11, 0, point)]),
            );
            let before = player.runtime.hp.value;
            player.runtime.resources.now_ms = now;
            battle.monsters[0].next_attack = i32::MAX;
            battle.update(&mut player, &room.collision, now, &[])?;
            if player.runtime.hp.value < before {
                hits.push(now);
            }
            broken |= player
                .runtime
                .resources
                .statuses
                .has(ActiveStatus::ArmorBreak);
            battle.finish_solo_frame()?;
            let m = &battle.monsters[0];
            if let Some(o) = m
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == index && !o.dead)
            {
                start.get_or_insert(now);
                moved |= o.position()[0] > x + 100;
                if (o.position()[0] - point[0]).abs() < 16 {
                    passes.push((now, o.position(), o.history.objects.len()));
                }
            } else if start.is_some() {
                end = Some(now);
                break;
            }
        }
        assert!(moved && end.is_some(), "{index}, {start:?}..{end:?}");
        if index == 30570 {
            assert!(broken && hits.is_empty() && player.runtime.hp.value == hp);
            assert!(end.unwrap() - start.unwrap() < 2500);
        } else {
            assert_eq!(hits.len(), 2, "{hits:?}, {start:?}..{end:?}, {passes:?}");
            assert!(hits[0] < start.unwrap() + 1000 && hits[1] > start.unwrap() + 1000);
        }
    }
    Ok(())
}
