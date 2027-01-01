//! 单独核对油迹点燃后的两种地火，避免把本汀克随后的炸弹或本体攻击算作燃烧伤害。
use super::*;
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::passive_network;

/// 4C1CB4…4C1D58 在命中时登记一秒负 HP 变化，5AEF26 在受体更新时逐步结算。
#[test]
fn bentinck_earthfire_burn() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for index in [8176, 40003] {
        let (room, mut battle, _) = placement_with_maps(pvf, maps, 10065, 2, 61)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, 61709);
        m.set_master(Some(11), 0);
        m.next_think = 10000;
        m.next_attack = i32::MAX;
        let [x, y, _] = m.position();
        m.switch(State::Waiting, 0)?;
        let pos = [x + 200, y, 0];
        let mut player = actor(pvf, 11, pos)?;
        player.update(0, &Default::default(), Some(&room.collision))?;
        player
            .runtime
            .attributes
            .set_base("[stuck resistance]", -100_000)?;
        player.runtime.attributes.set_base("[hp max]", 100_000)?;
        player.runtime.assign_hp(100_000, true);
        let me = m.instance_candidate();
        let owner = m.identity();
        let attack = m.attack_values();
        let net = passive_network(0);
        let target = super::candidate_test::character(11, 0, pos);
        player
            .objects
            .install_scene([0x111, 11], false, Arc::from([target]));
        m.objects
            .install_scene(owner, false, Arc::from([me, target]));
        m.objects.create_stationary(
            ObjectDefinition::load(pvf, index)?.into(),
            pos,
            true,
            14,
            0,
            (net, Some(101)),
        )?;
        m.objects.published.insert([net, 101]);
        let o = &mut m.objects.instances[0];
        o.inherit_monster(&attack);
        o.set_monster_creator(owner);
        assert_eq!(o.attack.as_ref().unwrap().delayed_hit_hp(), Some(true));
        player.runtime.resources.now_ms = 10;
        battle.update(&mut player, &room.collision, 10, &[])?;
        assert_eq!(player.runtime.hp.value, 100_000);
        assert_eq!(
            player.runtime.damage.delayed.len(),
            1,
            "OBJ {index}, history={:?}, pos={:?}",
            battle.monsters[0].objects.instances[0].history.objects,
            player.runtime.position()
        );
        assert!(player.runtime.damage.delayed[0].hp);
        player.update(510, &Default::default(), Some(&room.collision))?;
        let mid = player.runtime.hp.value;
        assert!(
            mid < 100_000 && !player.runtime.damage.delayed.is_empty(),
            "OBJ {index}"
        );
        player.update(1010, &Default::default(), Some(&room.collision))?;
        assert!(
            player.runtime.hp.value < mid && player.runtime.damage.delayed.is_empty(),
            "OBJ {index}"
        );
        // 两种地火均已超过原整数表插值加随机偏移和尾段的最长时限。
        let m = &mut battle.monsters[0];
        m.objects.advance(6200, m.position(), true)?;
        assert!(
            !m.objects
                .instances
                .iter()
                .any(|o| o.definition.index == index && !o.dead)
        );
    }
    Ok(())
}
