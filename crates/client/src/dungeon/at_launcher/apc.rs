//! 202 份原版配置没有让 APC 学 97。限于协议测试，在真实控制席上装入双方女枪的角色实例。
use super::*;

/// 由控制席发出真实 05、15、1A 和 17，先核对非该职业的 APC 不能创建，再核对物件身份及控制席。
#[test]
fn at_launcher_apc_delivery() -> Result<()> {
    super::delivery(deliver)
}

/// 房间使用原 AIC。测试用女枪只提供施放与接收双方，均按同一份角色脚本加载。
fn deliver() -> Result<()> {
    use dnf_game::jobs::player::PlayerCharacter;
    let (mut assets, _) = sources()?;
    let (mut room, mut local) = equipment::tests::party_room(&mut assets, 10, 0)?;
    room.combat.battle.monsters.clear();
    let maps = MapCatalog::load(&assets.pvf)?;
    room.fixture_apc(&mut assets, &maps, 1301, 0)?;
    let apc = &mut room.combat.battle.apcs[0];
    let owner = apc.identity();
    assert!(!apc.player.runtime.controlling);
    let make = |local: bool| -> Result<Box<PlayerCharacter>> {
        let mut a = Box::new(PlayerCharacter::load_job(
            &assets.pvf, 5, [500., 300., 0.], 0, 0, 60, 2,
        )?);
        a.install_skills(&assets.pvf, &[[97, 1]])?;
        a.runtime.network_identity = Some(owner);
        a.runtime.controlling = local;
        a.runtime.physics.locally_controlled = local;
        a.runtime.skill_input.entries[0] = Some(97);
        a.runtime.resources.facing = MovementDirection::Right;
        a.objects.install_scene(owner, !local, [].into());
        a.skill_environment.inventory.observe(&dnf_protocol::inventory::Item {
            slot: 169, id: 3037, additional: 5, ..Default::default()
        });
        Ok(a)
    };
    let mut p = make(true)?;
    let mut original = make(false)?;
    std::mem::swap(&mut *original, &mut apc.player);
    let mut keys = BindingInputContext::default();
    let mut effects = vec![];
    let mut identity = None;
    let mut destroyed = false;
    // party_room 的装备动画已经推进过，在两席共用的当前时刻之后开始派发。
    let start = local.player.runtime.resources.now_ms;
    for t in (0..=10000).step_by(20) {
        let now = start + t;
        local.player.update(now, &Default::default(), None)?;
        room.combat.battle.apcs[0]
            .player
            .update(now, &Default::default(), None)?;
        let b = &mut p.skill_environment.bindings;
        let main = p
            .objects
            .instances
            .iter()
            .any(|o| o.received_state == Some(5));
        keys.primary
            .set_key(b.shortcuts[0], t == 20 || (main && t % 80 == 0));
        let controls = b.sample(&mut keys, &mut p.runtime, true);
        p.update(now, &controls, None)?;
        let mut out = vec![];
        p.apply_notifications(Some(&mut out))?;
        p.objects.publish_creations(0, &mut out)?;
        out.extend(p.objects.take_messages());
        p.objects.publish_removals(&mut out)?;
        for msg in out {
            let op = msg.opcode;
            if op == CREATE_PASSIVE_OBJECT {
                let h = PassiveObjectHeader::decode(&msg.body)?;
                assert_eq!(h.owner, Some(owner));
                assert_eq!(h.index, 22270);
                assert!(identity.replace(h.identity).is_none());
                std::mem::swap(&mut *original, &mut room.combat.battle.apcs[0].player);
                assert!(!room.receive(9, msg.clone(), &mut local, &assets.pvf)?);
                std::mem::swap(&mut *original, &mut room.combat.battle.apcs[0].player);
            } else if op == CHANGE_SKILL_EFFECT {
                let m = SkillEffectPacket::<0>::decode_body(&msg.body)?;
                assert_eq!(Some(m.identity), identity);
                effects.push(m.skill);
                let wrong = SkillEffectPacket {
                    identity: [passive_network(1), m.identity[1]],
                    ..m
                };
                assert!(!room.receive(9, wrong.message(), &mut local, &assets.pvf)?);
            } else if op == DESTROY_OBJECT {
                destroyed = true;
            }
            if matches!(op, CREATE_PASSIVE_OBJECT | CHANGE_SKILL_EFFECT) {
                assert!(!room.receive(10, msg.clone(), &mut local, &assets.pvf)?);
            }
            let ok = room.receive(9, msg.clone(), &mut local, &assets.pvf)?;
            if matches!(
                op,
                SET_STATE | CREATE_PASSIVE_OBJECT | CHANGE_SKILL_EFFECT | DESTROY_OBJECT
            ) {
                assert!(ok, "APC 消息 {op:x} 时间 {t}");
            }
            if matches!(op, CREATE_PASSIVE_OBJECT | CHANGE_SKILL_EFFECT) {
                assert!(!room.receive(9, msg, &mut local, &assets.pvf)?);
            }
        }
    }
    assert_eq!(effects, [1, 2, 3, 0]);
    // 17h 之后重新发送 0…3 也不能落入双刀或装置的专用读包器。
    for skill in effects {
        let late = SkillEffectPacket { identity: identity.unwrap(), skill, data: [] };
        assert!(!room.receive(9, late.message(), &mut local, &assets.pvf)?);
    }
    assert!(
        destroyed
            && room.combat.battle.apcs[0]
                .player
                .objects
                .instances
                .is_empty()
    );
    Ok(())
}
