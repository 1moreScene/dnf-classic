/// 用 4FAC94 原指令写出的 16 运行完整包头、CRC、变长正文解码和编码。
fn native_summon() -> Result<SummonPacket> {
    let raw: Vec<u8> = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/resources/evidence/summon.json"
    )))?;
    let message = PeerMessage::decode(&raw)?;
    assert_eq!((message.kind, message.opcode), (2, SUMMON_MONSTER));
    let mut packet = SummonPacket::decode_body(&message.body)?;
    assert_eq!(packet.message()?.encode(), raw);
    for len in 0..message.body.len() {
        assert!(SummonPacket::decode_body(&message.body[..len]).is_err());
    }
    assert_eq!(packet.monsters[0].parameters.unwrap().lifetime, 2000);
    assert_eq!(packet.monsters[0].data, [100, 0, 50, 0, 120, 0, 1, 4]);
    let mut extra = message.body.clone();
    extra.push(0);
    assert!(SummonPacket::decode_body(&extra).is_err());
    let original = packet.clone();
    packet.monsters[0].parameters = None;
    packet.monsters.push(original.monsters[0].clone());
    assert_eq!(SummonPacket::decode_body(&packet.message()?.body)?, packet);
    Ok(original)
}

/// 20132 的十五种额外召唤。两端都必须经 15、16 成为可战斗对象，拒绝错阵和重放。
#[test]
fn equipment_summon_mage() -> Result<()> {
    use crate::character::equipment_effects::{attack::{AttackInstances, SUMMON_SKILLS}, summon::Summons};
    use dnf_protocol::{peer::{SummonActorPacket, SummonCircleData}, player::EquippedItem};
    let (pvf, room, mut host, group) = fixture()?;
    let (_, _, mut peer, _) = fixture()?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let rules = crate::character::equipment::EquipmentRules::load(&pvf)?;
    let owner = [0x111, 11];
    let mut local = PlayerCharacter::load_job(&pvf, 3, [180., 180., 0.], 0, 0, 60, 2)?;
    local.runtime.network_identity = Some(owner);
    local.install_skills(&pvf, &SUMMON_SKILLS.map(|id| [id as u8, 1]))?;
    let mut other = actor(&pvf, 22, [500, 180, 0])?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut equipped = AttackInstances::default();
    equipped.install(&catalog, &[EquippedItem {
        slot: 16, id: 20132, additional: 0, attribute: 0, durability: 1,
        look: 0, enchant: 0, enhance_type: 0, enhance_value: 0, avatar_sockets: vec![],
    }], 0)?;
    let mut pending = Summons::default();
    let mut remote = Summons::default();
    for id in SUMMON_SKILLS {
        assert!(equipped.summon_skill(3, id, || 0));
        let (req, options) = equipped.extra_summon(&mut local, Some(id), None)
            .with_context(||format!("skill {id}"))?;
        assert!(pending.create_at(&pvf, req, 0, 0, true)?);
        pending.0.last_mut().unwrap().bind_equipment(0xf000, false, options, [130, 120])?;
    }
    for now in [0, 5000, 5016] {
        pending.advance(now, &[owner])?;
        remote.advance(now, &[owner])?;
        for msg in pending.publish(&mut local.objects, &[owner, [0x111, 22]], now)? {
            match msg.opcode {
                dnf_protocol::peer::CREATE_PASSIVE_OBJECT => {
                    let (p, data) = SummonCircleData::decode(&msg.body)?;
                    for (parameter, accepted) in [(1, false), (0, true), (0, false)] {
                        let (req, options) = equipped.extra_summon(&mut local, None, Some(data)).unwrap();
                        let mut packet = p.clone();
                        packet.parameter = parameter;
                        assert_eq!(remote.receive_skill_circle(&pvf, req, options, [130, 120],
                            &packet, data, 0, now)?, accepted);
                    }
                }
                dnf_protocol::peer::DESTROY_OBJECT => {
                    let id = dnf_protocol::peer::DestroyObjectPacket::decode_body(&msg.body)?.0;
                    assert!(remote.remove_circle(owner, id));
                }
                _ => {
                    let p = SummonActorPacket::decode(msg.opcode, &msg.body)?;
                    assert!(remote.receive_creation(&pvf, owner, p, now)?);
                    assert!(!remote.receive_creation(&pvf, owner, p, now)?);
                }
            }
        }
        for (battle, list, player) in [(&mut host, &mut pending, &mut local), (&mut peer, &mut remote, &mut other)] {
            battle.install_equipment_summons(&pvf, &room.collision, &room, &catalog, &rules, list, &[], player, now)?;
        }
    }
    assert_eq!(remote.0.len(), SUMMON_SKILLS.len());
    assert!(remote.0.iter().all(|s|s.in_battle));
    assert_eq!(host.monsters.len(), SUMMON_SKILLS.len()+1);
    assert_eq!(host.monsters.len(), peer.monsters.len());
    for (a,b) in host.monsters.iter().zip(&peer.monsters).skip(1) {
        assert_eq!((a.identity(),a.source(),a.hp),(b.identity(),Some(owner),b.hp));
        assert!(a.hp>0);
    }
    Ok(())
}

/// 14897 和 26116 的真实召唤参数。回放召唤阵、MOB 与 APC，检查重复包、来源、控制端和回收。
#[test]
fn equipment_summon_party() -> Result<()> {
    use crate::character::equipment_effects::summon::{Summons, SummonRequest};
    use dnf_pvf::summon::Kind;
    use dnf_protocol::peer::{SummonActorPacket, SummonOptions, SummonCircleData};
    let (pvf, room, mut host, group) = fixture()?;
    let (_, _, mut peer, _) = fixture()?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let rules = crate::character::equipment::EquipmentRules::load(&pvf)?;
    let mut local = actor(&pvf, 11, [180, 180, 0])?;
    let mut other = actor(&pvf, 22, [500, 180, 0])?;
    let owner = [0x111, 11];
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut pending = Summons::default();
    let mut remote = Summons::default();
    for (kind, index, level, duration) in [
        (Kind::Monster, 1000, 50, 60000), (Kind::Apc, 20405, 55, 30000)
    ] {
        for (list, replica) in [(&mut pending, false), (&mut remote, true)] {
            assert!(list.create(&pvf, SummonRequest {
                owner, target: [180, 180, 0], right: true, kind, index, level, duration, limit: 1,
            }, 0)?);
            list.0.last_mut().unwrap().bind_equipment(0xf000, replica,
                SummonOptions::equipment(duration), [130, 120])?;
        }
    }
    for now in [0, 5000, 5016] {
        pending.advance(now, &[owner])?;
        remote.advance(now, &[owner])?;
        for msg in pending.publish(&mut local.objects, &[owner, [0x111, 22]], now)? {
            match msg.opcode {
                dnf_protocol::peer::CREATE_PASSIVE_OBJECT => {
                    let (p, data) = SummonCircleData::decode(&msg.body)?;
                    assert!(remote.receive_circle(owner, &p, data)?);
                }
                dnf_protocol::peer::DESTROY_OBJECT => {
                    let id = dnf_protocol::peer::DestroyObjectPacket::decode_body(&msg.body)?.0;
                    assert!(remote.remove_circle(owner, id));
                }
                _ => {
                    let p = SummonActorPacket::decode(msg.opcode, &msg.body)?;
                    let mut altered = p;
                    altered.stat = p.stat.wrapping_add(1);
                    assert!(!remote.receive_creation(&pvf, owner, altered, now)?);
                    assert!(remote.receive_creation(&pvf, owner, p, now)?);
                    assert!(!remote.receive_creation(&pvf, owner, p, now)?);
                }
            }
        }
        for (battle, list, player) in [(&mut host, &mut pending, &mut local), (&mut peer, &mut remote, &mut other)] {
            battle.install_equipment_summons(&pvf, &room.collision, &room, &catalog, &rules, list, &[], player, now)?;
        }
    }
    for battle in [&host, &peer] {
        assert_eq!(battle.monsters.len(), 2);
        assert_eq!(battle.apcs.len(), 1);
        let m = &battle.monsters[1];
        assert_eq!(m.source(), Some(owner));
        assert_eq!(m.inherited(), Some(130));
        assert_eq!(m.team(), 0);
        assert!(m.hp > 0);
        let a = &battle.apcs[0];
        assert_eq!(a.master, Some(11));
        assert_eq!(a.player.runtime.controlling, battle.local_actor() == 11);
        assert!(a.player.runtime.hp.value > 0 && !a.hostile());
        assert!(!a.summon_finished(true, 29999));
        assert!(a.summon_finished(true, 30000));
        assert!(a.summon_finished(false, 1));
    }
    assert_eq!(host.monsters[1].identity(), peer.monsters[1].identity());
    assert_eq!(host.apcs[0].identity(), peer.apcs[0].identity());
    assert!(host.update(&mut local, &room.collision, 5032, &[&other])?.is_empty());
    // 远端时钟越过持续时间也不能自行销毁 APC。由控制端发起 05，再等待 17。
    remote.advance(30000, &[owner])?;
    peer.install_equipment_summons(
        &pvf, &room.collision, &room, &catalog, &rules, &mut remote, &[], &mut other, 30000,
    )?;
    assert!(!peer.retired_equipment_apc(0));
    assert!(!peer.apcs[0].unsummoning());
    host.apcs[0].player.runtime.action.state = CharacterState::Standing;
    host.install_equipment_summons(
        &pvf, &room.collision, &room, &catalog, &rules, &mut pending, &[], &mut local, 30000,
    )?;
    let id = peer.apcs[0].identity();
    let state = host.apcs[0].outgoing.iter().find(|p| p.opcode == SET_STATE
        && SetStatePacket::decode_body(&p.body).is_ok_and(|s| s.state == Apc::UNSUMMON_STATE))
        .context("missing APC exit")?;
    for first in [true, false] {
        let packet = ObjectMessage::decode(state, [0;2], owner, |_|None)?.unwrap();
        assert_eq!(peer.receive_object(11, packet, &room.collision)?, first);
    }
    assert!(peer.apcs[0].unsummoning());
    assert!(!peer.apcs[0].player.runtime.hit_enabled);
    for (time, alpha) in [(30299, 255), (30575, 127), (30849, 0)] {
        host.install_equipment_summons(
            &pvf, &room.collision, &room, &catalog, &rules, &mut pending, &[], &mut local, time,
        )?;
        assert_eq!(host.apcs[0].player.effects.equipment_alpha, Some(alpha));
        assert!(!host.retired_equipment_apc(0));
    }
    host.install_equipment_summons(
        &pvf, &room.collision, &room, &catalog, &rules, &mut pending, &[], &mut local, 30850,
    )?;
    assert!(host.retired_equipment_apc(0));
    let remove = host.summons.removed.last().context("missing APC destruction")?;
    assert_eq!(remove, &ObjectMessage::Destroy(id).message()?);
    assert!(!peer.receive_object(22, ObjectMessage::Destroy(id), &room.collision)?);
    assert!(peer.receive_object(11, ObjectMessage::Destroy(id), &room.collision)?);
    assert!(!peer.receive_object(11, ObjectMessage::Destroy(id), &room.collision)?);
    peer.install_equipment_summons(
        &pvf, &room.collision, &room, &catalog, &rules, &mut remote, &[], &mut other, 30850,
    )?;
    assert!(peer.retired_equipment_apc(0));
    assert_eq!(remote.0.len(), 1);
    assert_eq!(remote.0[0].network, Some(peer.monsters[1].identity()));
    // 10442 整套效果召唤哥布林。移开角色本体，用普通 MOB 攻击框打中地图怪物。
    for right in [false, true] {
        let (_, _, mut solo, _) = fixture()?;
        solo.install_control(11, None, 0);
        let mut solo_owner = actor(&pvf, 11, [400, 180, 0])?;
        let mut list = Summons::default();
        list.create(&pvf, SummonRequest {
            owner, target: [400, 180, 0], right: true, kind: Kind::Monster,
            index: 1, level: 10, duration: 60000, limit: 1,
        }, 0)?;
        list.0[0].bind_equipment(0xf000, false, SummonOptions::equipment(60000), [130, 120])?;
        list.advance(5000, &[owner])?;
        list.publish(&mut solo_owner.objects, &[owner], 5000)?;
        solo.install_equipment_summons(&pvf, &room.collision, &room, &catalog, &rules, &mut list, &[], &mut solo_owner, 5000)?;
        solo.monsters[0].position = [540., 180., 0.];
        solo.monsters[0].right = right;
        solo.monsters[0].hp = 1;
        let mut kills = Vec::new();
        for now in (5000..15000).step_by(16) {
            solo_owner.runtime.resources.now_ms = now;
            kills.extend(solo.update(&mut solo_owner, &room.collision, now, &[])?);
            assert!(solo.monsters[0].position()[0] > solo.monsters[1].position()[0],
                    "目标朝右={right}，时间={now}");
            if !kills.is_empty() { break; }
        }
        assert_eq!(kills.len(), 1);
        assert_eq!((kills[0].0.monster_unique_id, kills[0].1), (10000, 11));
        assert!(!solo.monsters[1].is_map_monster());
    }
    Ok(())
}

/// 对照 578320 的对象范围和 5B1820 的来源去重，验证同队 MOB、无道具 APC 及敌方。
#[test]
fn equipment_summon_auras() -> Result<()> {
    use crate::character::equipment_effects::{AuraActor, CNRDAuraModule, EquipmentEffects};
    use dnf_pvf::summon::{Kind, SummonDocument};
    let (pvf, room, mut battle, _) = fixture()?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let rules = crate::character::equipment::EquipmentRules::load(&pvf)?;
    battle.install_control(11, None, 0);
    let pos = [480, 180, 0];
    let mut owner = actor(&pvf, 11, pos)?;
    let packet = SummonActorPacket {
        source: [0x111, 11], identity: [0x111, 29000], index: 20405, team: 0,
        level: 55, right: true, position: pos.map(|v| v as i16), stat: 120,
        options: SummonOptions::equipment(30000), actor: SummonActor::Apc,
    };
    let script = SummonDocument::load(&pvf, Kind::Apc, u32::from(packet.index))?;
    let apc = Apc::from_summon(&pvf, &catalog, &rules, &room, &script.path, packet, 0)?;
    let strength = apc.player.runtime.attributes.integer("[physical attack]")?;
    battle.apcs.push(apc);
    battle.summon(&pvf, &room.collision, &mut owner, native_summon()?, 0)?;
    for m in &mut battle.monsters { m.position = pos.map(|v| v as f32); }
    {
        use crate::character::active_status::{ActiveStatus, ActiveStatusSource};
        let a = &mut battle.apcs[0];
        let m = &battle.monsters[1];
        let source = ActiveStatusSource::character(&owner.runtime)?;
        assert!(a.sees([1179, 180, 0]) && !a.sees([1180, 180, 0]));
        assert!(a.player.runtime.set_active_status(ActiveStatus::Blind, 1, 1000, &[50, 0], source)?);
        assert!(a.sees([493, 180, 0]) && !a.sees([494, 180, 0]));
        a.player.runtime.remove_active_status(ActiveStatus::Blind, false)?;
        assert!(a.sees([495, 180, 0]));
        assert!(!m.enemy_of_character(&a.player, a.team));
        assert!(a.player.runtime.set_active_status(ActiveStatus::Confuse, 1, 1000, &[1], source)?);
        assert!(m.enemy_of_character(&a.player, a.team));
        a.player.runtime.remove_active_status(ActiveStatus::Confuse, false)?;
        assert!(!m.enemy_of_character(&a.player, a.team));
    }
    let actor = AuraActor { identity: packet.source, position: pos, team: 0, excluded: false };
    let mut effects = EquipmentEffects::default();
    for item in [35032, 35032, 27037, 27623, 29928, 26203] {
        let aura = catalog.0[&item].parameters.as_ref().unwrap().ability.item_aura.clone()
            .with_context(|| format!("no aura on {item}"))?;
        effects.auras.push(CNRDAuraModule::new(aura, None, None));
    }
    let m = &mut battle.monsters[1];
    let def = m.defense_values();
    let hp = m.max_hp();
    let mp = m.max_mp();
    let original = m.attack_values().strength;
    m.equipment_stat(&effects.auras[2].aura.change, 2000, 0);
    let enemy = battle.monsters[0].attack_values().strength;
    for (now, delta, inside) in [(0, 300, true), (499, 301, true), (500, 301, false), (1000, 0, true), (1001, 0, false)] {
        let mut actors = vec![actor];
        battle.append_aura_actors(&mut actors);
        if now == 1001 { effects.auras.clear(); }
        effects.advance(now, AuraActor { position: [pos[0] + delta, pos[1], 0], ..actor }, &actors);
        battle.sync_equipment_auras(std::iter::once(&effects), &[])?;
        let n = i32::from(inside);
        let m = &battle.monsters[1];
        assert_eq!(battle.monsters[0].attack_values().strength, enemy);
        assert_eq!(m.attack_values().strength, original + 15. * n as f32);
        assert_eq!(m.max_hp(), hp + 150 * n);
        assert_eq!(m.max_mp(), mp + 200 * n);
        assert_eq!(m.defense_values().defense[0], def.defense[0] + 50 * (1 + n));
        assert_eq!(m.defense_values().elemental_resistance[2], def.elemental_resistance[2] + 20 * n);
        assert_eq!(battle.apcs[0].player.runtime.attributes.integer("[physical attack]")?, strength + 15 * n);
    }
    Ok(())
}

/// 26116 的按键由 AIC 自行选择，用两个房间实例回放 05、15 和物件状态。
#[test]
fn equipment_summon_apc_driver() -> Result<()> {
    use dnf_pvf::summon::{Kind, SummonDocument};
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, StationaryObjectPacket};
    let (pvf, room, mut battle, group) = fixture()?;
    let (_, _, mut peer, _) = fixture()?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let rules = crate::character::equipment::EquipmentRules::load(&pvf)?;
    let mut owner = actor(&pvf, 11, [80, 180, 0])?;
    let other = actor(&pvf, 22, [90, 180, 0])?;
    let packet = SummonActorPacket {
        source: [0x111, 11], identity: [0x111, 29000], index: 20405, team: 0,
        level: 55, right: true, position: [480, 180, 0], stat: 120,
        options: SummonOptions::equipment(30000), actor: SummonActor::Apc,
    };
    let script = SummonDocument::load(&pvf, Kind::Apc, u32::from(packet.index))?;
    for (b,id) in [(&mut battle,11),(&mut peer,22)] {
        b.install_control(id,Some(group),0);
        let mut a = Apc::from_summon(&pvf, &catalog, &rules, &room, &script.path, packet, 0)?;
        a.setMaster(11,id);
        a.player.runtime.damage.clock=||0;
        b.apcs.push(a);
        let m=&mut b.monsters[0];
        m.position=[600.,180.,0.];
        m.hp=1;
        m.right=false;
    }
    let mut states=Vec::new();
    let mut created=0;
    let mut deaths=Vec::new();
    let mut relayed=0;
    let mut lifted = false;
    for now in (0..10000).step_by(16) {
        owner.runtime.resources.now_ms=now;
        peer.apcs[0].player.runtime.resources.now_ms=now;
        deaths.extend(battle.update(&mut owner,&room.collision,now,&[&other])?);
        battle.create_apc_objects(&pvf,&room.collision,&mut owner,&[&other],now)?;
        let a=&mut battle.apcs[0];
        let code=a.player.runtime.action.state.native_code();
        if states.last()!=Some(&code){states.push(code);}
        for msg in std::mem::take(&mut a.outgoing) {
            if msg.opcode==CREATE_PASSIVE_OBJECT {
                let p=StationaryObjectPacket::<6>::decode_body(&msg.body)?;
                assert_eq!(p.index,24002);
                assert_eq!(p.parameter,800);
                assert_eq!(p.owner,Some(packet.identity));
                assert!(!peer.receive_apc_skill_object(22,now,p.clone())?);
                let mut bad=p.clone();
                bad.data[2]^=1;
                assert!(!peer.receive_apc_skill_object(11,now,bad)?);
                assert!(peer.receive_apc_skill_object(11,now,p.clone())?);
                assert!(!peer.receive_apc_skill_object(11,now,p)?);
                created+=1;
            } else if msg.opcode==SET_STATE {
                let state=SetStatePacket::decode_body(&msg.body)?;
                assert!(peer.receive_object(11,ObjectMessage::State(state),&room.collision)?);
            }
        }
        for hit in std::mem::take(&mut battle.hits) {
            if a.owns(hit.attacker) {
                assert_ne!(hit.attacker,packet.identity);
                assert!(peer.receive_hit(&mut owner,hit.clone())?);
                assert!(!peer.receive_hit(&mut owner,hit)?);
                relayed+=1;
            }
        }
        lifted |= matches!(battle.monsters[0].state, State::Knockback(_));
        if !a.player.runtime.resources.motions.isCarryWeapon() && lifted && relayed == 1 {break;}
    }
    assert_eq!(created,1,"states={states:?} deaths={deaths:?}");
    for b in [&battle,&peer] {
        let a=&b.apcs[0];
        assert!(!a.player.runtime.resources.motions.isCarryWeapon(),"states={states:?}");
        assert_eq!(a.player.objects.object_auras().count(),1);
    }
    // 6B3992 产生 13，但 WillDriver.atk 没有 4700D0 的三个伤害来源。击杀由后续职业攻击验证。
    assert!(lifted && deaths.is_empty(), "states={states:?} deaths={deaths:?}");
    assert_eq!(relayed,1);
    for b in [&battle, &peer] {
        assert_eq!(b.monsters[0].hp, 1);
        assert!(b.monsters[0].killer.is_none());
        assert!(b.death_contributions(10000).is_empty());
    }
    let obj=&peer.apcs[0].player.objects.instances[0];
    let [x,y,_]=obj.position();
    assert!(obj.driver_contact([x+150,y,0]).is_some());
    assert!(obj.driver_contact([x+151,y,0]).is_none());
    assert!(obj.driver_contact([x,y,1]).is_none());
    let mut point=crate::character::equipment_effects::AuraActor{
        identity:packet.source,position:[x+400,y,0],team:0,excluded:false,
    };
    for (now,dx,inside) in [(2000,400,true),(2249,401,true),(2250,401,false)] {
        point.position[0]=x+dx;
        let changes=battle.object_aura_changes(now,&[point],std::iter::empty());
        assert_eq!(changes.len(),usize::from(inside));
    }
    // 第二段输入沿用 AIC 的实际技能槽。短按重放，长按在第三帧收回。
    let mut devices=crate::input::BindingInputContext::default();
    for (start,hold) in [(12000,false),(24000,true)] {
        let mut effects=0;
        let mut objects=0;
        for now in (start..start+900).step_by(10) {
            let p=&mut battle.apcs[0].player;
            let key=p.skill_environment.bindings.shortcuts[0];
            devices.primary.set_key(key,hold || now==start);
            let held=p.skill_environment.bindings.sample(&mut devices,&mut p.runtime,true);
            p.update(now,&held,Some(&room.collision))?;
            let mut out=Vec::new();
            p.apply_notifications(Some(&mut out))?;
            p.objects.publish_creations(0,&mut out)?;
            peer.apcs[0].player.runtime.resources.now_ms=now;
            for msg in out {
                match msg.opcode {
                    SET_STATE=>{
                        let state=SetStatePacket::decode_body(&msg.body)?;
                        assert!(peer.receive_object(11,ObjectMessage::State(state),&room.collision)?);
                    }
                    dnf_protocol::peer::CHANGE_SKILL_EFFECT=>{
                        let effect=dnf_protocol::peer::SkillEffectPacket::<1>::decode_body(&msg.body)?;
                        assert_eq!(effect.data,[u8::from(hold)]);
                        assert!(peer.apcs[0].player.receive_skill_effect(effect)?);
                        assert!(!peer.apcs[0].player.receive_skill_effect(effect)?);
                        for side in [&battle, &peer] {
                            let runtime = &side.apcs[0].player.runtime;
                            let colors = &runtime.resources.weapon_colors;
                            assert_eq!(colors.len(), usize::from(hold));
                            if let Some(fade) = colors.last() {
                                assert_eq!(fade.start, now);
                                for (dt, alpha) in [(0,Some(0)),(250,Some(127)),(499,Some(254)),(500,None)] {
                                    assert_eq!(fade.alpha(now+dt, 0), alpha);
                                    assert_eq!(fade.render(now+dt, 0), None);
                                }
                                assert_eq!(runtime.common_skills.status_changes(now)
                                    .filter(|(_,_,skill)| *skill == Some(13)).count(), 0);
                            }
                        }
                        effects+=1;
                    }
                    CREATE_PASSIVE_OBJECT=>{
                        let q=StationaryObjectPacket::<6>::decode_body(&msg.body)?;
                        assert_eq!(q.data[0],1);
                        assert!(peer.receive_apc_skill_object(11,now,q)?);
                        objects+=1;
                    }
                    _=>{}
                }
            }
        }
        assert_eq!((effects,objects),(1,usize::from(!hold)));
        for b in [&battle,&peer] {
            assert_eq!(!b.apcs[0].player.runtime.resources.motions.isCarryWeapon(),!hold);
            assert_eq!(b.apcs[0].player.objects.object_auras().count(),usize::from(!hold));
        }
    }
    Ok(())
}

/// 26116 的 20405 与洛兰实际怪物相互选敌。只有 APC 控制端受击，装备事件不转给玩家。
#[test]
fn equipment_summon_apc_encounter() -> Result<()> {
    // 先保持双方自由走位，再单独覆盖正面接触，不能把是否躲过前摇当成受击判定。
    summon_apc_encounter(false)?;
    summon_apc_encounter(true)
}

/// 自主交战时核对绕到身后的挥空，正面样本用原攻击帧驱动伤害、反击和退场。
fn summon_apc_encounter(frontal: bool) -> Result<()> {
    use dnf_pvf::summon::{Kind, SummonDocument};
    let (pvf, room, mut battle, _) = fixture()?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let rules = crate::character::equipment::EquipmentRules::load(&pvf)?;
    battle.install_control(11, None, 0);
    let mut owner = actor(&pvf, 11, [80, 180, 0])?;
    let packet = SummonActorPacket {
        source: [0x111, 11], identity: [0x111, 29000], index: 20405, team: 0,
        level: 55, right: true, position: [480, 180, 0], stat: 120,
        options: SummonOptions::equipment(30000), actor: SummonActor::Apc,
    };
    let script = SummonDocument::load(&pvf, Kind::Apc, u32::from(packet.index))?;
    let mut apc = Apc::from_summon(&pvf, &catalog, &rules, &room, &script.path, packet, 0)?;
    apc.setMaster(11, 11);
    apc.player.runtime.damage.clock = || 0;
    let hp = apc.player.runtime.hp.value;
    let player_hp = owner.runtime.hp.value;
    battle.apcs.push(apc);
    assert_eq!(battle.attack_owner(packet.identity), Some(packet.identity[1]));
    let m = &mut battle.monsters[0];
    // 5017A0 允许停步时转向。固定控制席的时钟和抽样，让 APC 在出招后才越过哥布林。
    owner.runtime.damage.clock = || 0;
    owner.runtime.damage.random.borrow_mut().seed = if frontal { 7 } else { 5 };
    // 849A7B 的取样会改变追击轨迹。825、830、835 均出现先向右出招，再被 APC 绕到左侧的过程。
    m.position = [if frontal { 675. } else { 830. }, 180., 0.];
    m.right = false;
    m.awake = true;
    // 让自主交战持续到实际命中，反击时再设置一击可击杀的生命值。
    m.hp = 100000;
    let mut attack_facing = None;
    let mut missed = false;
    let mut hits = false;
    let mut placed = false;
    let mut targeted = false;
    let mut counter = false;
    let mut deaths = Vec::new();
    for now in (0..30000).step_by(16) {
        owner.runtime.resources.now_ms = now;
        // 绕后样本先自由交战到出现真实挥空，再和正面样本一样对齐攻击框。后续每次命中仍由战斗判定。
        if (frontal || missed) && targeted && !placed
            && matches!(battle.monsters[0].state, State::Waiting | State::Moving)
        {
            placed = true;
            // 等实际选敌和意念驱动的击退结束，再按 ANI 的首个有效攻击框中心布置正面接触。
            let m = &mut battle.monsters[0];
            let [x, y, _] = battle.apcs[0].player.runtime.position();
            let (frame, bounds) = m.data.skills[0].motion.clip.frames.iter().enumerate()
                .find_map(|(i, f)| f.attack_boxes.first().map(|b| (i, *b)))
                .context("哥布林缺少攻击框")?;
            m.position = [(x + bounds[0] + bounds[3] / 2) as f32, y as f32, 0.];
            m.right = false;
            m.switch_at(State::Attack(0), now, Some(frame as i32))?;
        }
        deaths.extend(battle.update(&mut owner, &room.collision, now, &[])?);
        targeted |= battle.monsters[0].control.target == Some(crate::action::Key::Character(packet.identity));
        hits |= battle.apcs[0].player.runtime.hp.value < hp;
        let m = &battle.monsters[0];
        let apc = &battle.apcs[0].player;
        // 必须在同一次攻击中从正面越过出招者；起手就已经站在背后不算。
        if !matches!(m.state, State::Attack(_)) {
            attack_facing = None;
        } else if (apc.runtime.position()[0] > m.position()[0]) == m.right {
            attack_facing = Some(m.right);
        }
        if !frontal && !hits && targeted && attack_facing == Some(m.right)
            && (apc.runtime.position()[0] > m.position()[0]) != m.right
            && let Some(frame) = m.animation.current_frame()
            && !frame.attack_boxes.is_empty()
            && let Some(target) = apc.runtime.resources.motions.current_frame()
            && intersect_animation_boxes(
                &frame.attack_boxes, m.position(), m.right, &target.damage_boxes,
                apc.runtime.position(), apc.runtime.resources.facing == MovementDirection::Right,
            ).is_none()
        {
            missed = true;
        }
        // 单独验证受击恢复后的 KEY、职业攻击框和击杀。显式选择 AIC 第 3 条 choping.key。
        if hits && !counter && battle.apcs[0].player.runtime.action.state.native_code() == 0 {
            battle.monsters[0].hp=1;
            counter = battle.apcs[0].ai.select(3, now).is_some();
        }
        assert!(battle.equipment_hits.is_empty());
        if !deaths.is_empty() { break; }
    }
    let a = &battle.apcs[0];
    assert_eq!(owner.runtime.hp.value, player_hp);
    assert!(targeted, "monster did not target APC");
    if !frontal {
        // 挥空只限这一击。之后的正面重叠仍须受击并由 APC 反击。
        assert!(missed, "自主交战未出现绕后挥空");
    }
    assert!(placed, "未能进入正面接触，frontal={frontal}");
    assert!(hits && counter, "受击后未启动反击，frontal={frontal}");
    assert_eq!(deaths.len(), 1, "state={:?}, position={:?}, mob={:?}", a.player.runtime.action.state, a.player.runtime.position(), battle.monsters[0].position());
    assert_eq!(deaths[0].1, packet.identity[1]);
    // 击杀后让 APC 死亡。保留受击动作和死亡时钟，只在 5 到期后由控制端发送 17。
    let a = &mut battle.apcs[0];
    let start = a.player.runtime.resources.now_ms;
    a.player.runtime.hp.value = 0;
    a.player.runtime.hp.dead = true;
    assert!(!a.death_finished(start + 1000)?);
    a.player.runtime.enter_common_action(crate::character::action_entry::ActionEntryRequest {
        state: crate::character::state::CharacterState::Dead, arguments: vec![0],
        reset_state_timer: true, reset_body_motion: false,
    })?;
    let end = start + super::super::death::duration(a.player.runtime.attributes.integer("[hp max]")?, packet.identity[1]);
    let mut list = crate::character::equipment_effects::summon::Summons::default();
    for time in [end - 1, end, end + 1] {
        battle.install_equipment_summons(&pvf, &room.collision, &room, &catalog, &rules, &mut list, &[], &mut owner, time)?;
        assert_eq!(battle.retired_equipment_apc(0), time >= end);
        assert_eq!(battle.summons.removed.len(), usize::from(time >= end));
    }
    Ok(())
}

/// 0E 的失明状态只在没有目标时降低恢复。反复刷新不会把缓存连续除以四。
#[test]
fn equipment_summon_blind() -> Result<()> {
    use crate::attack::AttackActiveStatus;
    use crate::character::active_status::{ActiveStatus, ActiveStatusSource};
    let (pvf, _, mut battle, _) = fixture()?;
    let owner = actor(&pvf, 11, [500, 180, 0])?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    let data = Arc::get_mut(&mut m.data).unwrap();
    data.hp_regeneration = 19;
    data.hp_regen_rate = Doc::parse(b"[hp regen rate] 0.125 0.5")?.hp_regen_rate()?;
    let source = ActiveStatusSource::character(&owner.runtime)?;
    let slot = AttackActiveStatus {
        status: ActiveStatus::Blind as i32,
        level: 1,
        duration: 15000,
        parameters: vec![50, 0],
        ..Default::default()
    };
    assert!(m.equipment_status(&pvf, 11, slot, source, 0, 0)?.is_some());
    for kind in 0..=8 {
        m.info.monster_type = kind;
        m.target_regeneration = None;
        m.selected_regeneration = None;
        let max = m.max_hp();
        for target in [false, false, true, false] {
            m.control.target = target.then_some(crate::action::Key::Character([0x111, 11]));
            m.refresh_target_regeneration();
            let expected = match kind {
                3 | 8 if target => Some(19 + max / 8),
                3 | 8 => Some((19 + max / 2) / 4),
                1 | 2 | 6 | 7 => Some(if target { 19 } else { 4 }),
                _ => None,
            };
            assert_eq!(m.selected_regeneration, expected);
        }
    }
    Ok(())
}

/// 离开光环与失去控制期间不补发 HP，零基础恢复也能受种类 14 影响。
#[test]
fn equipment_summon_regeneration() -> Result<()> {
    let (_, _, mut battle, _) = fixture()?;
    let m = &mut battle.monsters[0];
    Arc::get_mut(&mut m.data).unwrap().hp_regeneration = 0;
    m.hp = 1;
    for (ms, inside, controlled, expected) in [
        (5000, false, true, 1),
        (5500, true, true, 1),
        (6000, true, true, 2),
        (7000, true, false, 2),
        (11000, false, true, 2),
        (12000, true, true, 3),
    ] {
        m.aura_changes.clear();
        if inside {
            m.aura_changes.push(crate::global::status::CreateChangeStatus(14, false, 100.));
        }
        m.advance_equipment(m.created + ms, controlled)?;
        assert_eq!(m.hp, expected);
    }
    Ok(())
}

/// 两席通过 16、05、15、33、17 验证怪物自身 ACT 的静止与移动物件。
#[test]
fn equipment_summon_act() -> Result<()> {
    let (pvf, room, mut host, group) = fixture()?;
    let (_, _, mut peer, _) = fixture()?;
    let map = &room.collision;
    let mut owner = actor(&pvf, 11, [180, 180, 0])?;
    let mut controller = actor(&pvf, 22, [500, 180, 0])?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut now = 0;
    for (index, slots) in [
        (61729, &[(0, 8483), (1, 8484), (2, 8485), (4, 40008)][..]),
        (61730, &[(0, 8683)][..]),
    ] {
        let mut packet = native_summon()?;
        let row = &mut packet.monsters[0];
        row.parameters.as_mut().unwrap().lifetime = 0;
        row.parameters.as_mut().unwrap().skill_level = 0;
        row.identity[1] = u16::MAX;
        row.index = index;
        row.action = 0;
        row.data.clear();
        let id = host.summon(&pvf, map, &mut owner, packet, now)?[0];
        host.distribute(&owner, &[&controller], now);
        let mut outgoing = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut outgoing)?;
        for msg in transfer(0, outgoing)? {
            if msg.opcode == SUMMON_MONSTER {
                assert!(peer.receive_summon(
                    &pvf,
                    map,
                    &owner,
                    SummonPacket::decode_body(&msg.body)?,
                    now
                )?);
            } else if let Some(obj) =
                ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
            {
                peer.receive_object(11, obj, map)?;
            }
        }
        let k = peer.monsters.len() - 1;
        assert_eq!(peer.monsters[k].master(), Some(22));
        // 逐一检查原下标时隔离下一次自主出招，避免上一发飞行中再次切招。
        peer.monsters[k].next_think = i32::MAX;
        for &(slot, obj_index) in slots {
            let m = &mut peer.monsters[k];
            m.right = slot != 2;
            let i = m.data.attack_slot(slot).context("缺少攻击动作")?;
            m.switch(State::Attack(i), now)?;
            let mut created = None;
            let mut removed = false;
            let mut behaviors = 0;
            let mut emitted = false;
            let mut detached_hit = false;
            for _ in 0..150 {
                controller.runtime.resources.now_ms = now;
                peer.update(&mut controller, map, now, &[&owner])?;
                let m = &mut peer.monsters[k];
                controller.particles.advance_monster_particles(
                    &pvf,
                    &mut m.objects,
                    &mut m.object_particles,
                    now,
                )?;
                emitted |= !controller.particles.particles.is_empty();
                let mut out = Vec::new();
                peer.collect_peer([0x111, 22], [0; 2], now, &mut out)?;
                for msg in transfer(1, out)? {
                    if msg.opcode == CREATE_PASSIVE_OBJECT {
                        let (owner_id, identity, idx) = if let Ok(p) =
                            StationaryObjectPacket::<0>::decode_body(&msg.body)
                        {
                            (p.owner.unwrap(), p.identity, p.index)
                        } else {
                            let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(
                                &msg.body,
                            )?;
                            (p.owner, p.identity, p.index)
                        };
                        if owner_id != id {
                            continue;
                        }
                        assert_eq!(idx, obj_index);
                        assert_eq!(created.replace(identity), None);
                        let mut invalid = msg.clone();
                        *invalid.body.last_mut().unwrap() ^= 1;
                        assert!(!host.receive_summon_creation(11, id, identity, &msg, now)?);
                        assert!(
                            !host.receive_summon_creation(22, id, identity, &invalid, now)?
                        );
                        assert!(
                            host.receive_summon_creation(22, id, identity, &msg, now)?,
                            "{idx} {:?}",
                            host.monsters[k].state
                        );
                        assert!(!host.receive_summon_creation(22, id, identity, &msg, now)?);
                        let o = host.monsters[k].objects.instances.last().unwrap();
                        if obj_index == 40008 {
                            // 移到爆炸范围，下一次碰撞前双方均已收到来源的 17。
                            peer.monsters[0].position = o.position().map(|n| n as f32);
                        }
                        assert_eq!(
                            o.source_level,
                            i32::from(host.monsters[k].info.monster_level)
                        );
                        assert_eq!(
                            o.position(),
                            peer.monsters[k]
                                .objects
                                .instances
                                .last()
                                .unwrap()
                                .position()
                        );
                    } else if msg.opcode == DO_BEHAVIOR {
                        let p = BehaviorPacket::decode_body(&msg.body)?;
                        if Some(p.source) == created {
                            assert!(host.receive_monster_behavior(22, &p, now)?);
                            behaviors += 1;
                        }
                    } else if let Some(obj) =
                        ObjectMessage::decode(&msg, [0; 2], [0x111, 22], |id| host.motion(id))?
                    {
                        if let ObjectMessage::Hit(h) = obj {
                            if obj_index == 40008 && Some(h.attacker) == created {
                                assert!(host.monsters[k].acknowledged);
                                assert!(host.receive_hit(&mut controller, h.clone())?);
                                assert!(!host.receive_hit(&mut controller, h)?);
                                detached_hit = true;
                            } else {
                                host.receive_hit(&mut controller, h)?;
                            }
                        } else {
                            if matches!(obj,ObjectMessage::Destroy(shot) if Some(shot)==created)
                            {
                                removed = true;
                            }
                            host.receive_object(22, obj, map)?;
                        }
                    }
                }
                now += 16;
                if removed {
                    break;
                }
            }
            assert!(created.is_some(), "{obj_index} 未创建");
            assert!(removed, "{obj_index} 未回收");
            if obj_index == 40008 {
                assert!(emitted);
                assert!(detached_hit);
                for b in [&peer, &host] {
                    let source = &b.monsters[k];
                    assert!(source.acknowledged && !source.visible());
                    assert!(source.act_color.is_some());
                    assert_eq!(b.attack_owner(id), Some(11));
                }
                peer.retire_summons(&mut controller, &[&owner]);
                host.retire_summons(&mut owner, &[&controller]);
                assert!(!host.has_object(id) && !peer.has_object(id));
            }
            // PTL 的 1500 毫秒寿命先于第 12 帧。只会分派第 0、4、8 帧的重置。
            if obj_index == 8485 {
                assert_eq!(behaviors, 3);
            }
        }
        if index == 61730 {
            // TackleReady 只负责延迟切换，奔跑由 TackleRun 自己的变量、触发开关和时钟结束。
            let mut started = None;
            let mut moving = false;
            let mut stopped = false;
            let m = &mut peer.monsters[k];
            let ready = m.data.attack_slot(2).unwrap();
            let run = m.data.attack_slot(3).unwrap();
            m.right = false;
            m.switch(State::Attack(ready), now)?;
            let x = m.position()[0];
            for _ in 0..350 {
                controller.runtime.resources.now_ms = now;
                peer.update(&mut controller, map, now, &[&owner])?;
                let mut out = vec![];
                peer.collect_peer([0x111, 22], [0; 2], now, &mut out)?;
                for msg in transfer(1, out)? {
                    let Some(obj) = ObjectMessage::decode(&msg, [0; 2], [0x111, 22], |id| host.motion(id))?
                        else { continue };
                    if obj.identity() != id { continue; }
                    if let ObjectMessage::Motion(p) = &obj {
                        moving |= p.velocity[0] == -600.;
                    }
                    assert!(host.receive_object(22, obj, map)?);
                }
                assert_eq!(peer.monsters[k].state, host.monsters[k].state);
                if peer.monsters[k].state == State::Attack(run) {
                    let start = *started.get_or_insert(now);
                    assert!(now - start < 1000);
                } else if let Some(start) = started {
                    assert!((1000..1016).contains(&(now - start)));
                    assert_eq!(peer.monsters[k].state, State::Waiting);
                    assert!(peer.monsters[k].position()[0] < x);
                    stopped = true;
                    break;
                }
                now += 16;
            }
            assert!(moving && stopped);
        }
    }
    Ok(())
}

/// 同一次更新中两发弹、两个目标。换主后首发遇阻，后一发贯穿，旧发射者仍负责 13。
#[test]
fn equipment_summon_projectile_contacts() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    let (pvf, room, mut b, group) = fixture()?;
    let mut owner = actor(&pvf, 11, [180, 180, 0])?;
    b.install_control(11, Some(group), 0);
    let pos = b.monsters[0].position();
    let mut info = b.monsters[0].info.clone();
    info.monster_unique_id += 1;
    let second = Monster::spawn(b.monsters[0].data.clone(), info, pos, true, 0)?;
    b.monsters.push(second);
    let mut packet = native_summon()?;
    packet.monsters[0].index = 61729;
    packet.monsters[0].action = 0;
    packet.monsters[0].data.clear();
    packet.monsters[0].parameters.as_mut().unwrap().skill_level = 0;
    let id = b.summon(&pvf, &room.collision, &mut owner, packet, 0)?[0];
    for m in &mut b.monsters[..2] {
        m.set_master(Some(22), 0);
        m.animation.advance(0)?;
    }
    let m = &mut b.monsters[2];
    let def = Arc::new(ObjectDefinition::load(&pvf, 8484)?);
    let net = dnf_protocol::peer::passive_network(0);
    let stats = m.attack_values();
    for (uid, power) in [(41, 0), (42, 1000)] {
        m.objects.create_stationary(def.clone(), pos, true, 1, 0, (net, Some(uid)))?;
        let o = m.objects.instances.last_mut().unwrap();
        o.inherit_monster(&stats);
        o.body_target = Some(1);
        o.body_boxes = vec![[-100,-100,0,200,200,200]];
        o.piercing_power = Some(power);
        o.attack_enabled = true;
        m.objects.published.insert([net, uid]);
    }
    m.set_master(Some(22), 0);
    assert_eq!(b.attack_owner(id), Some(11));
    b.resolve_projectiles(2, 2, &mut owner, 0, true)?;
    let actual = b.hits.iter().map(|h| (h.attacker[1],h.target[1])).collect::<Vec<_>>();
    assert_eq!(actual, [(41,10000), (42,10000), (42,10001)]);
    b.resolve_projectiles(2, 2, &mut owner, 1, true)?;
    assert_eq!(b.hits.len(), 3);
    assert!(b.monsters[..2].iter().all(|m| m.hp == m.data.hp));
    Ok(())
}

/// 61730 从准备转冲撞和冲撞中途分别换主。第零帧计时不能因 06 从头开始。
#[test]
fn equipment_summon_tackle_transfer() -> Result<()> {
    let (pvf, room, mut b, group) = fixture()?;
    let map = &room.collision;
    let mut local = actor(&pvf, 22, [170, 180, 0])?;
    let owner = actor(&pvf, 11, [500, 180, 0])?;
    b.install_control(22, Some(group), 0);
    let mut packet = native_summon()?;
    let row = &mut packet.monsters[0];
    row.index = 61730;
    row.action = 0;
    row.data.clear();
    row.parameters.as_mut().unwrap().skill_level = 0;
    row.parameters.as_mut().unwrap().lifetime = 0;
    let id = row.identity;
    assert!(b.receive_summon(&pvf, map, &owner, packet, 0)?);
    b.monsters[0].confirm_death()?;
    let m = &mut b.monsters[1];
    m.next_think = i32::MAX;
    m.set_master(Some(11), 0);
    let ready = m.data.attack_slot(2).unwrap();
    let run = m.data.attack_slot(3).unwrap();
    m.switch(State::Attack(ready), 0)?;
    let mut start = None;
    let mut resumed = false;
    for now in (0..5000).step_by(16) {
        if start.is_none() && b.monsters[1].animation.finished {
            assert!(b.receive_master(11, id, 22));
        }
        if let Some(t) = start {
            if now - t == 16 {
                assert!(b.receive_master(11, id, 11));
            }
            if now - t == 512 {
                assert!(b.receive_master(11, id, 22));
                assert!(!b.receive_master(11, id, 22));
                resumed = true;
            }
        }
        local.runtime.resources.now_ms = now;
        b.update(&mut local, map, now, &[&owner])?;
        let m = &b.monsters[1];
        if m.state == State::Attack(run) {
            start.get_or_insert(now);
        } else if let Some(t) = start {
            assert!(resumed && (1000..1016).contains(&(now - t)));
            assert_eq!(m.state, State::Waiting);
            assert_eq!(b.attack_owner(id), Some(11));
            return Ok(());
        }
    }
    anyhow::bail!("接管后动作没有按时结束")
}

/// 从装备证据枚举真实 MOB。逐个走普通召唤工厂，检查独立生命、所属队伍和来源。
#[test]
fn equipment_summon_templates() -> Result<()> {
    let (pvf, room, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let refs: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/equipment-effects-exe.json"
    )))?;
    let mut errors = Vec::new();
    let mut owner = actor(&pvf, 11, [500, 180, 0])?;
    for entry in refs["references"].as_array().unwrap() {
        if entry["tag"] != "[summon monster]" { continue; }
        let mut packet = native_summon()?;
        let row = &mut packet.monsters[0];
        let index = entry["value"].as_u64().unwrap() as u16;
        row.index = index;
        row.identity[1] = u16::MAX;
        row.action = 0;
        row.data.clear();
        row.parameters.as_mut().unwrap().skill_level = 0;
        match battle.summon(&pvf, &room.collision, &mut owner, packet, 0) {
            Ok(ids) => {
                let m = battle.monsters.last().unwrap();
                assert!(m.hp > 0 && !m.is_map_monster());
                assert_eq!(m.data.action.is_some(), matches!(index, 61729 | 61730));
                if index == 61729 {
                    for i in [0, 1, 2, 4] {
                        let slot = m.data.attack_slot(i).context("缺少 ACT 攻击槽")?;
                        assert_eq!(m.data.skills[slot].motion.creations.len(), 1);
                    }
                }
                assert_eq!(m.team(), 0);
                assert_eq!(battle.attack_owner(ids[0]), Some(11));
            }
            Err(e) => errors.push(format!("{index}: {e:#}")),
        }
    }
    assert!(errors.is_empty(), "{errors:#?}");
    Ok(())
}

/// 在更新之前发送 16h。901 等级与角色不同，倍率必须按角色登记行取两次整数结果。
#[test]
fn apc_tower_summon_health() -> Result<()> {
    let (pvf, room, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let mut player = actor(&pvf, 11, [500, 180, 0])?;
    let mut packet = native_summon()?;
    packet.monsters[0].index = 901;
    packet.monsters[0].level = 19;
    packet.monsters[0].identity[1] = u16::MAX;
    let script = dnf_pvf::town::dungeon::DungeonScript::load(&pvf, 11000)?;
    let table = dnf_pvf::parameter::TowerEqualization::load(&pvf, &script)?;
    let level = i32::from(player.runtime.level);
    let rate = table.rate(level, 2, packet.team, 0x211);
    battle.tower = Some(table);
    let ids = battle.summon(&pvf, &room.collision, &mut player, packet, 0)?;
    let m = battle.monsters.last().unwrap();
    assert_eq!(battle.registered_level(ids[0]), level);
    let mut value = m.data.hp_attribute;
    value.base = (f64::from(value.base) * f64::from(rate)) as i32;
    value.base = (f64::from(value.base) * f64::from(0.2_f32)) as i32;
    assert_eq!(m.hp, value.integer());
    assert_eq!(m.max_hp(), m.hp);
    Ok(())
}

/// 94591A 对玩家召唤的怪物按主人的登记等级合并倍率，仅截断一次。房主在蓝队时仍按红队召唤者登记。
#[test]
fn war_room_summon_health() -> Result<()> {
    use dnf_protocol::warroom::{OPEN, Seat, WarRoomInfo, WAIT};
    use dnf_pvf::town::dungeon::WarRoomEqualize;
    let pvf = crate::test_archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let table = WarRoomEqualize::load(&pvf)?;
    let mut seats = [Seat { state: OPEN, actor: u16::MAX }; 8];
    seats[0] = Seat { state: 2, actor: 22 };
    seats[7] = Seat { state: 1, actor: 11 };
    let war = maps.war_room(&pvf, WarRoomInfo {
        room: 17, dungeon_kind: 0, level_separation: 0, list_index: 0, state: WAIT, map: 45000, seats,
    })?;
    let room = war.enter(&pvf, 0)?;
    let mut battle = Battle::load(&pvf, &maps, &room, false, 0)?;
    battle.install_control(11, None, 0);
    battle.install_war_control(&war.info, 0)?;
    let mut player = PlayerCharacter::load_job(&pvf, 0, [500., 180., 0.], 0, 0, 20, 0)?;
    player.runtime.network_identity = Some([0x111,11]);
    player.runtime.pvp_group = crate::dungeon::warroom::seat_group(&war.info, 7);
    player.install_war_room_skills(&pvf, &table.levels[0], &[])?;
    let mut packet = native_summon()?;
    packet.monsters[0].index = 901;
    packet.monsters[0].level = 19;
    packet.monsters[0].identity[1] = u16::MAX;
    let ids = battle.summon(&pvf, &room.collision, &mut player, packet, 0)?;
    let m = battle.monsters.last().unwrap();
    let rates = table.levels[0].rows[19];
    assert_eq!(m.data.war_rates(), Some(rates));
    assert_eq!(battle.registered_level(ids[0]), 20);
    let mut value = m.data.hp_attribute;
    value.base = (f64::from(value.base) * f64::from(rates[2] * table.slave_hp_equalization)) as i32;
    assert_eq!(m.team(),0);
    assert_eq!(m.hp, value.integer());
    assert_eq!(m.max_hp(), m.hp);
    Ok(())
}

/// 同一房间交错收到不同继承值、等级和技能等级，只有相同输入才允许复用模板。
#[test]
fn summon_template_parameters() -> Result<()> {
    let (pvf, room, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let mut player = actor(&pvf, 11, [500, 180, 0])?;
    let mut packet = native_summon()?;
    let mut templates = Vec::new();
    for (inherited, level, skill) in [(100,19,6), (0,19,6), (100,20,6), (100,19,1), (100,19,6)] {
        packet.inherited = inherited;
        let row = &mut packet.monsters[0];
        row.index = 901;
        row.identity[1] = u16::MAX;
        row.level = level;
        row.parameters.as_mut().unwrap().skill_level = skill;
        battle.summon(&pvf, &room.collision, &mut player, packet.clone(), 0)?;
        templates.push(battle.monsters.last().unwrap().data.clone());
    }
    for other in &templates[1..4] {
        assert!(!Arc::ptr_eq(&templates[0], other));
    }
    assert!(Arc::ptr_eq(&templates[0], &templates[4]));
    Ok(())
}

/// 901 使用真实召唤技能属性表。以 502F70 原指令的十项输出核对基础资料和最终模板。
#[test]
fn summon_sandor_attributes() -> Result<()> {
    let (pvf, room, mut battle, group) = fixture()?;
    let expected: [i32; 10] = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/resources/evidence/summon-attributes.json"
    )))?;
    let mut player = actor(&pvf, 11, [500, 180, 0])?;
    battle.install_control(11, Some(group), 0);
    let mut packet = native_summon()?;
    packet.inherited = 100;
    let row = &mut packet.monsters[0];
    row.index = 901;
    row.level = 19;
    row.parameters.as_mut().unwrap().skill_level = 6;
    let (_, doc) = Doc::load(&pvf, &Doc::paths(&pvf)?, row.index)?;
    let mut values = battle.tables.row(doc.ability_table()?, row.level.into())?;
    let rates =
        dnf_pvf::parameter::EtcParameterDocument::parse(&pvf.read("etc/etcparameter.etc")?)?
            .summoned_monster_status_up_rate()?;
    summon::Growth {
        inherited: 100,
        rates: Some(rates),
        level: 6,
    }
    .apply(&doc, &mut values)?;
    health::apply_abilities(&doc, &mut values, false)?;
    assert_eq!(values[1..], expected);
    let mut base = row.clone();
    base.identity[1] = u16::MAX;
    base.parameters.as_mut().unwrap().skill_level = 1;
    packet.monsters.push(base);
    battle.summon(&pvf, &room.collision, &mut player, packet, 0)?;
    let m = &battle.monsters[1];
    assert_eq!(m.hp, expected[4]);
    assert_eq!(
        m.data.attacker.weapon_attack,
        [expected[6] as f32, expected[8] as f32]
    );
    assert_ne!(m.hp, battle.monsters[2].hp);
    Ok(())
}

/// 原八字节出场动作在空中换主时继续使用 04 的当前速度，而非重新应用最初高度。
#[test]
fn summon_launch_transfer() -> Result<()> {
    let (pvf, room, mut host, group) = fixture()?;
    let (_, _, mut peer, _) = fixture()?;
    let mut local = actor(&pvf, 11, [500, 180, 0])?;
    let mut remote = actor(&pvf, 22, [170, 180, 0])?;
    let map = &room.collision;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let packet = native_summon()?;
    let id = host.summon(&pvf, map, &mut local, packet.clone(), 0)?[0];
    assert!(peer.receive_summon(&pvf, map, &local, packet, 0)?);
    for b in [&mut host, &mut peer] {
        b.monsters[0].confirm_death()?;
    }
    assert!(peer.receive_master(11, id, 11));
    for now in [0, 200, 500] {
        host.update(&mut local, map, now, &[&remote])?;
        peer.update(&mut remote, map, now, &[&local])?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in out.into_iter().filter(|p| p.opcode == MOTION) {
            let motion =
                ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                    .unwrap();
            assert!(peer.receive_object(11, motion, map)?);
        }
    }
    let z = peer.monsters[1].position()[2];
    assert!(z > 0 && peer.motion(id).unwrap().velocity[2] < 0.);
    assert!(peer.receive_master(11, id, 22));
    peer.update(&mut remote, map, 600, &[&local])?;
    assert!(peer.monsters[1].position()[2] < z);
    peer.update(&mut remote, map, 1000, &[&local])?;
    assert_eq!(peer.monsters[1].position()[2], 0);
    assert_eq!(peer.attack_owner(id), Some(11));
    Ok(())
}

/// 用真实 MOB 比较到期前后状态。与地图怪物同号时不能触发 42、等待 38 或影响门。
#[test]
fn summon_lifetime() -> Result<()> {
    let (pvf, room, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let mut player = actor(&pvf, 11, [500, 180, 0])?;
    let other = actor(&pvf, 22, [500, 180, 0])?;
    let map = &room.collision;
    let packet = native_summon()?;
    let mut invalid = packet.clone();
    invalid.monsters.push(invalid.monsters[0].clone());
    assert!(battle.summon(&pvf, map, &mut player, invalid, 0).is_err());
    assert_eq!(battle.monsters.len(), 1);
    let id = battle.summon(&pvf, map, &mut player, packet.clone(), 0)?[0];
    assert_eq!(id, [0xf000, 10000]);
    assert_eq!(battle.monsters[1].position(), [500, 180, 0]);
    assert_eq!(battle.monsters[1].source(), Some([0x111, 11]));
    assert_eq!(battle.monsters[1].inherited(), Some(0));
    assert!(!battle.receive_summon(&pvf, map, &other, packet.clone(), 0)?);
    battle.monsters[0].confirm_death()?;
    assert!(battle.open());
    assert!(battle.update(&mut player, map, 1999, &[&other])?.is_empty());
    assert_eq!(battle.monsters[1].master(), Some(11));
    assert!(battle.monsters[1].hp > 0);
    let mut out = Vec::new();
    battle.collect_peer([0x111, 11], [0; 2], 1999, &mut out)?;
    assert_eq!(out[0], packet.message()?);
    assert_eq!(out[1].opcode, SET_MASTER);
    out.clear();
    assert!(battle.update(&mut player, map, 2000, &[&other])?.is_empty());
    battle.collect_peer([0x111, 11], [0; 2], 2000, &mut out)?;
    assert_eq!(
        out.iter().map(|m| m.opcode).collect::<Vec<_>>(),
        [SET_STATE, SET_HP, DESTROY_OBJECT]
    );
    assert_eq!(SetStatePacket::decode_body(&out[0].body)?.state, 13);
    assert_eq!(HpPacket::decode_body(&out[1].body)?.requested, 0);
    assert!(battle.monsters[1].acknowledged);
    assert_eq!(out[2], ObjectMessage::Destroy(id).message()?);
    for now in [2016, 2032] {
        assert!(battle.update(&mut player, map, now, &[&other])?.is_empty());
    }
    assert_eq!(battle.monsters.len(), 1);
    assert!(player.objects.summon_ids.contains(&id[1]));
    assert!(battle.summon(&pvf, map, &mut player, packet, 2048).is_err());
    assert!(battle.open());
    Ok(())
}

/// 16 在 06 后到。两层来源、断开与换主分别检查，父实例先移除时子实例继承根角色。
#[test]
fn summon_sources() -> Result<()> {
    let (pvf, room, mut battle, mut group) = fixture()?;
    battle.install_control(22, Some(group), 0);
    let owner = actor(&pvf, 11, [500, 180, 0])?;
    let mut local = actor(&pvf, 22, [500, 180, 0])?;
    let map = &room.collision;
    let mut packet = native_summon()?;
    let parent = packet.monsters[0].identity;
    assert!(!battle.receive_master(11, parent, 22));
    assert!(battle.receive_summon(&pvf, map, &owner, packet.clone(), 0)?);
    assert_eq!(battle.monsters[1].master(), Some(22));
    assert!(!battle.receive_summon(&pvf, map, &owner, packet.clone(), 0)?);
    packet.source = parent;
    packet.monsters[0].identity = [u16::MAX; 2];
    packet.monsters[0].parameters.as_mut().unwrap().lifetime = 0;
    let mut convert = packet.monsters[0].clone();
    convert.parameters.as_mut().unwrap().on_source_lost = 1;
    packet.monsters.push(convert);
    let ids = battle.summon(&pvf, map, &mut local, packet, 10)?;
    assert_ne!(ids[0], ids[1]);
    assert_eq!(ids[0][0], 0xf001);
    assert_eq!(battle.attack_owner(ids[0]), Some(11));
    battle.monsters[0].confirm_death()?;
    assert!(!battle.receive_object(11, ObjectMessage::Destroy(parent), map)?);
    assert!(!battle.receive_object(11, ObjectMessage::Destroy([0x211, 10000]), map)?);
    assert!(battle.receive_master(11, parent, 11));
    assert!(battle.receive_object(11, ObjectMessage::Destroy(parent), map)?);
    assert!(!battle.receive_object(11, ObjectMessage::Destroy(parent), map)?);
    battle.retire_summons(&mut local, &[&owner]);
    assert!(!battle.receive_object(11, ObjectMessage::Destroy(parent), map)?);
    assert!(!battle.receive_summon(&pvf, map, &owner, native_summon()?, 10)?);
    assert_eq!(battle.monsters[1].identity(), ids[0]);
    assert_eq!(battle.monsters[1].source(), Some([0x111, 11]));
    assert_eq!(battle.attack_owner(ids[0]), Some(11));
    assert!(battle.receive_master(11, ids[0], 22));
    group.members[0] = None;
    group.leader = 1;
    battle.retain_control(Some(group));
    assert_eq!(battle.monsters[1].master(), Some(22));
    assert_eq!(battle.attack_owner(ids[0]), None);
    assert_eq!(battle.monsters[2].team(), 0x65);
    assert!(battle.update(&mut local, map, 20, &[])?.is_empty());
    assert_eq!(battle.monsters[1].hp, 0);
    assert!(battle.monsters[2].hp > 0 && !battle.open());
    Ok(())
}

/// 501F15 与 7AB2DF 读取伪装开关，启用当帧尚未淡出也要从选敌候选中移除。
#[test]
fn equipment_summon_visibility() -> Result<()> {
    use crate::character::equipment_effects::buff::EquipmentBuffs;
    use crate::action::Key;
    let (pvf,room,mut battle,group)=fixture()?;
    // 两人均在追击方向的前方，保持 11 的距离优势，排除 50FE10 分配及 502080 前方加分干扰。
    let mut local=actor(&pvf,11,[620,180,0])?;
    let other=actor(&pvf,22,[780,180,0])?;
    battle.install_control(11,Some(group),0);
    battle.monsters[0].position=[500.,180.,0.];
    let mut effects=EquipmentBuffs::default();
    // 先取得近端目标，再在重选间隔内开启伪装，检查 501892 立即复查当前目标。
    for (now,expected) in [(999,None),(1000,Some(11)),(1001,Some(22)),(2000,Some(22)),(2001,Some(22)),(3001,Some(11))] {
        // 848590 在 [2,0] 时偏好低 HP，同值取后登记者。解除伪装后验证同值，再降低首席生命。
        if now == 3001 { local.runtime.hp.value -= 1; }
        if now == 1001 { effects.apply("camoflage", now, 1000); }
        effects.sync(&mut local,&pvf,now)?;
        assert_eq!(local.effects.camouflaged,(1001..2001).contains(&now));
        battle.update(&mut local,&room.collision,now,&[&other])?;
        let m = &battle.monsters[0];
        assert_eq!(m.master(), Some(11));
        assert_eq!(m.control.target,expected.map(|id| Key::Character([0x111,id])), "t={now}");
        if now == 2001 {
            assert_eq!(m.ai_condition(), Some([2, 0]));
            assert_eq!(m.control.target_time, now);
        }
    }
    let m=&mut battle.monsters[0];
    m.position=[500.,180.,0.];
    m.sight=Some(10);
    assert!(m.sees([513,180,0]));
    assert!(!m.sees([514,180,0]));
    Arc::get_mut(&mut m.data).unwrap().keep_distance=Some(500);
    assert!(m.sees([1199,180,0]) && !m.sees([1200,180,0]));
    Ok(())
}

/// 装备的 0E 令地图怪物互击。控制席与受击席分离，42 保留上次角色或初值 FFFF。
#[test]
fn equipment_summon_confuse() -> Result<()> {
    use crate::character::active_status::{ActiveStatus,ActiveStatusSource};
    use crate::attack::AttackActiveStatus;
    for prior in [None, Some(11)] {
        let (pvf, room, mut host, group) = fixture()?;
        let (_, _, mut peer, _) = fixture()?;
        let mut owner = actor(&pvf, 11, [180, 180, 0])?;
        let mut controller = actor(&pvf, 22, [800, 180, 0])?;
        let map = &room.collision;
        let source = ActiveStatusSource::character(&owner.runtime)?;
        for (b, local) in [(&mut host, 11), (&mut peer, 22)] {
            let m=&mut b.monsters[0];
            // 按洛兰哥布林的移动、混乱反向和 Attack1.ani 的实际攻击框布置目标。
            m.position=[621.,180.,0.];
            m.hp=1;
            m.control.attacker=prior;
            let mut info=m.info.clone();
            info.monster_unique_id=10001;
            let attacker=Monster::spawn(m.data.clone(), info, [500,180,0], true, 0)?;
            b.monsters.push(attacker);
            b.install_control(local,Some(group),0);
            b.monsters[0].set_master(Some(11),0);
            b.monsters[1].set_master(Some(22),0);
            assert!(!b.monsters[1].opposes(&b.monsters[0]));
        }
        let slot=AttackActiveStatus {
            status:ActiveStatus::Confuse as i32, level:1, duration:15000,
            parameters:vec![1], ..Default::default()
        };
        let status=peer.monsters[1].equipment_status(&pvf,22,slot,source,0,0)?.unwrap();
        let status=ActiveStatusPacket::decode_body(&status.message()?.body)?;
        assert!(!host.receive_monster_status(&pvf,11,&status,source,0)?);
        assert!(host.receive_monster_status(&pvf,22,&status,source,0)?);
        for b in [&host,&peer] {
            assert!(b.monsters[1].opposes(&b.monsters[0]));
            assert!(!b.monsters[1].opposes(&b.monsters[1]));
            assert!(!b.monsters[0].opposes(&b.monsters[1]));
        }
        // 501DD4 的混乱反向也消费随机数。原样本 79 在第一段即反向，间隔内不能重抽。
        let mut rng = crate::random::SeededRandom { seed: 79 };
        let m = &mut peer.monsters[1];
        let reversed = m.tracking_walk(map, [621, 180, 0], 0, || rng.next_value());
        assert_eq!(reversed, Walk::Direction([-1, 0]));
        assert_eq!(m.pending_walk(505), Some(reversed));
        m.control.heading = None;
        // 849A7B 也推进随机数。此样本 8352 毫秒在 X=574 命中 X=621 的怪物，双方仍走正式 AI。
        controller.runtime.damage.random.borrow_mut().seed=20;
        let mut time=None;
        for now in (0..12000).step_by(16) {
            controller.runtime.resources.now_ms=now;
            assert!(peer.update(&mut controller,map,now,&[&owner])?.is_empty());
            let mut out=vec![];
            peer.collect_peer([0x111,22],[0;2],now,&mut out)?;
            for msg in transfer(1,out)? {
                if relay_monster_target(&peer, &mut host, 22, &msg, &[&owner, &controller], now)? { continue; }
                let Some(obj)=ObjectMessage::decode(&msg,[0;2],[0x111,22],|id|host.motion(id))? else {continue};
                if let ObjectMessage::Hit(h)=obj {
                    assert_eq!((h.attacker,h.target),([0x211,10001],[0x211,10000]));
                    assert!(peer.monsters[1].confused());
                    assert!(!host.receive_hit(&mut owner,h.clone())?);
                    assert!(host.receive_hit(&mut controller,h.clone())?);
                    assert!(!host.receive_hit(&mut controller,h)?);
                } else {
                    host.receive_object(22,obj,map)?;
                }
            }
            if host.monsters[0].hp==0 { time=Some(now); break; }
        }
        let now=time.context("confused monster did not hit")?;
        assert_eq!(peer.monsters[0].hp,1);
        assert_eq!(host.monsters[0].killer,Some(prior.unwrap_or(u16::MAX)));
        assert_eq!(host.score.combo_counts(),[0,0]);
        let rows=host.death_contributions(10000);
        assert!(matches!(rows.as_slice(),[(0x211,10001,1..,1)]),"{rows:?}");
        assert!(host.update(&mut owner,map,now,&[&controller])?.is_empty());
        let deaths=host.update(&mut owner,map,now+250,&[&controller])?;
        assert_eq!(deaths.len(),1);
        assert_eq!(deaths[0].1,prior.unwrap_or(u16::MAX));
        assert!(host.update(&mut owner,map,now+266,&[&controller])?.is_empty());
    }
    Ok(())
}

/// 角色 11 召唤，22 控制，11 控制地图目标。使用 MOB 自身 ANI、ATK 和 AI 产生 13。
#[test]
fn summon_party_kill() -> Result<()> {
    summon_kill(1, 540)
}

/// 投石哥布林从 PTL 创建 OBJ 30001。命中来源必须是 15 的实例，归属仍为原召唤角色。
#[test]
fn summon_projectile_kill() -> Result<()> {
    summon_kill(2, 660)
}

/// 61729 只由脚本选招，不指定攻击状态。飞行命中必须由席位 22 发出，死亡归 11。
#[test]
fn equipment_summon_act_kill() -> Result<()> {
    summon_kill(61729, 750)
}

/// 近身与投掷使用同一双端驱动、NUDP、受击判定与地图死亡队列。
fn summon_kill(index: u16, target_x: i32) -> Result<()> {
    let (pvf, room, mut host, group) = fixture()?;
    let (_, _, mut peer, _) = fixture()?;
    let mut owner = actor(&pvf, 11, [180, 180, 0])?;
    let mut controller = actor(&pvf, 22, [500, 180, 0])?;
    let map = &room.collision;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut packet = native_summon()?;
    packet.monsters[0].parameters.as_mut().unwrap().lifetime = 0;
    packet.monsters[0].index = index;
    packet.monsters[0].action = 0;
    let id = host.summon(&pvf, map, &mut owner, packet.clone(), 0)?[0];

    for b in [&mut host, &mut peer] {
        b.monsters[0].position = [target_x as f32, 180., 0.];
        b.monsters[0].hp = 1;
    }
    host.distribute(&owner, &[&controller], 0);
    assert_eq!(host.monsters[1].master(), Some(22));
    let mut outgoing = vec![];
    host.collect_peer([0x111, 11], [0; 2], 0, &mut outgoing)?;
    for msg in transfer(0, outgoing)? {
        if msg.opcode == SUMMON_MONSTER {
            assert!(peer.receive_summon(
                &pvf,
                map,
                &owner,
                SummonPacket::decode_body(&msg.body)?,
                0
            )?);
        } else {
            let obj = ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                .unwrap();
            assert!(peer.receive_object(11, obj, map)?);
        }
    }
    assert_eq!(peer.monsters[1].master(), Some(22));
    for b in [&host, &peer] {
        assert_eq!(b.monsters[1].control.target_time, -1000);
        assert_eq!(b.monsters[0].control.target_time, 0);
    }
    let mut hit = None;
    let mut shot = None;
    if matches!(index, 2 | 61729) {
        for b in [&mut host, &mut peer] {
            for (kind, value, percent) in [(4, 70., false), (31, 90., false), (6, 12., true)] {
                b.monsters[1].aura_changes.push(crate::global::status::CreateChangeStatus(
                    kind,
                    percent,
                    value,
                ));
            }
        }
    }
    for now in (0..10000).step_by(16) {
        // 实际收包读取发送角色执行器的当前帧时钟，隔离测试也要推进该时钟。
        controller.runtime.resources.now_ms = now;
        assert!(
            peer.update(&mut controller, map, now, &[&owner])?
                .is_empty()
        );
        let mut out = Vec::new();
        peer.collect_peer([0x111, 22], [0; 2], now, &mut out)?;
        for msg in transfer(1, out)? {
            if relay_monster_target(&peer, &mut host, 22, &msg, &[&owner, &controller], now)? { continue; }
            if msg.opcode == MONSTER_AI_CONDITION {
                let rows = MonsterAICondition::decode_body(&msg.body)?;
                assert!(host.receive_monster_ai_condition(22, &rows));
                continue;
            }
            if index == 61729 && msg.opcode == CREATE_PASSIVE_OBJECT {
                let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                assert_eq!((p.index, p.owner), (8484, id));
                assert!(host.receive_summon_creation(22, id, p.identity, &msg, now)?);
                shot = Some(p.identity);
                continue;
            }
            if msg.opcode == DO_BEHAVIOR {
                assert!(host.receive_monster_behavior(22, &BehaviorPacket::decode_body(&msg.body)?, now)?);
                continue;
            }
            let obj = ObjectMessage::decode(&msg, [0; 2], [0x111, 22], |id| host.motion(id))?
                .with_context(|| format!("缺少消息处理 {:x} at {now}",msg.opcode))?;
            if let ObjectMessage::Hit(h) = obj {
                assert_eq!(h.attacker, shot.unwrap_or(id));
                assert_eq!(h.target, [0x211, 10000]);
                if let Some(shot) = shot {
                    for b in [&mut host, &mut peer] {
                        let m = &mut b.monsters[1];
                        m.aura_changes.clear();
                        let obj = m.objects.instances.iter().find(|o| o.peer_id == Some(shot)).unwrap();
                        let mut current = m.attack_values();
                        current.critical_hit = [7., 9.];
                        let saved = current.monster_projectile(obj);
                        assert_eq!(saved.weapon_attack, [current.weapon_attack[0] + 70., current.weapon_attack[1] + 90.]);
                        assert_eq!(saved.attack_bonus_percent[0], current.attack_bonus_percent[0] + 12.);
                        assert_eq!(saved.critical_hit, current.critical_hit);
                        assert_eq!((saved.object_flags, saved.attribute_source_flags), (0x21, MONSTER));
                    }
                }
                assert!(!host.receive_hit(&mut owner, h.clone())?);
                assert!(host.receive_hit(&mut controller, h.clone())?);
                assert!(!host.receive_hit(&mut controller, h.clone())?);
                hit = Some(now);
            } else {
                if let ObjectMessage::Create(p) = &obj {
                    assert_eq!((p.index, p.owner), (30001, id));
                    assert_eq!(peer.monsters[1].animation.frame, Some(3));
                    shot = Some(p.identity);
                }
                if !matches!(obj, ObjectMessage::Destroy(_)) {
                    assert!(host.receive_object(22, obj, map)?);
                } else {
                    host.receive_object(22, obj, map)?;
                }
            }
        }
        if now == 0 {
            // 504B68 令 0 队在首拍就选敌。16 和 06 已抵达，两端应持有同一个 20h 目标。
            for b in [&host, &peer] {
                assert_eq!(b.monsters[1].control.target, Some(crate::action::Key::Monster([0x211, 10000])));
                assert_eq!(b.monsters[1].control.target_time, 0);
            }
        }
        if hit.is_some() {
            break;
        }
    }
    assert_eq!(shot.is_some(), matches!(index, 2 | 61729), "state={:?} pos={:?}", peer.monsters[1].state, peer.monsters[1].position());
    // 怪物本体及投射物均只计到召唤者。重投和实际控制者不得另外累加。
    assert_eq!(host.score.combo_counts(), [1, 0]);
    assert_eq!(peer.score.combo_counts(), [0, 0]);
    let now = hit.context("MOB AI produced no contact")?;
    assert_eq!(peer.monsters[0].hp, 1);
    assert_eq!(host.monsters[0].hp, 0);
    assert_eq!(host.monsters[0].master(), Some(11));
    // 50E979 到期前不能报告。原 50F605 生成的时长上限为 250 毫秒。
    assert!(
        host.update(&mut owner, map, now, &[&controller])?
            .is_empty()
    );
    let now = now + 250;
    let deaths = host.update(&mut owner, map, now, &[&controller])?;
    assert_eq!(deaths.len(), 1);
    assert_eq!((deaths[0].0.monster_unique_id, deaths[0].1), (10000, 11));
    assert!(
        host.update(&mut owner, map, now + 16, &[&controller])?
            .is_empty()
    );
    assert!(!host.open());
    host.monsters[0].confirm_death()?;
    assert!(host.open());
    Ok(())
}

/// 召唤物的零 HP 和 17 同一帧抵达，保留死亡时钟至首次到期。直接注销的活体立即清理。
#[test]
fn summon_death_and_destroy() -> Result<()> {
    for killed in [true, false] {
        let (pvf, room, mut battle, group) = fixture()?;
        let map = &room.collision;
        battle.install_control(22, Some(group), 0);
        let owner = actor(&pvf, 11, [500, 180, 0])?;
        let mut player = actor(&pvf, 22, [180, 60, 0])?;
        let packet = native_summon()?;
        let identity = packet.monsters[0].identity;
        assert!(battle.receive_summon(&pvf, map, &owner, packet, 0)?);
        assert!(battle.receive_master(11, identity, 11));
        let has_effect = battle.monsters[1].data.die_effect.is_some();
        if killed {
            let hp = ObjectMessage::Hp(HpPacket {
                identity,
                requested: 0,
                decrease: battle.monsters[1].hp,
            });
            assert!(battle.receive_object(11, hp, map)?);
        }
        assert!(battle.receive_object(11, ObjectMessage::Destroy(identity), map)?);
        assert!(!battle.receive_object(11, ObjectMessage::Destroy(identity), map)?);
        for now in [32, 250, 500] {
            assert!(battle.update(&mut player, map, now, &[&owner])?.is_empty());
            assert_eq!(
                battle.death_effects.len(),
                usize::from(killed && has_effect && now == 250)
            );
            assert_eq!(battle.monsters.len(), 1 + usize::from(killed && now < 500));
        }
    }
    Ok(())
}
