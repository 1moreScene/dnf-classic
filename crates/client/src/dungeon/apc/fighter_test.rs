//! 原 AIC 保罗经公共构造、按键仲裁、角色命中消费者及最终 Canvas 的回放。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_game::{
    ai_character::Scripts,
    character::{movement::MovementDirection, state::CharacterState},
    dungeon::battle::Apc,
};
use std::sync::Arc;

/// 复用生产构造器读取保罗的原装备、实际技能和 AI 参数，不在夹具重复拼装职业数据。
fn paul(assets: &mut Assets, position: [i32; 3], right: bool) -> Result<Apc> {
    fighter_apc(
        assets,
        "aicharacter/_weresist/fighter/paul/body.aic",
        5606,
        position,
        right,
    )
}

/// 从指定原AIC复用生产构造，实例号只属于测试房间；技能、装备与AI修正均来自原声明。
fn fighter_apc(
    assets: &mut Assets,
    path: &str,
    index: u16,
    position: [i32; 3],
    right: bool,
) -> Result<Apc> {
    let pvf = &assets.pvf;
    let values = dnf_pvf::monster::ai::OperatingValues::load(pvf)?;
    let scripts = Arc::new(Scripts::load(pvf, &values, path, 0)?);
    let info = dnf_protocol::dungeon::MapMonster {
        prefix: 0,
        list_index: 0,
        monster_unique_id: 30000,
        monster_index: index,
        monster_level: scripts.character.profile.identity.level,
        monster_type: 5,
        is_box_monster: 0,
        box_index: 0,
    };
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(pvf)?;
    let rules = dnf_game::character::equipment::EquipmentRules::load(pvf)?;
    let mut actor = Apc::from_scripts(pvf, &catalog, &rules, scripts, info, position, 100, 0)?;
    actor.player.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    Ok(actor)
}

/// 只撤下该 APC 的公共霸体绘制与粒子作同帧差分，主体、装备和地图保持同一场景状态。
fn armor_canvas(room:&mut DungeonScene,assets:&mut Assets,font:&mut Font,local:&ActiveCharacter,
    out:&std::path::Path,right:bool,stuck:bool,phase:&str)->Result<usize> {
    let mut full=Canvas::mobile()?;
    room.scene(assets,font,local)?.render(assets,font,&mut full)?;
    let source=&mut room.combat.battle.apcs[0].player;
    let armor=source.effects.body.armor.take();let light=source.effects.body.light.take();
    let particles=std::mem::take(&mut source.particles);
    let mut base=Canvas::mobile()?;
    room.scene(assets,font,local)?.render(assets,font,&mut base)?;
    let source=&mut room.combat.battle.apcs[0].player;
    source.effects.body.armor=armor;source.effects.body.light=light;source.particles=particles;
    let pixels=full.pixels.iter().zip(&base.pixels).filter(|(a,b)|a!=b).count();
    let file=out.join(format!("armor-{}-{}-{phase}.png",if right{"right"}else{"left"},if stuck{"stuck"}else{"hit"}));
    if file.exists(){std::fs::remove_file(&file)?;}full.save(&file)?;
    Ok(pixels)
}

/// 原帕特劳快捷键二通过19/05安装霸体，真实普通攻击框经13/14验证反馈，左右正式资源绘制到解除。
#[test]
fn noirpera_fighter_super_armor_actual_peer_canvas()->Result<()> {
    use dnf_protocol::{party::Party,peer::{HIT,HP_DAMAGE,SET_STATE,USE_SKILL}};
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let out=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/noirpera/render/fighter");
    std::fs::create_dir_all(&out)?;
    let mut assets=Assets::open(&root)?;let mut rows=Vec::new();
    for right in [false,true] {for stuck in [false,true] {
        let (mut host,mut owner)=equipment::tests::party_room(&mut assets,9,0)?;
        let (mut peer,mut other)=equipment::tests::party_room(&mut assets,10,0)?;
        assets.mount("dungeon-noirpera-apc-resources.json")?;
        let party=Party{id:1,title:0,capacity:2,members:[Some(9),Some(10),None,None],leader:0};
        let point=host.world.ground_position([300,340]);
        for (scene,local) in [(&mut host,9),(&mut peer,10)] {
            scene.combat.battle.monsters.clear();
            scene.combat.battle.apcs.push(fighter_apc(&mut assets,"aicharacter/_weresist/fighter/patlabor/body.aic",5609,
                [point[0],point[1],0],right)?);
            scene.combat.battle.install_control(local,Some(party),0);
            scene.combat.battle.apcs[0].player.update(0,&Default::default(),None)?;
            scene.outgoing.clear();
        }
        // party_room 返回新装备角色；正式入场还会安装该角色的 ActorView 和装备碰撞层。
        let visual=peer.others[0].view.character.clone();
        host.view=crate::actor_view::ActorView::prepare(&mut assets,&mut owner.player,visual)?;
        let base=host.combat.battle.apcs[0].player.runtime.attributes.clone();
        let mut now=1;let mut received=Vec::new();
        loop {
            owner.player.runtime.resources.now_ms=now;other.player.runtime.resources.now_ms=now;
            let source=&mut host.combat.battle.apcs[0].player;
            let held=if now==1 {
                assert_eq!(source.runtime.skill_input.entries[2],Some(20));
                let mut keys=dnf_game::input::BindingInputContext::default();
                keys.primary.set_key(source.skill_environment.bindings.shortcuts[2],true);
                source.skill_environment.bindings.sample(&mut keys,&mut source.runtime,true)
            }else{Default::default()};
            source.update(now,&held,None)?;
            let mut messages=Vec::new();source.apply_notifications(Some(&mut messages))?;
            host.combat.battle.collect_peer(owner.player.runtime.network_identity.unwrap(),host.combat.position,now,&mut messages)?;
            for message in equipment::tests::transfer(0,messages)? {received.push(message.opcode);assert!(peer.receive(9,message,&mut other,&assets.pvf)?);}
            let remote=&mut peer.combat.battle.apcs[0].player;
            remote.update(now,&Default::default(),None)?;remote.apply_notifications(None)?;
            if host.combat.battle.apcs[0].player.runtime.action.state==CharacterState::Standing {break;}
            now+=10;assert!(now<5000,"SuperArmor did not finish casting");
        }
        assert!(received.contains(&USE_SKILL)&&received.contains(&SET_STATE));
        let attached=now;
        let duration={let p=&mut host.combat.battle.apcs[0].player;let s=&p.runtime.skills.skills[&20];s.level_data(0,s.level,Some(&mut p.skill_environment))};
        for scene in [&mut host,&mut peer] {
            scene.combat.battle.apcs[0].player.update(now+1,&Default::default(),None)?;
            scene.combat.battle.sync_equipment_auras(std::iter::empty(),&[])?;
            let source=&scene.combat.battle.apcs[0].player;
            assert_eq!(source.runtime.hit_damage_type(),1);
            assert!(source.runtime.attributes.equipment_defense[0].base>base.equipment_defense[0].base);
            assert!(source.runtime.attributes.integer("[physical defense]")?>base.integer("[physical defense]")?);
        }
        host.combat.prepare_apc_views(&mut assets)?;
        peer.combat.prepare_apc_views(&mut assets)?;
        let mut font=Font::new(assets.font()?)?;
        for (phase,time) in [("start",now+1),("hold",now+201)] {
            let source=&mut host.combat.battle.apcs[0].player;
            source.update(time,&Default::default(),None)?;source.advance_particles(&assets.pvf)?;
            let pixels=armor_canvas(&mut host,&mut assets,&mut font,&owner,&out,right,stuck,phase)?;
            assert!(pixels>0,"missing armor {phase}");
            rows.push(serde_json::json!({"right":right,"stuck":stuck,"phase":phase,"now":time,"pixels":pixels}));
        }
        now+=202;
        // 攻击者使用正常普攻入口和 ANI 框。只固定 STUCK 抽样输入，不扩大或注入接触框。
        owner.player.runtime.resources.now_ms=now;
        owner.player.runtime.queue.addSetStatePacket(CharacterState::NormalAttack,vec![0],0,true,false);
        let mut messages=Vec::new();owner.player.apply_notifications(Some(&mut messages))?;
        for message in equipment::tests::transfer(0,messages)? {assert!(peer.receive(9,message,&mut other,&assets.pvf)?);}
        let initial=host.combat.battle.apcs[0].player.runtime.hp.value;
        let mut hit_count=0;let mut reports=0;let mut sampled_boxes=0;
        for time in (now..now+1000).step_by(10) {
            owner.player.update(time,&Default::default(),None)?;
            owner.player.runtime.resources.motions.attack.stuck=if stuck{200.}else{-100.};
            peer.others[0].active.player.update(time,&Default::default(),None)?;
            host.combat.battle.apcs[0].player.update(time,&Default::default(),None)?;
            peer.combat.battle.apcs[0].player.update(time,&Default::default(),None)?;
            let boxes=owner.player.runtime.resources.motions.current_attack_boxes();
            sampled_boxes+=boxes.len();
            if let Some(b)=boxes.first() {
                let p=owner.player.runtime.position();
                let x=b[0]+b[3]/2;
                let point=[p[0]+if owner.player.runtime.resources.facing==MovementDirection::Right{x}else{-x},p[1]+b[1]+b[4]/2,0];
                for target in [&mut host.combat.battle.apcs[0].player,&mut peer.combat.battle.apcs[0].player] {
                    for (a,value) in target.runtime.physics.axes.iter_mut().zip(point) {a.position=value as f32;a.velocity=0.;}
                }
            }
            let a=&mut host.combat.battle.apcs[0];
            let packets=contacts(None,&mut owner.player,&mut a.player,&owner.rules,&mut None,&mut -1,None,None,time,&mut host.combat.battle.effects)?;
            if packets.is_empty(){continue;}
            assert_eq!(packets.len(),1);assert_eq!(packets[0].stuck,stuck);hit_count+=1;
            assert!(a.player.runtime.queue.pending.is_none(),"normal hit interrupted native superarmor");
            let mut messages=packets.into_iter().map(|p|dnf_protocol::nudp::PeerMessage{kind:2,opcode:HIT,body:p.encode_body()}).collect::<Vec<_>>();
            let damage=a.player.runtime.damage.reports.drain(..).map(|p|p.message()).collect::<Vec<_>>();reports+=damage.len();messages.extend(damage);
            other.player.runtime.resources.now_ms=time;
            for message in equipment::tests::transfer(0,messages)? {received.push(message.opcode);assert!(peer.receive(9,message,&mut other,&assets.pvf)?);}
            assert_eq!(initial==host.combat.battle.apcs[0].player.runtime.hp.value,stuck);
            assert_eq!(host.combat.battle.apcs[0].player.runtime.hp.value,peer.combat.battle.apcs[0].player.runtime.hp.value);
            for (which,scene) in [&mut host,&mut peer].into_iter().enumerate() {
                let p=&mut scene.combat.battle.apcs[0].player;p.advance_particles(&assets.pvf)?;
                assert!(p.effects.body.light.is_some(),"missing actual armor hit light on {which}");
                assert!(p.runtime.queue.pending.is_none());
            }
            let pixels=armor_canvas(&mut host,&mut assets,&mut font,&owner,&out,right,stuck,"hit")?;
            assert!(pixels>0);rows.push(serde_json::json!({"right":right,"stuck":stuck,"phase":"hit","now":time,"pixels":pixels}));
            break;
        }
        assert!(sampled_boxes>0,"normal attack never produced original boxes: {:?}",owner.player.runtime.action.state);
        assert_eq!(hit_count,1,"{right} {stuck} source {:?}, enabled {}, target {}",owner.player.runtime.action.state,owner.player.runtime.attack_enabled,host.combat.battle.apcs[0].player.runtime.hit_enabled);
        assert_eq!(reports,usize::from(!stuck));
        assert!(received.contains(&HIT));assert_eq!(received.contains(&HP_DAMAGE),!stuck);
        for scene in [&mut host,&mut peer] {
            let source=&mut scene.combat.battle.apcs[0].player;
            source.update(attached+duration,&Default::default(),None)?;
            source.advance_particles(&assets.pvf)?;
            assert_eq!(source.runtime.hit_damage_type(),0);
        }
        let end=attached+duration;
        for (phase,time) in [("end",end+50),("clean",end+3000)] {
            let source=&mut host.combat.battle.apcs[0].player;
            source.update(time,&Default::default(),None)?;source.advance_particles(&assets.pvf)?;
            let pixels=armor_canvas(&mut host,&mut assets,&mut font,&owner,&out,right,stuck,phase)?;
            assert_eq!(pixels>0,phase=="end","{right} {stuck} {phase}");
            rows.push(serde_json::json!({"right":right,"stuck":stuck,"phase":phase,"now":time,"pixels":pixels}));
        }
    }}
    std::fs::write(out.join("armor.json"),serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}

/// 两种朝向、STUCK 和成功命中均使用实际攻击框，三张起手、命中、结束离屏帧沿用正式包。
#[test]
fn noirpera_fighter_dash_actual_contacts_canvas() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/noirpera/render/fighter");
    std::fs::create_dir_all(&out)?;
    let mut assets = Assets::open(&root)?;
    let mut rows = Vec::new();
    for right in [false, true] {
        for stuck in [false, true] {
            let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
            assets.mount("dungeon-noirpera-apc-resources.json")?;
            let point = room.world.ground_position([300, 340]);
            room.combat.battle.monsters.clear();
            room.combat
                .battle
                .apcs
                .push(paul(&mut assets, [point[0], point[1], 0], right)?);
            room.combat.battle.install_control(active.actor_id, None, 0);
            room.combat.prepare_apc_views(&mut assets)?;
            let actor = &mut room.combat.battle.apcs[0];
            assert!(actor.player.runtime.controlling);
            assert_eq!(actor.player.runtime.skills.skills[&80].level, 20);
            assert_eq!(actor.player.runtime.skill_input.entries[0], Some(80));
            actor.player.update(0, &Default::default(), None)?;
            let mut keys = dnf_game::input::BindingInputContext::default();
            keys.primary
                .set_key(actor.player.skill_environment.bindings.shortcuts[0], true);
            let held = actor.player.skill_environment.bindings.sample(
                &mut keys,
                &mut actor.player.runtime,
                true,
            );
            actor.player.update(1, &held, None)?;
            let mut messages = Vec::new();
            actor.player.apply_notifications(Some(&mut messages))?;
            assert!(
                messages
                    .iter()
                    .any(|p| p.opcode == dnf_protocol::peer::USE_SKILL)
            );
            assert!(
                messages
                    .iter()
                    .any(|p| p.opcode == dnf_protocol::peer::SET_STATE)
            );
            assert_eq!(
                actor.player.runtime.action.state,
                CharacterState::JobSpecific(51)
            );
            actor.player.runtime.resources.motions.attack.stuck = if stuck { 200. } else { -100. };
            let before = active.player.runtime.hp.value;
            let mut last = None;
            let mut last_stuck = 0;
            let mut count = 0;
            let mut placed = false;
            let mut captured = Vec::new();
            let mut font = Font::new(assets.font()?)?;
            for now in (1..1201).step_by(10) {
                let actor = &mut room.combat.battle.apcs[0];
                actor.player.update(now, &Default::default(), None)?;
                actor.player.apply_notifications(None)?;
                active.player.runtime.resources.now_ms = now;
                active.player.runtime.resources.motions.advance(now)?;
                let boxes = actor
                    .player
                    .runtime
                    .resources
                    .motions
                    .current_attack_boxes();
                if !placed && let Some(b) = boxes.first() {
                    let [x, y, _] = actor.player.runtime.position();
                    active.player.runtime.physics.axes[0].position = (x + if right {
                        b[0] + b[3] / 2
                    } else {
                        -b[0] - b[3] / 2
                    }) as f32;
                    active.player.runtime.physics.axes[1].position = (y + b[1] + b[4] / 2) as f32;
                    active.player.runtime.physics.axes[2].position = 0.;
                    placed = true;
                }
                if count == 0 && placed {
                    let packets = contacts(
                        None,
                        &mut actor.player,
                        &mut active.player,
                        &active.rules,
                        &mut last,
                        &mut last_stuck,
                        None,
                        None,
                        now,
                        &mut room.combat.battle.effects,
                    )?;
                    if let Some(packet) = packets.first() {
                        assert_eq!(packet.stuck, stuck);
                        count += packets.len();
                        assert_eq!(
                            dnf_protocol::peer::HitPacket::decode_body(&packet.encode_body())?,
                            *packet
                        );
                    }
                }
                let phase = if now == 1 {
                    Some("start")
                } else if count > 0 && !captured.contains(&"hit") {
                    Some("hit")
                } else if actor.player.runtime.action.state == CharacterState::Standing {
                    Some("end")
                } else {
                    None
                };
                if let Some(phase) = phase {
                    let mut canvas = Canvas::mobile()?;
                    room.scene(&mut assets, &mut font, &active)?.render(
                        &mut assets,
                        &mut font,
                        &mut canvas,
                    )?;
                    let flags: Vec<_> = room.combat.battle.apcs[0]
                        .player
                        .effects
                        .animations
                        .iter()
                        .map(|e| e.attached)
                        .collect();
                    for effect in &mut room.combat.battle.apcs[0].player.effects.animations {
                        if effect.path.contains("dashpunch") {
                            effect.attached = false;
                        }
                    }
                    let mut base = Canvas::mobile()?;
                    room.scene(&mut assets, &mut font, &active)?.render(
                        &mut assets,
                        &mut font,
                        &mut base,
                    )?;
                    let pixels = canvas
                        .pixels
                        .iter()
                        .zip(&base.pixels)
                        .filter(|(a, b)| a != b)
                        .count();
                    for (effect, attached) in room.combat.battle.apcs[0]
                        .player
                        .effects
                        .animations
                        .iter_mut()
                        .zip(flags)
                    {
                        effect.attached = attached;
                    }
                    // 原 DashPunch/Dust 均以无图像、八十毫秒的首帧起手；命中时检查实际可见帧。
                    assert_eq!(pixels > 0, phase == "hit", "{right} {stuck} {phase}");
                    let source = &room.combat.battle.apcs[0].player;
                    let visible: Vec<_> = source
                        .effects
                        .animations
                        .iter()
                        .filter(|e| e.attached && e.path.contains("dashpunch"))
                        .map(|e| e.path.clone())
                        .collect();
                    let face = if right { "right" } else { "left" };
                    let response = if stuck { "stuck" } else { "hit" };
                    let file = out.join(format!("dash-{face}-{response}-{phase}.png"));
                    if file.exists() {
                        std::fs::remove_file(&file)?;
                    }
                    canvas.save(&file)?;
                    rows.push(serde_json::json!({"right":right,"stuck":stuck,"phase":phase,"now":now,"attached":visible,
                        "hp":active.player.runtime.hp.value,"packets":count,"effect_pixels":pixels}));
                    captured.push(phase);
                    if phase == "end" {
                        break;
                    }
                }
            }
            assert_eq!(count, 1);
            assert_eq!(captured, ["start", "hit", "end"]);
            assert_eq!(before == active.player.runtime.hp.value, stuck);
            let p = &room.combat.battle.apcs[0].player;
            assert!(
                !p.effects
                    .animations
                    .iter()
                    .any(|e| e.attached && e.path.contains("dashpunch"))
            );
            assert_eq!(
                rows.iter().rev().nth(1).unwrap()["attached"]
                    .as_array()
                    .unwrap()
                    .len(),
                if stuck { 2 } else { 3 }
            );
        }
    }
    std::fs::write(out.join("dash.json"), serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}

/// 房主保罗经真实 19/05/04/13 控制另一席位，目标端结算并用 14 回报，可靠重投只消费一次。
#[test]
fn noirpera_fighter_dash_actual_peer() -> Result<()> {
    use dnf_protocol::{
        party::Party,
        peer::{HIT, HP_DAMAGE, MOTION, SET_STATE, USE_SKILL},
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for right in [false, true] {
        for stuck in [false, true] {
            let (mut host, mut owner) = equipment::tests::party_room(&mut assets, 9, 0)?;
            let (mut peer, mut other) = equipment::tests::party_room(&mut assets, 10, 0)?;
            let party = Party {
                id: 1,
                title: 0,
                capacity: 2,
                members: [Some(9), Some(10), None, None],
                leader: 0,
            };
            let p = host.world.ground_position([300, 340]);
            for (scene, local) in [(&mut host, 9), (&mut peer, 10)] {
                scene.combat.battle.monsters.clear();
                scene
                    .combat
                    .battle
                    .apcs
                    .push(paul(&mut assets, [p[0], p[1], 0], right)?);
                scene.combat.battle.install_control(local, Some(party), 0);
                scene.outgoing.clear();
            }
            owner.player.runtime.damage_box_enabled = false;
            peer.others[0].active.player.runtime.damage_box_enabled = false;
            assert!(host.combat.battle.apcs[0].player.runtime.controlling);
            assert!(!peer.combat.battle.apcs[0].player.runtime.controlling);
            for scene in [&mut host, &mut peer] {
                scene.combat.battle.apcs[0]
                    .player
                    .update(0, &Default::default(), None)?;
            }
            let original = other.player.runtime.hp.value;
            let mut received = Vec::new();
            let mut hits = 0;
            let mut placed = false;
            let mut reports = 0;
            for now in (1..1201).step_by(10) {
                owner.player.runtime.resources.now_ms = now;
                other.player.runtime.resources.now_ms = now;
                let mut messages = Vec::new();
                let source = &mut host.combat.battle.apcs[0].player;
                let input = if now == 1 {
                    let mut keys = dnf_game::input::BindingInputContext::default();
                    keys.primary
                        .set_key(source.skill_environment.bindings.shortcuts[0], true);
                    source
                        .skill_environment
                        .bindings
                        .sample(&mut keys, &mut source.runtime, true)
                } else {
                    Default::default()
                };
                source.update(now, &input, None)?;
                source.apply_notifications(Some(&mut messages))?;
                if now == 1 {
                    source.runtime.resources.motions.attack.stuck =
                        if stuck { 200. } else { -100. };
                }
                let boxes = source.runtime.resources.motions.current_attack_boxes();
                if !placed && let Some(b) = boxes.first() {
                    let [x, y, _] = source.runtime.position();
                    let point = [
                        x + if right {
                            b[0] + b[3] / 2
                        } else {
                            -b[0] - b[3] / 2
                        },
                        y + b[1] + b[4] / 2,
                        0,
                    ];
                    for target in [&mut other.player, &mut host.others[0].active.player] {
                        for (axis, value) in target.runtime.physics.axes.iter_mut().zip(point) {
                            axis.position = value as f32;
                            axis.velocity = 0.;
                        }
                    }
                    placed = true;
                }
                if placed {
                    host.attack_apcs(&mut owner, now)?;
                }
                host.combat.battle.collect_peer(
                    owner.player.runtime.network_identity.unwrap(),
                    host.combat.position,
                    now,
                    &mut messages,
                )?;
                let new_hits = messages.iter().filter(|m| m.opcode == HIT).count();
                hits += new_hits;
                for message in equipment::tests::transfer(0, messages)? {
                    received.push(message.opcode);
                    assert!(
                        peer.receive(9, message, &mut other, &assets.pvf)?,
                        "peer rejected frame {now}"
                    );
                }
                let remote = &mut peer.combat.battle.apcs[0].player;
                remote.update(now, &Default::default(), None)?;
                remote.apply_notifications(None)?;
                if new_hits > 0 {
                    assert_eq!(original == other.player.runtime.hp.value, stuck);
                    assert_eq!(host.others[0].active.player.runtime.hp.value, original);
                    for source in [
                        &host.combat.battle.apcs[0].player,
                        &peer.combat.battle.apcs[0].player,
                    ] {
                        assert_eq!(
                            source
                                .effects
                                .animations
                                .iter()
                                .filter(|e| e.attached && e.path.ends_with("dashpunchsub.ani"))
                                .count(),
                            usize::from(!stuck)
                        );
                    }
                    let reports_to_host: Vec<_> = other
                        .player
                        .runtime
                        .damage
                        .reports
                        .drain(..)
                        .map(|p| p.message())
                        .collect();
                    reports += reports_to_host.len();
                    for message in equipment::tests::transfer(1, reports_to_host)? {
                        assert_eq!(message.opcode, HP_DAMAGE);
                        assert!(host.receive(10, message, &mut owner, &assets.pvf)?);
                    }
                    assert_eq!(
                        host.others[0].active.player.runtime.hp.value,
                        other.player.runtime.hp.value
                    );
                }
                if now > 1
                    && host.combat.battle.apcs[0].player.runtime.action.state
                        == CharacterState::Standing
                {
                    assert_eq!(
                        peer.combat.battle.apcs[0].player.runtime.action.state,
                        CharacterState::Standing
                    );
                    break;
                }
            }
            assert!(placed);
            assert_eq!(hits, 1);
            assert_eq!(reports, usize::from(!stuck));
            assert!(received.contains(&USE_SKILL));
            assert!(received.contains(&SET_STATE));
            assert!(received.contains(&MOTION));
            assert!(received.contains(&HIT));
            assert!(
                received.iter().position(|&op| op == USE_SKILL)
                    < received.iter().position(|&op| op == SET_STATE)
            );
            for source in [
                &host.combat.battle.apcs[0].player,
                &peer.combat.battle.apcs[0].player,
            ] {
                assert_eq!(source.runtime.action.state, CharacterState::Standing);
                assert!(
                    !source
                        .effects
                        .animations
                        .iter()
                        .any(|e| e.attached && e.path.contains("dashpunch"))
                );
            }
        }
    }
    Ok(())
}

/// 原临时EQU沿同一ActorView合层，正式NPK的拳部光效经左右、全局隐藏和撤销离屏差分。
#[test]
fn noirpera_fighter_temporary_equipment_canvas() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/noirpera/render/fighter");
    std::fs::create_dir_all(&out)?;
    let mut assets = Assets::open(&root)?;
    let mut rows = Vec::new();
    for right in [false, true] {
        let (mut room, active) = room_fixture_test::setup(&mut assets, 0)?;
        assets.mount("dungeon-noirpera-apc-resources.json")?;
        let p = room.world.ground_position([300, 340]);
        room.combat.battle.monsters.clear();
        room.combat
            .battle
            .apcs
            .push(paul(&mut assets, [p[0], p[1], 0], right)?);
        room.combat.battle.install_control(active.actor_id, None, 0);
        room.combat.battle.apcs[0]
            .player
            .update(0, &Default::default(), None)?;
        let cache = &mut room.combat.battle.apcs[0]
            .player
            .runtime
            .resources
            .motions
            .temporary_equipment;
        let key = cache.cache(
            &assets.pvf,
            "equipment/character/fighter/custom/slowdownpowerup.equ",
            1,
        )?;
        room.combat.prepare_apc_views(&mut assets)?;
        let mut font = Font::new(assets.font()?)?;
        let mut base = Canvas::mobile()?;
        room.scene(&mut assets, &mut font, &active)?
            .render(&mut assets, &mut font, &mut base)?;
        for phase in ["active", "hidden", "restored", "end"] {
            let cache = &mut room.combat.battle.apcs[0]
                .player
                .runtime
                .resources
                .motions
                .temporary_equipment;
            match phase {
                "active" => cache.activate(&key, true)?,
                "hidden" => cache.set_hidden_layers(std::collections::BTreeSet::from([2800])),
                "restored" => cache.set_hidden_layers(Default::default()),
                "end" => cache.activate(&key, false)?,
                _ => unreachable!(),
            }
            let mut canvas = Canvas::mobile()?;
            room.scene(&mut assets, &mut font, &active)?.render(
                &mut assets,
                &mut font,
                &mut canvas,
            )?;
            let pixels = canvas
                .pixels
                .iter()
                .zip(&base.pixels)
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(
                pixels > 0,
                matches!(phase, "active" | "restored"),
                "{right} {phase}"
            );
            let file = out.join(format!(
                "strongfist-{}-{phase}.png",
                if right { "right" } else { "left" }
            ));
            if file.exists() {
                std::fs::remove_file(&file)?;
            }
            canvas.save(&file)?;
            rows.push(serde_json::json!({"right":right,"phase":phase,"pixels":pixels}));
        }
    }
    std::fs::write(
        out.join("temporary-equipment.json"),
        serde_json::to_vec_pretty(&rows)?,
    )?;
    Ok(())
}

/// 真实帕特劳快捷键经19/05与公共APC属性投影，成功与期限结束两端同步清理强拳。
#[test]
fn noirpera_fighter_strongfist_actual_peer() -> Result<()> {
    use dnf_protocol::{
        party::Party,
        peer::{SET_STATE, USE_SKILL},
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut host, mut owner) = equipment::tests::party_room(&mut assets, 9, 0)?;
    let (mut peer, mut other) = equipment::tests::party_room(&mut assets, 10, 0)?;
    let party = Party {
        id: 1,
        title: 0,
        capacity: 2,
        members: [Some(9), Some(10), None, None],
        leader: 0,
    };
    let p = host.world.ground_position([300, 340]);
    for (scene, local) in [(&mut host, 9), (&mut peer, 10)] {
        scene.combat.battle.monsters.clear();
        scene.combat.battle.apcs.push(fighter_apc(
            &mut assets,
            "aicharacter/_weresist/fighter/patlabor/body.aic",
            5609,
            [p[0], p[1], 0],
            true,
        )?);
        scene.combat.battle.install_control(local, Some(party), 0);
        scene.combat.battle.apcs[0]
            .player
            .update(0, &Default::default(), None)?;
        scene.outgoing.clear();
    }
    let base = host.combat.battle.apcs[0].player.runtime.attributes.clone();
    let mut keys = dnf_game::input::BindingInputContext::default();
    let source = &mut host.combat.battle.apcs[0].player;
    assert_eq!(source.runtime.skill_input.entries[3], Some(37));
    keys.primary
        .set_key(source.skill_environment.bindings.shortcuts[3], true);
    let held = source
        .skill_environment
        .bindings
        .sample(&mut keys, &mut source.runtime, true);
    source.update(1, &held, None)?;
    let mut messages = Vec::new();
    source.apply_notifications(Some(&mut messages))?;
    assert!(messages.iter().any(|m| m.opcode == USE_SKILL));
    assert!(messages.iter().any(|m| m.opcode == SET_STATE));
    let mana = source.usage.mp.value;
    for message in equipment::tests::transfer(0, messages)? {
        assert!(peer.receive(9, message, &mut other, &assets.pvf)?);
    }
    let mut now = 1;
    while host.combat.battle.apcs[0].player.runtime.action.state == CharacterState::Buff {
        now += 10;
        assert!(now < 5000);
        owner.player.runtime.resources.now_ms = now;
        other.player.runtime.resources.now_ms = now;
        let mut messages = Vec::new();
        let source = &mut host.combat.battle.apcs[0].player;
        source.update(now, &Default::default(), None)?;
        source.apply_notifications(Some(&mut messages))?;
        host.combat.battle.collect_peer(
            owner.player.runtime.network_identity.unwrap(),
            host.combat.position,
            now,
            &mut messages,
        )?;
        for message in equipment::tests::transfer(0, messages)? {
            assert!(peer.receive(9, message, &mut other, &assets.pvf)?);
        }
        peer.combat.battle.apcs[0]
            .player
            .update(now, &Default::default(), None)?;
        peer.combat.battle.apcs[0]
            .player
            .apply_notifications(None)?;
    }
    for scene in [&mut host, &mut peer] {
        scene
            .combat
            .battle
            .sync_equipment_auras(std::iter::empty(), &[])?;
        let source = &scene.combat.battle.apcs[0].player;
        assert_eq!(source.runtime.action.state, CharacterState::Standing);
        assert_eq!(source.usage.mp.value, mana);
        let strength = source
            .runtime
            .common_skills
            .changes()
            .find(|c| c.kind == 0)
            .context("missing StrongFist strength")?
            .value as i32;
        assert_eq!(
            source.runtime.attributes.integer("[physical attack]")?,
            base.integer("[physical attack]")? + strength
        );
        let speed = source.runtime.attributes.get("[attack speed]")?.multiplier;
        assert_eq!(
            speed,
            (f64::from(base.get("[attack speed]")?.multiplier)
                - f64::from(200.) * f64::from(0.001_f32)) as f32
        );
        assert_eq!(
            source.runtime.attributes.attack_hit_pause_attribute,
            base.attack_hit_pause_attribute - 0.2_f32
        );
        let key = source.runtime.resources.motions.getCurrentAnimation().unwrap().0;
        assert_eq!(
            source
                .runtime
                .resources
                .motions
                .temporary_equipment
                .layers(key)
                .count(),
            1
        );
        assert!(
            source
                .effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.ends_with("/gangcast.ani"))
        );
    }
    let source=&mut host.combat.battle.apcs[0].player;
    let skill=&source.runtime.skills.skills[&37];
    let duration=skill.level_data(0,skill.level,Some(&mut source.skill_environment));
    // 公共图标及期限并未依靠主动道具或光环变化；同样的空光环必须继续撤销过期能力。
    for scene in [&mut host, &mut peer] {
        let source = &mut scene.combat.battle.apcs[0].player;
        source.update(now + duration, &Default::default(), None)?;
        source.apply_notifications(None)?;
        scene
            .combat
            .battle
            .sync_equipment_auras(std::iter::empty(), &[])?;
        let source = &scene.combat.battle.apcs[0].player;
        assert_eq!(
            source.runtime.attributes.integer("[physical attack]")?,
            base.integer("[physical attack]")?
        );
        assert_eq!(
            source.runtime.attributes.get("[attack speed]")?.multiplier,
            base.get("[attack speed]")?.multiplier
        );
        assert_eq!(
            source.runtime.attributes.attack_hit_pause_attribute,
            base.attack_hit_pause_attribute
        );
        let key = source.runtime.resources.motions.getCurrentAnimation().unwrap().0;
        assert_eq!(
            source
                .runtime
                .resources
                .motions
                .temporary_equipment
                .layers(key)
                .count(),
            0
        );
    }
    Ok(())
}

/// 原保罗快捷键旋风腿在两席可靠传输中执行四轮真实判交，并绘制左右起手、末轮和撤销帧。
#[test]
fn noirpera_fighter_whirl_actual_peer_canvas()->Result<()> {
    use dnf_protocol::{party::Party,peer::{HIT,HP_DAMAGE,SET_STATE,USE_SKILL}};
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let out=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/noirpera/render/fighter");
    std::fs::create_dir_all(&out)?;
    let mut assets=Assets::open(&root)?;
    let mut rows=Vec::new();
    for right in [false,true] {for stuck in [false,true] {
        let (mut host,mut owner)=equipment::tests::party_room(&mut assets,9,0)?;
        let (mut peer,mut other)=equipment::tests::party_room(&mut assets,10,0)?;
        assets.mount("dungeon-noirpera-apc-resources.json")?;
        let party=Party {id:1,title:0,capacity:2,members:[Some(9),Some(10),None,None],leader:0};
        let point=host.world.ground_position([300,340]);
        for (scene,local) in [(&mut host,9),(&mut peer,10)] {
            scene.combat.battle.monsters.clear();
            scene.combat.battle.apcs.push(paul(&mut assets,[point[0],point[1],0],right)?);
            scene.combat.battle.install_control(local,Some(party),0);
            scene.outgoing.clear();
            scene.combat.battle.apcs[0].player.update(0,&Default::default(),None)?;
        }
        owner.player.runtime.damage_box_enabled=false;
        peer.others[0].active.player.runtime.damage_box_enabled=false;
        // 耐打目标只是判交夹具，通过公共属性与 HP 赋值入口设置，四轮伤害仍使用生产结算。
        for target in [&mut other.player,&mut host.others[0].active.player] {
            target.runtime.attributes.set_base("[hp max]",100000)?;
            target.runtime.assign_hp(100000,true);
        }
        host.combat.prepare_apc_views(&mut assets)?;
        let mut font=Font::new(assets.font()?)?;
        let initial=other.player.runtime.hp.value;
        let mut hits=0;let mut reports=0;let mut received=Vec::new();let mut captured=Vec::new();
        for now in (1..5001).step_by(10) {
            owner.player.runtime.resources.now_ms=now;other.player.runtime.resources.now_ms=now;
            let mut messages=Vec::new();
            let source=&mut host.combat.battle.apcs[0].player;
            let held=if now==1 {
                assert_eq!(source.runtime.skill_input.entries[1],Some(58));
                let mut keys=dnf_game::input::BindingInputContext::default();
                keys.primary.set_key(source.skill_environment.bindings.shortcuts[1],true);
                source.skill_environment.bindings.sample(&mut keys,&mut source.runtime,true)
            }else{Default::default()};
            source.update(now,&held,None)?;source.apply_notifications(Some(&mut messages))?;
            if now==1 {source.runtime.resources.motions.attack.stuck=if stuck {200.}else{-100.};}
            // 每轮保持目标在原攻击框内，避免击退离开范围掩盖历史重置；不扩大源框或复制命中。
            if source.runtime.action.state==CharacterState::JobSpecific(34) {
                let b=source.runtime.resources.motions.current_attack_boxes()[0];
                let p=source.runtime.position();
                let target=[p[0]+if right {b[0]+b[3]/2}else{-b[0]-b[3]/2},p[1]+b[1]+b[4]/2,0];
                for actor in [&mut other.player,&mut host.others[0].active.player] {
                    for (axis,value) in actor.runtime.physics.axes.iter_mut().zip(target){axis.position=value as f32;axis.velocity=0.;}
                }
                host.attack_apcs(&mut owner,now)?;
            }
            host.combat.battle.collect_peer(owner.player.runtime.network_identity.unwrap(),host.combat.position,now,&mut messages)?;
            let new_hits=messages.iter().filter(|m|m.opcode==HIT).count();hits+=new_hits;
            for message in equipment::tests::transfer(0,messages)? {
                received.push(message.opcode);assert!(peer.receive(9,message,&mut other,&assets.pvf)?);
            }
            let remote=&mut peer.combat.battle.apcs[0].player;
            remote.update(now,&Default::default(),None)?;remote.apply_notifications(None)?;
            if new_hits>0 {
                let messages=other.player.runtime.damage.reports.drain(..).map(|p|p.message()).collect::<Vec<_>>();
                reports+=messages.len();
                for message in equipment::tests::transfer(1,messages)? {assert_eq!(message.opcode,HP_DAMAGE);assert!(host.receive(10,message,&mut owner,&assets.pvf)?);}
                assert_eq!(host.others[0].active.player.runtime.hp.value,other.player.runtime.hp.value);
            }
            let source=&host.combat.battle.apcs[0].player;
            let phase=if now==1 {Some("start")}else if source.runtime.action.state==CharacterState::Jump {Some("end")}
                else if source.runtime.resources.motions.attack.damage_reaction==2 && !captured.contains(&"last") {Some("last")}else{None};
            if let Some(phase)=phase {
                let mut canvas=Canvas::mobile()?;
                host.scene(&mut assets,&mut font,&owner)?.render(&mut assets,&mut font,&mut canvas)?;
                let flags=host.combat.battle.apcs[0].player.effects.animations.iter().map(|e|e.attached).collect::<Vec<_>>();
                for e in &mut host.combat.battle.apcs[0].player.effects.animations {if e.path.contains("whirlwindkick"){e.attached=false;}}
                let mut base=Canvas::mobile()?;
                host.scene(&mut assets,&mut font,&owner)?.render(&mut assets,&mut font,&mut base)?;
                let pixels=canvas.pixels.iter().zip(&base.pixels).filter(|(a,b)|a!=b).count();
                for (e,attached) in host.combat.battle.apcs[0].player.effects.animations.iter_mut().zip(flags){e.attached=attached;}
                assert_eq!(pixels>0,phase!="end","{right} {stuck} {phase}");
                let path=out.join(format!("whirl-{}-{}-{phase}.png",if right {"right"}else{"left"},if stuck {"stuck"}else{"hit"}));
                if path.exists(){std::fs::remove_file(&path)?;}canvas.save(&path)?;
                rows.push(serde_json::json!({"right":right,"stuck":stuck,"phase":phase,"now":now,"hits":hits,"effect_pixels":pixels,"hp":other.player.runtime.hp.value}));
                captured.push(phase);
                if phase=="end" {break;}
            }
        }
        assert_eq!(hits,4,"{right} {stuck}");
        assert_eq!(reports,if stuck {0}else{4});
        assert_eq!(captured,["start","last","end"]);
        assert_eq!(initial==other.player.runtime.hp.value,stuck);
        assert!(received.contains(&USE_SKILL)&&received.contains(&SET_STATE)&&received.contains(&HIT));
        for source in [&host.combat.battle.apcs[0].player,&peer.combat.battle.apcs[0].player] {
            assert_eq!(source.runtime.action.state,CharacterState::Jump);
            assert!(!source.effects.animations.iter().any(|e|e.attached&&e.path.contains("whirlwindkick")));
        }
    }}
    std::fs::write(out.join("whirl.json"),serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}
