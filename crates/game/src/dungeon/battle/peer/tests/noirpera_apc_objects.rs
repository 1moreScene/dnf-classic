//! 火焰魔女原KEY物件通过真实APC创建、ACT、粒子、末动作和对等收发推进。
use super::*;
use crate::ai_character::{Controller,Scripts};
use crate::character::equipment::EquipmentRules;
use crate::dungeon::battle::apc::Apc;
use dnf_pvf::equipment::Catalog;
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT,DO_BEHAVIOR,DESTROY_OBJECT,SUMMON_MONSTER,
    PassiveObjectPacket,ParticleMovement,StationaryObjectPacket,BehaviorPacket,SummonPacket,PassiveObjectHeader};

/// 原AIC负责技能、装备和限制，测试仅指定场景与席位，不复制职业配置。
fn fixture()->Result<(Archive,Room,Battle,Battle,PlayerCharacter,PlayerCharacter)> {
    apc_fixture(15608, "aicharacter/_weresist/magician/firewitch/body.aic")
}

/// 在同一个双席房间测试原档的不同职业创建者与接收端。
fn apc_fixture(id:u16,path:&str)->Result<(Archive,Room,Battle,Battle,PlayerCharacter,PlayerCharacter)> {
    let (pvf,room,mut host,party)=placement_fixture(7106,0,60)?;
    let maps=MapCatalog::load(&pvf)?;
    let mut peer=Battle::load(&pvf,&maps,&room,false,0)?;
    let catalog=Catalog::load_runtime(&pvf)?;let rules=EquipmentRules::load(&pvf)?;
    let values=dnf_pvf::monster::ai::OperatingValues::load(&pvf)?;
    let scripts=Arc::new(Scripts::load(&pvf,&values,path,0)?);
    for battle in [&mut host,&mut peer] {
        battle.monsters.clear();battle.apcs.clear();
        battle.apcs.push(Apc::from_scripts(&pvf,&catalog,&rules,scripts.clone(),MapMonster {
            prefix:0,list_index:0,monster_unique_id:10000,monster_index:id,monster_level:55,
            monster_type:5,is_box_monster:0,box_index:0},[321,230,0],100,0)?);
        battle.apcs[0].ai=Controller::new(scripts.clone(),0);
    }
    host.install_control(11,Some(party.clone()),0);peer.install_control(22,Some(party),0);
    let player=actor(&pvf,11,[521,130,0])?;let other=actor(&pvf,22,[900,330,0])?;
    Ok((pvf,room,host,peer,player,other))
}

/// 原消息在当前批顺序交付，末动作行为和子创建都回到实际APC对象域。
fn deliver(pvf:&Archive,room:&Room,peer:&mut Battle,local:&PlayerCharacter,messages:Vec<dnf_protocol::nudp::PeerMessage>,now:i32)->Result<()> {
    for message in messages {
        match message.opcode {
            CREATE_PASSIVE_OBJECT=> {
                let header=PassiveObjectHeader::decode(&message.body)?;
                if header.moving {
                    let packet=PassiveObjectPacket::<ParticleMovement>::decode_particle(&message.body)?;
                    assert!(!peer.receive_apc_object(pvf,22,now,Some(&packet),None)?);
                    assert!(peer.receive_apc_object(pvf,11,now,Some(&packet),None)?,"root moving {}",packet.index);
                    assert!(!peer.receive_apc_object(pvf,11,now,Some(&packet),None)?);
                }else {
                    let packet=StationaryObjectPacket::<0>::decode_body(&message.body)?;
                    let accepted=if peer.apcs.iter().any(|a|Some(a.identity())==packet.owner) {
                        peer.receive_apc_object(pvf,11,now,None,Some(&packet))?
                    }else {
                        assert_eq!(peer.receive_apc_child(pvf,22,&packet,now)?,Some(false));
                        let accepted=peer.receive_apc_child(pvf,11,&packet,now).with_context(||format!("APC child {packet:?} t{now}"))?.unwrap_or(false);
                        assert_eq!(peer.receive_apc_child(pvf,11,&packet,now)?,Some(false));
                        accepted
                    };
                    assert!(accepted,"child {} owner{:?}",packet.index,packet.owner);
                }
            }
            DO_BEHAVIOR=> {
                let packet=BehaviorPacket::decode_body(&message.body)?;
                let active=peer.apcs.iter().any(|a|a.player.objects.instances.iter().any(|o|!o.dead && o.local_identity()==packet.source)
                    || a.player.objects.removed_action(packet.source).is_some());
                let result=peer.receive_apc_behavior(11,&packet,now)?;
                assert_eq!(result,active.then_some(true).or_else(||peer.apcs.iter().any(|a|a.owns(packet.source)).then_some(false)),"{packet:?}");
            }
            DESTROY_OBJECT=> {
                let message=ObjectMessage::decode(&message,[0;2],[0x111,11],|id|peer.motion(id))?.context("missing destroy packet")?;
                let id=message.identity();
                let active=peer.apcs.iter().flat_map(|a|&a.player.objects.instances).any(|o|!o.dead && o.local_identity()==id);
                assert_eq!(peer.receive_object(11,message,&room.collision)?,active,"destroy{id:?} t{now}");
            }
            SUMMON_MONSTER=> {
                let packet=SummonPacket::decode_body(&message.body)?;
                assert_eq!(peer.receive_apc_summon(pvf,&room.collision,local,&packet,now)?,Some(true));
                assert_eq!(peer.receive_apc_summon(pvf,&room.collision,local,&packet,now)?,Some(false));
            }
            _=>{}
        }
    }
    Ok(())
}

/// 四类原创建各自走到结束；追踪使用APC当前目标，陨石落地换帧，末动作601经原16仅交付一次。
#[test]
fn noirpera_apc_firewitch_objects()->Result<()> {
    use crate::action::{Command,Key};
    for index in [8090,8089,8094,40002] {for early in [false,true] {
        let (pvf,room,mut host,mut peer,mut player,other)=fixture()?;
        host.update(&mut player,&room.collision,1,&[&other])?;
        let mut remote=actor(&pvf,22,[900,330,0])?;
        peer.update(&mut remote,&room.collision,1,&[&player])?;
        let candidate=host.apcs[0].candidate()?;
        assert!(matches!(candidate.ai_target,Some(Key::Character(_))));
        let spawn=host.apcs[0].ai.scripts.creations().find(|s|s.index==index).unwrap().clone();
        host.apcs[0].ai.creations.clear();host.apcs[0].ai.creations.push(spawn);
        host.create_apc_objects(&pvf,&room.collision,&mut player,&[&other],1)?;
        let mut messages=Vec::new();host.collect_peer([0x111,11],[0;2],1,&mut messages)?;
        deliver(&pvf,&room,&mut peer,&player,messages,1)?;
        assert_eq!(host.apcs[0].player.objects.instances.len(),peer.apcs[0].player.objects.instances.len());
        let mut turned=false;let mut landed=false;let mut flash=false;let mut reset_frames=Vec::new();
        let mut explosion=false;let mut hit=false;
        for now in (11..2001).step_by(10) {
            host.apcs[0].player.update(now,&Default::default(),None)?;
            if !early {peer.apcs[0].player.update(now,&Default::default(),None)?;}
            if index==8090 && !hit && let Some(object)=host.apcs[0].player.objects.instances.iter_mut().find(|o|o.definition.index==8090) {
                turned|=object.motion.velocity[1].abs()>0.;
                object.complete_hit(false,false)?;hit=true;
            }
            for object in &host.apcs[0].player.objects.instances {
                if object.definition.index==8089 {landed|=object.position()[2]<=40;}
                if object.definition.index==8094 && object.history.objects.is_empty() {
                    if let Some(frame)=object.animation.as_ref().and_then(|a|a.frame) {
                        if reset_frames.last()!=Some(&frame) {reset_frames.push(frame);}
                    }
                }
                explosion|=matches!(object.definition.index,40002|8236);
            }
            flash|=host.apcs[0].player.objects.outputs.iter().any(|(_,_,_,c)|matches!(c,Command::Flash(_)));
            flash|=!host.apcs[0].player.effects.flashes.is_empty();
            host.apcs[0].player.advance_particles(&pvf)?;
            if index==8094 {
                for object in &mut host.apcs[0].player.objects.instances {if object.definition.index==8094 {object.history.objects.insert(12345);}}
            }
            peer.apcs[0].player.advance_particles(&pvf)?;
            host.create_apc_objects(&pvf,&room.collision,&mut player,&[&other],now)?;
            let mut messages=Vec::new();host.collect_peer([0x111,11],[0;2],now,&mut messages)?;
            deliver(&pvf,&room,&mut peer,&player,messages,now)?;
            if early {peer.apcs[0].player.update(now,&Default::default(),None)?;}
        }
        match index {
            8090=> {assert!(turned);assert!(explosion);assert_eq!(host.monsters.iter().filter(|m|m.info.monster_index==601).count(),1);assert_eq!(peer.monsters.iter().filter(|m|m.info.monster_index==601).count(),1);
                for battle in [&host,&peer] {let ador=battle.monsters.iter().find(|m|m.info.monster_index==601).unwrap();
                    assert!(ador.layers().iter().any(|a|a.to_lowercase().contains("magefireglow")));}
            }
            8089=> {assert!(landed);assert!(flash);assert!(explosion);}
            8094=>assert!([5,7,9,11,13,15,17].iter().all(|frame|reset_frames.contains(frame)),"reset frames{reset_frames:?}"),
            40002=>assert!(explosion),
            _=>unreachable!(),
        }
    }}
    Ok(())
}

/// 普通法师沿完整Casting、48012预警、三轴PTL落地及带WORD子15运行，独立于APC禁止表。
#[test]
fn noirpera_public_halloween_source_children()->Result<()> {
    use crate::character::{StateRequest,state::CharacterState,movement::MovementDirection};
    use dnf_protocol::peer::{WarningChild,DestroyObjectPacket};
    for right in [false,true] {for fraction in [0,500,1000] {
        let (pvf,_,_,_)=placement_fixture(7106,0,60)?;
        let mut host=PlayerCharacter::load_job(&pvf,3,[321.,230.,0.],0,0,60,1)?;
        let mut peer=PlayerCharacter::load_job(&pvf,3,[321.,230.,0.],0,0,60,1)?;
        for p in [&mut host,&mut peer] {p.runtime.network_identity=Some([0x111,7]);p.install_skills(&pvf,&[[27,16]])?;
            p.runtime.resources.facing=if right {MovementDirection::Right}else{MovementDirection::Left};}
        peer.runtime.controlling=false;peer.objects.remote=true;
        host.receive_state(&StateRequest{state:CharacterState::Casting,arguments:vec![0,0,27,0,800,1,4,4,1000,1000,-1,1000],priority:1,sent:true})?;
        host.receive_state(&StateRequest{state:CharacterState::Casting,arguments:vec![1,fraction],priority:1,sent:true})?;
        let mut initial=vec![];host.objects.publish_creations(0,&mut initial)?;assert_eq!(initial.len(),1);
        assert!(peer.receive_mage_warning(StationaryObjectPacket::<129>::decode_body(&initial[0].body)?,0,0)?);
        let mut moving=None;let mut sub=None;let mut sequence=vec![];let mut particles=crate::particle_scene::ParticleScene::default();
        for now in (1..3502).step_by(10) {
            for p in [&mut host,&mut peer] {p.update(now,&Default::default(),None)?;}
            host.objects.publish_creations(0,&mut vec![])?;
            let mut messages=host.objects.take_messages();host.objects.publish_removals(&mut messages)?;
            for message in messages {
                if message.opcode==CREATE_PASSIVE_OBJECT {
                    if let Ok(packet)=WarningChild::decode(&message.body) {
                        if let WarningChild::Moving(p)=&packet {assert_eq!(p.index,23013);moving=Some(p.identity);}
                        assert!(peer.receive_source_warning_child(&packet,now)?);
                    }else {
                        let packet=StationaryObjectPacket::<2>::decode_body(&message.body)?;
                        assert_eq!(packet.index,23014);assert_eq!(packet.data,(fraction as u16).to_le_bytes());
                        assert_eq!(packet.owner,moving);assert_eq!(packet.position[2],0);
                        assert_eq!(peer.receive_source_child(&packet,1,now)?,Some(false));
                        assert_eq!(peer.receive_source_child(&packet,0,now)?,Some(true));
                        assert_eq!(peer.receive_source_child(&packet,0,now)?,Some(false));
                        sub=Some(packet.identity);sequence.push((CREATE_PASSIVE_OBJECT,packet.identity));
                        let local=host.objects.instances.iter().find(|o|o.network_identity()==sub).unwrap();
                        let remote=peer.objects.instances.iter().find(|o|o.network_identity()==sub).unwrap();
                        assert_eq!(serde_json::to_value(&local.attack)?,serde_json::to_value(&remote.attack)?);
                        assert_eq!(local.motion_emitters.len(),3);assert_eq!(remote.motion_emitters.len(),3);
                    }
                }else if message.opcode==DESTROY_OBJECT {
                    let packet=DestroyObjectPacket::decode_body(&message.body)?;sequence.push((DESTROY_OBJECT,packet.0));
                    let _=peer.objects.receive_destroy(packet.0)?;
                }
            }
            particles.advance(&pvf,&mut host.objects,now)?;
        }
        let moving=moving.context("no Halloween moving child")?;let sub=sub.context("no Halloween ground child")?;
        let create=sequence.iter().position(|p|*p==(CREATE_PASSIVE_OBJECT,sub)).unwrap();
        let destroy=sequence.iter().position(|p|*p==(DESTROY_OBJECT,moving)).context("no parent destroy")?;
        assert!(create<destroy,"native order {sequence:?}");
        for p in [&host,&peer] {assert!(p.objects.instances.is_empty(),"unfinished Halloween {:?}",p.objects.instances.iter().map(|o|(o.definition.index,o.dead,o.animation.as_ref().map(|a|(a.frame,a.finished,a.clip.looping,a.clip.frames.iter().map(|f|f.delay_ms).sum::<i32>())))).collect::<Vec<_>>());}
        // 原PTL的random range还会修改已经生成粒子的寿命；OBJ结束不代表尾粒同步清空。
        let end=particles.particles.iter().map(|p| {
            let life=p.document.life.unwrap_or_default();assert!(life>0);
            p.motion.spawn.at+life.wrapping_mul(1000+p.document.random_range*10)/1000+1
        }).max().unwrap_or(3501).max(3501);
        particles.advance(&pvf,&mut host.objects,end)?;
        assert!(particles.particles.is_empty(),"Halloween tail exceeded original PTL life/random range");
    }}
    Ok(())
}

/// 真实15608快捷栏发动15/27/43仍消费技能MP；仅48012预警允许，原APC禁止的本体及其后继不发布。
#[test]
fn noirpera_apc_mage_creation_limits()->Result<()> {
    use crate::character::{movement::MovementDirection,player_skill_environment::PlayerSkillOutput};
    use dnf_protocol::peer::DestroyObjectPacket;
    for right in [false,true] {for (slot,selected) in [(0,15),(1,27),(2,43)] {
        let (pvf,room,mut host,mut peer,mut local,other)=fixture()?;
        let mut keys=crate::input::BindingInputContext::default();let mut used=false;let mut warnings=0;
        let a=&mut host.apcs[0].player;a.runtime.damage.clock=||0;
        a.runtime.resources.facing=if right {MovementDirection::Right}else{MovementDirection::Left};
        a.update(0,&Default::default(),None)?;let mana=a.usage.mp.value;let shortcut=a.skill_environment.bindings.shortcuts[slot];
        for now in (1..3502).step_by(10) {
            let a=&mut host.apcs[0].player;keys.primary.set_key(shortcut,now<801);
            let held=a.skill_environment.bindings.sample(&mut keys,&mut a.runtime,true);
            a.update(now,&held,None)?;
            for output in &a.skill_environment.outputs {
                if let PlayerSkillOutput::Used(n)=output {assert_eq!(n.skill,selected);used=true;}
            }
            a.apply_local_notifications()?;
            if used {assert!(a.usage.mp.value<mana);}
            peer.apcs[0].player.update(now,&Default::default(),None)?;
            host.create_apc_objects(&pvf,&room.collision,&mut local,&[&other],now)?;
            let mut messages=vec![];host.collect_peer([0x111,11],[0;2],now,&mut messages)?;
            for message in messages {
                if message.opcode==CREATE_PASSIVE_OBJECT {
                    let p=StationaryObjectPacket::<129>::decode_body(&message.body)?;
                    assert_eq!(selected,27);assert_eq!(p.index,48012);warnings+=1;
                    assert!(peer.receive_apc_mage_warning(11,p,now)?);
                }else if message.opcode==DESTROY_OBJECT {
                    let p=DestroyObjectPacket::decode_body(&message.body)?;
                    let decoded=ObjectMessage::decode(&message,[0;2],[0x111,11],|id|peer.motion(id))?.unwrap();
                    let _=peer.receive_object(11,decoded,&room.collision)?;assert!(p.0[1]!=u16::MAX);
                }
            }
            for b in [&host,&peer] {assert!(!b.apcs[0].player.objects.instances.iter().any(|o|matches!(o.definition.index,23008|23013|23014|23017)));}
        }
        assert!(used,"shortcut did not consume skill {selected}");assert_eq!(warnings,usize::from(selected==27));
        for b in [&host,&peer] {assert!(b.apcs[0].player.objects.instances.is_empty());}
    }}
    Ok(())
}

/// 正式Game库存为普通法师100提供Noire地图怪物的完整身份，不依赖Client或APC代建候选。
#[test]
fn noirpera_enhanced_player_target_registry()->Result<()> {
    use crate::input::BindingInputContext;
    use dnf_protocol::peer::{SET_STATE,SetStatePacket};
    for (map,eligible) in [(7106,false),(7101,true)] {
    let (pvf,_,mut battle,_)=placement_fixture(map,0,60)?;
    let target=battle.monsters.iter_mut().find(|m|m.hp>0 && !m.acknowledged).context("missing Noire target")?;
    target.animation.advance(0)?;let id=target.identity();let position=target.position();
    battle.monsters.retain(|m|m.identity()==id);battle.apcs.clear();
    let mut source=PlayerCharacter::load_job(&pvf,3,[(position[0]-180) as f32,position[1] as f32,0.],0,0,60,4)?;
    source.runtime.network_identity=Some([0x111,11]);source.install_skills(&pvf,&[[100,11],[86,8]])?;
    source.runtime.skill_input.entries[0]=Some(100);source.runtime.damage.clock=||0;
    source.update(0,&Default::default(),None)?;let mut selected=None;let mut found=false;
    for now in (1..1502).step_by(10) {
        battle.install_native_targets(&mut source,&[])?;
        let held=if now==1 {
            let mut keys=BindingInputContext::default();keys.primary.set_key(source.skill_environment.bindings.shortcuts[0],true);
            source.skill_environment.bindings.sample(&mut keys,&mut source.runtime,true)
        }else{Default::default()};
        source.update(now,&held,None)?;source.apply_local_notifications()?;
        source.objects.publish_creations(0,&mut vec![])?;
        for message in source.objects.take_messages().into_iter().filter(|m|m.opcode==SET_STATE) {
            let p=SetStatePacket::decode_body(&message.body)?;
            if p.state==3 {assert_eq!(p.arguments.len(),if eligible{4}else{3},"Noire map{map} initial frame eligibility");selected=p.arguments.get(3).copied();found=true;}
        }
        if found{break;}
    }
    assert!(found);assert_eq!(selected,eligible.then_some(((u32::from(id[0])<<16)|u32::from(id[1])) as i32));
    }
    Ok(())
}

/// 15604 实际登记的是 A 键的技能 82。05h 驱动副本，15h 开门，16h 交付，17h 只删除门。
#[test]
fn apc_summon_monster_status_rate() -> Result<()> {
    use crate::character::equipment_effects::summon::Summons;
    use dnf_protocol::peer::{SummonActorPacket, SummonCircleData};
    let (pvf, room, mut host, mut peer, mut player, other) =
        apc_fixture(15604, "aicharacter/_weresist/magician/kasyas/body.aic")?;
    let mut remote = actor(&pvf, 22, [900, 330, 0])?;
    let mut local_table = Summons::default();
    let mut remote_table = Summons::default();
    let mut opened = None;
    let controller = [0x111, 11];
    let caster = host.apcs[0].identity();
    host.apcs[0].ai.select(0, 1).context("missing kasyas A key")?;
    for now in (1..4000).step_by(20) {
        host.refresh_apc_summons(&local_table);
        host.update(&mut player, &room.collision, now, &[&other])?;
        host.deliver_apc_skill_circles(&pvf, &mut local_table, now, std::iter::empty())?;
        let mut messages = Vec::new();
        host.collect_peer(controller, [0; 2], now, &mut messages)?;
        for msg in messages {
            if let Some(p) = ObjectMessage::decode(&msg, [0; 2], controller, |id| peer.motion(id))?
                && p.identity() == caster {
                assert!(peer.receive_object(11, p, &room.collision)?);
            }
        }
        peer.update(&mut remote, &room.collision, now, &[&player])?;
        if let Some(first) = local_table.publish(&mut player.objects, &[controller, caster], now)?.first() {
            let (p, data) = SummonCircleData::decode(&first.body)?;
            assert_eq!(p.owner, Some(caster));
            assert_eq!(data.index, 60024);
            assert_eq!(data.team, 100);
            assert!(!peer.receive_apc_skill_circle(&pvf, 22, &mut remote_table, &p, data, now)?);
            assert!(peer.receive_apc_skill_circle(&pvf, 11, &mut remote_table, &p, data, now)?);
            assert!(!peer.receive_apc_skill_circle(&pvf, 11, &mut remote_table, &p, data, now)?);
            opened = Some((now, p.identity));
            break;
        }
    }
    let (start, gate) = opened.context("KEY did not create Casillas door")?;
    assert!(!remote_table.remove_circle(controller, gate));
    host.refresh_apc_summons(&local_table);
    assert_eq!(host.apcs[0].player.skill_environment.summon_counts[&60024], 1);
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let mut delivered = None;
    for now in (start+20..start+4000).step_by(20) {
        local_table.advance(now, &[controller])?;
        remote_table.advance(now, &[controller])?;
        host.apcs[0].player.refresh_skill_delivery(&mut local_table)?;
        for msg in local_table.publish(&mut player.objects, &[controller, caster], now)? {
            if msg.opcode == DESTROY_OBJECT {
                let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                assert_eq!(id, gate);
                let monster = delivered.context("door removed before Casillas arrived")?;
                assert!(!remote_table.remove_circle(caster, gate));
                assert!(remote_table.remove_circle(controller, gate));
                assert!(!remote_table.remove_circle(controller, gate));
                for table in [&local_table, &remote_table] {
                    assert!(!table.occupied(gate));
                    assert!(table.occupied(monster));
                }
                assert_eq!(host.monsters[0].identity(), monster);
                assert_eq!(peer.monsters[0].identity(), monster);
                return Ok(());
            }
            assert_eq!(msg.opcode, SUMMON_MONSTER);
            let packet = SummonActorPacket::decode(msg.opcode, &msg.body)?;
            assert!(delivered.replace(packet.identity).is_none());
            assert_eq!(packet.source, caster);
            peer.apcs[0].player.refresh_skill_delivery(&mut remote_table)?;
            assert!(remote_table.receive_creation(&pvf, controller, packet, now)?);
            assert!(!remote_table.receive_creation(&pvf, controller, packet, now)?);
            for (battle, table, local) in [
                (&mut host, &mut local_table, &mut player), (&mut peer, &mut remote_table, &mut remote)
            ] {
                battle.install_equipment_summons(&pvf, &room.collision, &room, &catalog, &rules,
                    table, &[], local, now)?;
                let m = battle.monsters.first().context("missing Casillas")?;
                assert_eq!(m.info.monster_index, 60024);
                assert_eq!(m.source(), Some(caster));
                assert_eq!(m.data.attacker.final_damage_multiplier, 0.12);
                assert_eq!(m.max_hp(), 20 * m.data.hp_attribute.base);
                assert_eq!(m.hp, m.max_hp());
            }
            assert_eq!(host.monsters[0].hp, peer.monsters[0].hp);
        }
    }
    anyhow::bail!("missing Casillas delivery or gate removal, monster={delivered:?}")
}
