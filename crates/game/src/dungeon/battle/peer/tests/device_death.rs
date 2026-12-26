//! 场地机关与延迟伤害使用共同的地图死亡报告，独立核对控制端和观察端。
use super::*;
use crate::passive_object::ObjectDefinition;
use dnf_protocol::dungeon::DieMonster;

/// 黑暗玄廊 2205 的 60 原地站在吊灯 268 下。切断后实际推进下坠、命中和死亡时钟。
#[test]
fn device_death_chandelier() -> Result<()> {
    let (pvf, room, battle, party) = map_fixture(2205, 24)?;
    let maps = MapCatalog::load(&pvf)?;
    let map = &maps.maps[&room.map_index].map;
    let [x, y, _] = battle.monsters[0].position();
    let (row, &[index, _, _, z]) = map
        .passive_objects
        .iter()
        .enumerate()
        .find(|(_, o)| o[0] == 268 && o[1..=2] == [x, y])
        .unwrap();
    let source = [MAP_OBJECT_NETWORK, u16::try_from(row)?];
    let observer = Battle::load(&pvf, &maps, &room, false, 0)?;
    for (local, mut battle) in [(22, observer), (11, battle)] {
        battle.install_control(local, Some(party.clone()), 0);
        let mut player = actor(&pvf, local, [180, 240, 0])?;
        let mut world = ObjectWorld::default();
        world.install_map_control(Arc::from([]), local != 11);
        world.create_stationary(
            ObjectDefinition::load(&pvf, index.try_into()?)?.into(),
            [x, y, z],
            true,
            0,
            0,
            (source[0], Some(source[1])),
        )?;
        let target = &mut battle.monsters[0];
        target.hp = 1;
        assert_eq!(target.master(), Some(11));
        assert!(world.instances[0].trigger_contact(true, false, false, 0)?);
        for now in (0..=1600).step_by(10) {
            player.runtime.resources.now_ms = now;
            world.advance_on_map(now, [0; 3], true, Some(&room.collision))?;
            let Some(lamp) = world.instances.first_mut() else {
                break;
            };
            battle.monsters[0].animation.advance(now)?;
            battle.attack_summons(lamp, &mut player, now)?;
        }
        let target = &mut battle.monsters[0];
        if local == 22 {
            assert_eq!(target.hp, 1);
            assert!(target.killer.is_none() && target.take_damage_reports().is_empty());
            continue;
        }
        assert_eq!(target.hp, 0);
        assert_eq!(target.take_damage_reports()[0].attacker, source);
        let mut deaths = vec![];
        for now in (1620..=5000).step_by(20) {
            player.runtime.resources.now_ms = now;
            deaths.extend(battle.update(&mut player, &room.collision, now, &[])?);
        }
        assert_eq!(deaths.len(), 1);
        let cmd = battle.death_command(&deaths[0].0, deaths[0].1, 0)?;
        assert_eq!(DieMonster::parse(&cmd.body()?)?, cmd);
        assert_eq!((cmd.uid, cmd.killer), (10000, u16::MAX));
        assert_eq!(cmd.position, [x as u16, y as u16]);
        assert!(cmd.contributions.is_empty() && !battle.open());
        battle.monsters[0].confirm_death()?;
        assert!(battle.open());
    }
    Ok(())
}

/// 延迟扣血的致死帧只由控制端结算，未攻击时为 FFFF。
#[test]
fn device_death_delayed() -> Result<()> {
    let (_, _, mut battle, party) = map_fixture(2205, 24)?;
    battle.install_control(11, Some(party), 0);
    let burn = AttackInfo::from_script(
        b"[hit info] `[burn]` `[no blood]` 0 1 [damage reaction] `[none]`",
    )?;
    let m = &mut battle.monsters[0];
    m.hp = 1;
    m.apply_damage(10, None, &burn, facing(true), 0, 0)?;
    assert!(m.hp == 1 && m.killer.is_none());
    m.advance_equipment(200, false)?;
    assert!(m.hp == 1 && m.killer.is_none());
    m.advance_equipment(1000, true)?;
    assert_eq!((m.hp, m.killer), (0, Some(u16::MAX)));
    Ok(())
}

/// 用公共异常表安装机关来源的中毒，离开机关后致死仍保留此前有效的角色归属。
#[test]
fn device_death_poison() -> Result<()> {
    use crate::character::active_status::{ActiveStatus, ActiveStatusSource};
    let (pvf, room, mut battle, _) = map_fixture(3, 1)?;
    let player = actor(&pvf, 11, [180, 240, 0])?;
    let kind = ActiveStatus::Poison;
    let slot = kind.parameters(&player.runtime.resources.statuses.table, 1, MONSTER);
    let source = ActiveStatusSource {
        identity: Some([MAP_OBJECT_NETWORK, 0]),
        ..Default::default()
    };
    for owner in [None, Some(11)] {
        if owner.is_some() {
            battle = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
        }
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        m.hp = 1;
        m.record_active_attacker(owner.map(|id| [0x111, id]));
        let states = m.monster_statuses(&player.runtime.resources.statuses);
        assert!(states.set_monster(kind, &slot, source, 0)?);
        for now in (0..=slot.duration).step_by(50) {
            m.advance_equipment(now, true)?;
            if m.hp == 0 {
                break;
            }
        }
        assert_eq!((m.hp, m.killer), (0, Some(owner.unwrap_or(u16::MAX))));
        assert!(battle.death_contributions(10000).is_empty());
    }
    Ok(())
}
