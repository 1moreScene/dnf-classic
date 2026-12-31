//! 诺伊佩拉地狱队伍沿本地 AIC、KEY、技能仲裁和状态接收的实际回放。
use super::*;
use serde_json::{Value, json};

/// Mami的原action.ai→high_mami→f.key实际调用100，不将仅学习该技能的其他APC计作自然可达。
#[test]
fn noirpera_enhanced_natural_mami_key()->Result<()> {
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let maps=MapCatalog::load(&pvf)?;let map=&maps.maps[&7106];
    let collision=CNRDMap::load(&pvf,&map.path,&map.map)?;
    let catalog=Catalog::load_runtime(&pvf)?;let rules=EquipmentRules::load(&pvf)?;
    let values=dnf_pvf::monster::ai::OperatingValues::load(&pvf)?;
    let scripts=Arc::new(Scripts::load(&pvf,&values,"aicharacter/_weresist/magician/mami/body.aic",0)?);
    let info=MapMonster{prefix:0,list_index:0,monster_unique_id:10000,monster_index:15605,
        monster_level:scripts.character.profile.identity.level,monster_type:5,is_box_monster:0,box_index:0};
    let mut source=Apc::from_scripts(&pvf,&catalog,&rules,scripts,info,[300,300,0],100,0)?;
    source.setMaster(11,11);source.player.runtime.damage.clock=||0;
    let mut target=PlayerCharacter::load_job(&pvf,0,[500.,300.,0.],0,0,60,1)?;
    target.runtime.network_identity=Some([0x111,22]);
    let mut used=None;
    for now in (1..5002).step_by(10) {
        source.advance(Some(Target::Actor(&target)),&collision,now,true)?;
        if source.outgoing.iter().filter(|p|p.opcode==dnf_protocol::peer::USE_SKILL)
            .map(|p|dnf_protocol::peer::UseSkillPacket::decode_body(&p.body)).collect::<Result<Vec<_>>>()?.iter().any(|p|p.skill==100) {used=Some(now);break;}
    }
    assert!(used.is_some(),"Mami did not naturally select EnhancedMagicMissile");
    Ok(())
}

/// 爆头从真实快捷键消费 MP，远端状态与15创建只生成一次同参数子弹，APC不触发本机震屏。
#[test]
fn noirpera_apc_headshot()->Result<()> {
    use crate::character::{state::CharacterState,runtime_resources::ActionOutput};
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    for job in [2,5] {for apc in [false,true] {
        let mut local=PlayerCharacter::load_job(&pvf,job,[300.,300.,0.],0,0,60,1)?;
        let mut remote=PlayerCharacter::load_job(&pvf,job,[300.,300.,0.],0,0,60,1)?;
        for p in [&mut local,&mut remote] {
            p.runtime.network_identity=Some([0x111,10000]);p.install_skills(&pvf,&[[5,16]])?;
            p.skill_environment.modifier.ai=apc.then(Default::default);
            p.update(0,&Default::default(),None)?;
        }
        remote.runtime.controlling=false;local.runtime.skill_input.entries[0]=Some(5);
        let mana=local.usage.mp.value;
        let mut keys=crate::input::BindingInputContext::default();keys.primary.set_key(local.skill_environment.bindings.shortcuts[0],true);
        let held=local.skill_environment.bindings.sample(&mut keys,&mut local.runtime,true);
        local.update(1,&held,None)?;
        let request=local.runtime.pending_request().cloned().context("HeadShot input missing")?;
        assert_eq!(request.arguments,[1,5]);
        assert_eq!(request.state,CharacterState::for_job(crate::jobs::gunner::GunnerState::NormalAttackSkill));
        local.apply_local_notifications()?;remote.receive_state(&request)?;
        assert!(local.usage.mp.value<mana);
        assert_eq!(local.objects.outputs.iter().filter(|(_,_,_,c)|matches!(c,crate::action::Command::Shake([2,200]))).count(),usize::from(!apc));
        assert!(!remote.objects.outputs.iter().any(|(_,_,_,c)|matches!(c,crate::action::Command::Shake(_))));
        let mut created=false;
        for now in (11..2001).step_by(10) {
            local.update(now,&Default::default(),None)?;remote.update(now,&Default::default(),None)?;
            if let Some(request)=local.runtime.pending_request().cloned() {
                local.apply_local_notifications()?;remote.receive_state(&request)?;
            }
            if !created && let Some(object)=local.objects.instances.first_mut() {
                let packet=object.take_creation(0x111).context("HeadShot creation missing")?;
                remote.receive_passive(packet)?;created=true;
                let peer=&remote.objects.instances[0];
                assert_eq!(serde_json::to_value(&object.attack)?,serde_json::to_value(&peer.attack)?);
                assert_eq!(object.piercing_power,peer.piercing_power);
                assert_eq!(object.success_sound,peer.success_sound);
                assert_eq!(object.motion.spawn.rotation,peer.motion.spawn.rotation);
                assert_eq!(local.effects.following.iter().filter(|e|e.path.contains("/headshot")).count(),1);
            }
            if local.runtime.action.state==CharacterState::Standing {break;}
        }
        assert!(created);assert_eq!(local.runtime.action.state,CharacterState::Standing);
        let sounds=local.runtime.resources.outputs.iter().filter_map(|o|if let ActionOutput::SoundResource(tag)=o {Some(tag.as_str())}else{None}).collect::<Vec<_>>();
        assert!(sounds.contains(&if job==2 {"R_GN_HEAD_SHOT"}else{"R_FG_HSHOT"}));
        assert!(!sounds.contains(&if job==2 {"R_GN_FINAL_SHOT"}else{"R_FG_FINALSHOT"}));
    }}
    Ok(())
}

/// 已学习起身回旋才在倒地恢复末段接受普攻键或技能快捷键，消耗和收状态仍由技能三完成。
#[test]
fn noirpera_apc_rising_windmill()->Result<()> {
    use crate::character::{StateRequest,state::CharacterState};
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    for job in [2,5] {
        for learned in [false,true] {
            for attack in [false,true] {
                let mut a=PlayerCharacter::load_job(&pvf,job,[300.,300.,0.],0,0,60,1)?;
                a.runtime.network_identity=Some([0x111,10000]);
                a.install_skills(&pvf,&[[3,20],[8,u8::from(learned)]])?;
                a.runtime.skill_input.entries[0]=Some(3);
                a.update(0,&Default::default(),None)?;
                a.receive_state(&StateRequest {state:CharacterState::Damage,arguments:vec![4,2,0,0,0],priority:0,sent:false})?;
                let mut opened=false;
                for now in (1..1001).step_by(10) {
                    a.update(now,&Default::default(),None)?;
                    if a.runtime.action.state!=CharacterState::Damage {break;}
                    if a.runtime.skills.skills[&3].IsCommandEnable() {
                        assert!(learned);opened=true;
                        let mut keys=crate::input::BindingInputContext::default();
                        keys.primary.set_key(if attack {78}else{a.skill_environment.bindings.shortcuts[0]},true);
                        let held=a.skill_environment.bindings.sample(&mut keys,&mut a.runtime,true);
                        a.update(now,&held,None)?;
                        assert_eq!(a.runtime.pending_request().map(|r|r.state),Some(CharacterState::for_job(crate::jobs::gunner::GunnerState::Windmill)),"{job} {attack}");
                        a.apply_local_notifications()?;
                        assert_eq!(a.runtime.action.state,CharacterState::for_job(crate::jobs::gunner::GunnerState::Windmill));
                        break;
                    }
                    a.apply_local_notifications()?;
                }
                assert_eq!(opened,learned,"job {job}, attack {attack}");
            }
        }
    }
    Ok(())
}

/// 滑铲实际攻击回调开放窗口，STUCK 同样经过该原分支，未学习与非控制端保持关闭。
#[test]
fn noirpera_apc_sliding_windmill()->Result<()> {
    use crate::{character::{StateRequest,state::CharacterState},combat::{character_hit::HitCharacter,hit_receive::HitCallback}};
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    for job in [2,5] {
        for learned in [false,true] {
            for stuck in [false,true] {
                let mut a=PlayerCharacter::load_job(&pvf,job,[300.,300.,0.],0,0,60,1)?;
                a.runtime.network_identity=Some([0x111,10000]);a.install_skills(&pvf,&[[3,20],[8,u8::from(learned)]])?;
                a.update(0,&Default::default(),None)?;
                a.receive_state(&StateRequest {state:CharacterState::DashAttack,arguments:vec![],priority:0,sent:false})?;
                assert!(!a.runtime.skills.skills[&3].IsCommandEnable());
                a.hit_notification(HitCallback::Attacker,stuck)?;
                assert_eq!(a.runtime.skills.skills[&3].IsCommandEnable(),learned);
                if learned {
                    let mut keys=crate::input::BindingInputContext::default();keys.primary.set_key(78,true);
                    let held=a.skill_environment.bindings.sample(&mut keys,&mut a.runtime,true);
                    a.update(1,&held,None)?;
                    assert_eq!(a.runtime.pending_request().map(|r|r.state),Some(CharacterState::for_job(crate::jobs::gunner::GunnerState::Windmill)));
                }
            }
        }
    }
    Ok(())
}

/// 原回旋参数经实际快捷键和接收端进入；两性次数、移动轴、附层与结束使用同一活动实例。
#[test]
fn noirpera_apc_windmill() -> Result<()> {
    use crate::character::state::CharacterState;
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let report:Value=serde_json::from_slice(&std::fs::read(root.join("docs/pvf-script/evidence/gunner-melee.json"))?)?;
    for row in report["windmill_parameters"].as_array().unwrap() {
        let female=row["female"].as_bool().unwrap();
        let level=row["level"].as_u64().unwrap() as u8;
        let move_level=row["move_level"].as_u64().unwrap() as u8;
        let mut a=PlayerCharacter::load_job(&pvf,if female{5}else{2},[300.,300.,0.],0,0,60,1)?;
        let mut b=PlayerCharacter::load_job(&pvf,if female{5}else{2},[300.,300.,0.],0,0,60,1)?;
        for p in [&mut a,&mut b] {p.runtime.network_identity=Some([0x111,10000]);p.install_skills(&pvf,&[[3,level],[35,move_level]])?;}
        a.runtime.skill_input.entries[0]=Some(3);
        a.update(0,&Default::default(),None)?;
        let mut keys=crate::input::BindingInputContext::default();
        keys.primary.set_key(a.skill_environment.bindings.shortcuts[0],true);
        let held=a.skill_environment.bindings.sample(&mut keys,&mut a.runtime,true);
        a.update(1,&held,None)?;
        let request=a.runtime.pending_request().cloned().context("Windmill request missing")?;
        assert_eq!(request.state,CharacterState::for_job(crate::jobs::gunner::GunnerState::Windmill));
        assert_eq!(request.arguments,[3]);
        a.apply_local_notifications()?;
        b.runtime.controlling=false;b.receive_state(&request)?;
        for p in [&a,&b] {
            let r=&p.runtime;
            assert_eq!(r.resources.motions.attack.damage_bonus,row["damage_bonus"].as_i64().unwrap() as i32);
            assert_eq!(r.resources.motions.attack.damage,row["damage"].as_f64().unwrap() as f32);
            assert_eq!(r.movement.rate_sources,[1,3]);
            assert_eq!(r.movement.rate_multipliers[1],row["speeds"][0][5].as_f64().unwrap() as f32);
            for axis in 0..2 {
                let expected=&row["axes"][axis];let actual=r.movement.axes[axis];
                assert_eq!(actual.parameters.straight_speed,expected[1].as_i64().unwrap() as i32);
                assert_eq!(actual.parameters.diagonal_speed,expected[2].as_i64().unwrap() as i32);
                assert_eq!(actual.accept_direction_input,move_level>0);
                assert_eq!(actual.parameters.acceleration,0);
            }
            assert_eq!(p.effects.animations.iter().filter(|e|e.attached&&e.path.contains("windmill")).count(),3);
            assert_eq!(p.effects.following.iter().filter(|e|e.path.ends_with("windmilldust3.ani")).count(),if female{0}else{1});
            if female {
                assert_eq!(p.effects.animations.iter().find(|e|e.attached&&e.path.ends_with("windmilldodgeat.ani")).unwrap().animation.clip.frames[3].delay_ms,1000);
            }
        }
        let mut previous_frame=0;let mut rolls=1;let mut stand=false;
        for now in (11..=5001).step_by(10) {
            a.update(now,&Default::default(),None)?;a.apply_local_notifications()?;
            if a.runtime.action.state==CharacterState::Standing {break;}
            let (motion,animation)=a.runtime.resources.motions.getCurrentAnimation().unwrap();
            if motion.index==9 {
                let frame=animation.frame.unwrap_or(0);
                if frame<previous_frame {rolls+=1;}
                previous_frame=frame;
            } else if motion.index==10 {stand=true;}
        }
        assert_eq!(rolls,row["count"].as_u64().unwrap() as usize,"{row:?}");
        assert!(stand);assert_eq!(a.runtime.action.state,CharacterState::Standing);
        assert!(!a.effects.animations.iter().any(|e|e.attached&&e.path.contains("windmill")));
    }
    Ok(())
}

/// 三重控制只在学会后从回旋开放瞬踢，固定伤害容器保留原先归一结果。
#[test]
fn noirpera_apc_triple_clutch() -> Result<()> {
    use crate::character::{state::CharacterState,StateRequest};
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    for learned in [false,true] {
        let mut a=PlayerCharacter::load_job(&pvf,5,[300.,300.,0.],0,0,60,1)?;
        a.particles.quality=2;
        a.runtime.network_identity=Some([0x111,10000]);a.install_skills(&pvf,&[[3,20],[7,20],[32,u8::from(learned)],[47,5]])?;
        a.runtime.skill_input.entries[0]=Some(7);
        a.receive_state(&StateRequest{state:CharacterState::for_job(crate::jobs::gunner::GunnerState::Windmill),arguments:vec![3],priority:0,sent:false})?;
        a.update(0,&Default::default(),None)?;
        let mut keys=crate::input::BindingInputContext::default();
        keys.primary.set_key(a.skill_environment.bindings.shortcuts[0],true);
        let held=a.skill_environment.bindings.sample(&mut keys,&mut a.runtime,true);
        a.update(1,&held,None)?;
        assert_eq!(a.runtime.pending_request().is_some(),learned);
        if learned {
            a.apply_local_notifications()?;
            let skill=&a.runtime.skills.skills[&7];let mut modifier=a.skill_environment.modifier.clone();
            let percent=crate::global::skill::GetAttackBonusRate(skill, 6,Some(&mut modifier));let fixed=crate::global::skill::GetPower(skill, 0,Some(&mut modifier));
            let triple=&a.runtime.skills.skills[&32];let extra=crate::global::skill::GetLevelData(triple, 0,1,Some(&mut modifier));
            assert_eq!(a.runtime.resources.motions.attack.damage_bonus,(100+extra)*percent/100-100);
            assert_eq!(a.runtime.resources.motions.attack.damage,(fixed*100/percent) as f32);
            let frames=a.effects.frame_afterimages.as_ref().context("TripleClutch frame producer missing")?;
            assert_eq!(frames.visible(&a.runtime).count(),1);
            a.runtime.skill_input.entries[1]=Some(47);
            let mut follow=crate::input::BindingInputContext::default();
            follow.primary.set_key(a.skill_environment.bindings.shortcuts[1],true);
            let held=a.skill_environment.bindings.sample(&mut follow,&mut a.runtime,true);
            a.update(2,&held,None)?;
            let next=a.runtime.pending_request().context("TripleClutch LiftShot request missing")?;
            assert_eq!(next.state,CharacterState::for_job(crate::jobs::gunner::GunnerState::NormalAttackSkill));
            assert_eq!(next.arguments,[1,47]);
            a.apply_local_notifications()?;
            assert!(a.effects.frame_afterimages.is_some());
            for now in (12..1002).step_by(10) {
                a.update(now,&Default::default(),None)?;a.apply_local_notifications()?;
                if !a.objects.instances.is_empty() {break;}
            }
            let bullet=a.objects.instances.first().context("TripleClutch LiftShot bullet missing")?;
            let attack=bullet.attack.as_ref().context("shot attack missing")?;
            let skill=&a.runtime.skills.skills[&47];
            let percent=crate::global::skill::GetAttackBonusRate(skill, 2,Some(&mut modifier));let fixed=crate::global::skill::GetPower(skill, 3,Some(&mut modifier));
            let extra=crate::global::skill::GetLevelData(&a.runtime.skills.skills[&32], 1,1,Some(&mut modifier));
            assert_eq!(attack.damage_bonus,(100+extra)*percent/100-100);
            assert_eq!(attack.damage,(fixed*100/percent) as f32);
            a.receive_state(&StateRequest{state:CharacterState::Standing,arguments:vec![],priority:0,sent:false})?;
            assert!(a.effects.frame_afterimages.is_some(),"exit removed snapshots before fading");
            a.update(a.runtime.resources.now_ms+300,&Default::default(),None)?;
            assert!(a.effects.frame_afterimages.is_none(),"stopped snapshots never expired");
        }
    }
    Ok(())
}

/// 普通男女枪手从实际快捷键请求同一原生状态，核对六组原指令参数并交给接收端与结束清理。
#[test]
fn noirpera_apc_fastknee() -> Result<()> {
    use crate::character::{state::CharacterState, runtime_resources::ActionOutput};
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let report:Value=serde_json::from_slice(&std::fs::read(root.join("docs/pvf-script/evidence/gunner-melee.json"))?)?;
    for row in report["parameters"].as_array().unwrap() {
        let female=row["female"].as_bool().unwrap();
        let level=row["level"].as_u64().unwrap() as u8;
        let mut a=PlayerCharacter::load_job(&pvf,if female{5}else{2},[300.,300.,0.],0,0,60,1)?;
        let mut b=PlayerCharacter::load_job(&pvf,if female{5}else{2},[300.,300.,0.],0,0,60,1)?;
        for p in [&mut a,&mut b] {p.runtime.network_identity=Some([0x111,10000]);p.install_skills(&pvf,&[[7,level]])?;}
        a.runtime.skill_input.entries[0]=Some(7);
        a.update(0,&Default::default(),None)?;
        let before=a.usage.mp.value;
        let mut keys=crate::input::BindingInputContext::default();
        keys.primary.set_key(a.skill_environment.bindings.shortcuts[0],true);
        let held=a.skill_environment.bindings.sample(&mut keys,&mut a.runtime,true);
        a.update(1,&held,None)?;
        let request=a.runtime.pending_request().cloned().context("FastKnee request missing")?;
        assert_eq!(request.state,CharacterState::for_job(crate::jobs::gunner::GunnerState::FastKnee));
        assert!(request.arguments.is_empty());
        a.apply_local_notifications()?;
        assert!(a.usage.mp.value<before);
        b.runtime.controlling=false;
        b.receive_state(&request)?;
        for p in [&a,&b] {
            let attack=&p.runtime.resources.motions.attack;
            assert_eq!(attack.damage_bonus,row["damage_bonus"].as_i64().unwrap() as i32);
            assert_eq!(attack.damage,row["damage"].as_f64().unwrap() as f32);
            assert_eq!(attack.active_status[0].status,3);
            assert_eq!(attack.active_status[0].probability,row["probability"].as_f64().unwrap() as f32);
            assert_eq!(attack.active_status[0].level,row["status_level"].as_i64().unwrap() as i32);
            assert_eq!(attack.active_status[0].duration,row["duration"].as_i64().unwrap() as i32);
            assert_eq!(attack.hit_scale,row["hit_scale"].as_f64().unwrap() as f32);
            assert_eq!(attack.stuck,0.);
            assert!(p.runtime.resources.outputs.iter().any(|o|matches!(o,ActionOutput::SoundResource(name) if name=="MACH_SWING")));
            assert_eq!(p.effects.animations.iter().filter(|e|e.attached&&e.path.ends_with(if female{"/atfastknee.ani"}else{"/fastknee.ani"})).count(),1);
        }
        for now in (21..=2001).step_by(20) {a.update(now,&Default::default(),None)?;a.apply_local_notifications()?;}
        assert_eq!(a.runtime.action.state,CharacterState::Standing);
        assert!(!a.effects.animations.iter().any(|e|e.attached&&e.path.contains("fastknee")));
    }
    Ok(())
}

/// 按原四个 AI 入口声明得到的 KEY 集合回放，结果明确区分选键、用技和独立创建请求。
#[test]
fn noirpera_apc_programs() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let report: Value = serde_json::from_slice(&std::fs::read(root.join("docs/pvf-script/evidence/noirpera-apcs.json"))?)?;
    let rows = replay_programs(&report, None)?;
    ensure!(rows.len()>=80,"APC KEY coverage unexpectedly shrank");
    let output=root.join("artifacts/noirpera/apc-playback.json");
    std::fs::write(output,serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}

/// 617 的 Action.ai 在 300×30 范围外且 HP 不超过 19.9% 时检查 34。只有房主驱动 KEY 并发出用技消息。
#[test]
fn bloodhell_apc_natural_diehard() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(root.join("dnf-client/Script.pvf"), &dnf_pvf::KeyMaterial::default())?;
    let maps = MapCatalog::load(&pvf)?;
    let map = &maps.maps[&60025];
    let collision = CNRDMap::load(&pvf, &map.path, &map.map)?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let values = dnf_pvf::monster::ai::OperatingValues::load(&pvf)?;
    let scripts = Arc::new(Scripts::load(
        &pvf, &values, "aicharacter/_weresist/swordman/gladiator/body.aic", 0,
    )?);
    let mut target = PlayerCharacter::load_job(&pvf, 0, [1216.,252.,0.], 0, 0, 39, 1)?;
    target.runtime.network_identity = Some([0x111, 22]);
    for (seat, low_hp, expected) in [(11, true, 1), (11, false, 0), (22, true, 0)] {
        let info = MapMonster {
            prefix: 1, list_index: 8, monster_unique_id: 10000, monster_index: 617,
            monster_level: 39, monster_type: 5, is_box_monster: 1, box_index: 0,
        };
        let mut apc = Apc::from_scripts(
            &pvf, &catalog, &rules, scripts.clone(), info, [756,268,0], 100, 0,
        )?;
        apc.setMaster(11, seat);
        apc.player.runtime.damage.clock = || 0;
        apc.player.update(0, &Default::default(), Some(&collision))?;
        if low_hp {
            apc.player.runtime.hp.value = 1;
        }
        for now in (1..=1601).step_by(10) {
            apc.advance(Some(Target::Actor(&target)), &collision, now, true)?;
        }
        let used = apc.outgoing.iter()
            .filter(|p| p.opcode == dnf_protocol::peer::USE_SKILL)
            .map(|p| dnf_protocol::peer::UseSkillPacket::decode_body(&p.body))
            .collect::<Result<Vec<_>>>()?;
        assert_eq!(used.iter().filter(|p| p.skill == 34).count(), expected, "{seat} {low_hp}");
        if expected == 1 {
            assert!(apc.player.runtime.hp.value > 1);
        }
    }
    Ok(())
}

/// 天帷禁地按 60025 队伍表实际下发的 39 级回放 Action.ai、Event.ai 及其导入所选的十四个 KEY。
#[test]
fn bloodhell_apc_programs() -> Result<()> {
    behemoth_apc_programs(39)
}

/// 炼狱 60010 的三个 AIC 使用通知 29 实际下发的 32 级。
#[test]
fn purgatory_apc_programs() -> Result<()> {
    behemoth_apc_programs(32)
}

/// 相同 AIC 在天帷巨兽的不同深渊房按频道等级装配再执行各自的 KEY。
fn behemoth_apc_programs(level: u8) -> Result<()> {
    let report = json!({"apcs": {
        "617": {
            "path": "aicharacter/_weresist/swordman/gladiator/body.aic",
            "low_hp": "diehard",
            "selected_keys": ["upper","diehard","x","jumpattack","aircombo","gore"]
        },
        "20609": {
            "path": "aicharacter/_weresist/priest/hammer/body.aic",
            "selected_keys": ["light","cross","hammer","x"]
        },
        "25618": {
            "path": "aicharacter/_weresist/gunner/corona/body.aic",
            "selected_keys": ["count","corona","x","sliding"]
        }
    }});
    let rows = replay_programs(&report, Some(level))?;
    assert_eq!(rows.len(), 14);
    for row in rows {
        eprintln!("{row}");
        assert_eq!(row["unfinished"], false, "{row}");
        match row["key"].as_str().unwrap() {
            "x" => assert!(row["states"].as_array().unwrap().contains(&json!(8)), "{row}"),
            "sliding" => assert!(row["states"].as_array().unwrap().contains(&json!(12)), "{row}"),
            "gore" => assert_eq!(row["used"], json!([64]), "{row}"),
            "diehard" => assert_eq!(row["used"], json!([34]), "{row}"),
            _ => {}
        }
    }
    Ok(())
}

/// 由同一套角色装配、状态接收和 USE_SKILL 消费器回放，按频道等级覆盖 AIC 自带等级。
pub(super) fn replay_programs(report: &Value, level: Option<u8>) -> Result<Vec<Value>> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(root.join("dnf-client/Script.pvf"), &dnf_pvf::KeyMaterial::default())?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let values = dnf_pvf::monster::ai::OperatingValues::load(&pvf)?;
    let map = CNRDMap { tiles: vec![], extended_tiles: vec![], virtual_movable_area: vec![], passive_objects: vec![] };
    let mut target = PlayerCharacter::load_job(&pvf, 0, [400., 300., 0.], 0, 0, 60, 0)?;
    target.runtime.network_identity = Some([0x111, 11]);
    let mut rows = Vec::new();
    for (index, row) in report["apcs"].as_object().context("missing APC evidence")? {
        let scripts = Arc::new(Scripts::load(&pvf, &values, row["path"].as_str().unwrap(), 0)?);
        ensure!(scripts.diagnostics.is_empty(), "APC {index}: {:?}", scripts.diagnostics);
        for (key, declaration) in scripts.character.keys.iter().enumerate() {
            if !row["selected_keys"].as_array().unwrap().iter().any(|n| n.as_str()==Some(&declaration.name)) {
                continue;
            }
            let info = MapMonster {prefix:0, list_index:0, monster_unique_id:10000, monster_index:index.parse()?,
                monster_level:level.unwrap_or(scripts.character.profile.identity.level), monster_type:5, is_box_monster:0, box_index:0};
            let mut actor = Apc::from_scripts(&pvf, &catalog, &rules, scripts.clone(), info, [300,300,0], 100, 0)?;
            actor.setMaster(11,11);
            actor.player.runtime.damage.clock=||0;
            actor.player.update(0,&Default::default(),Some(&map))?;
            if row["low_hp"].as_str() == Some(&declaration.name) {
                actor.player.runtime.hp.value = 1;
            }
            actor.ai.select(key as i32,1).context("cannot select declared KEY")?;
            let mut states=BTreeSet::new();
            let mut used=BTreeSet::new();
            let mut creations=Vec::new();
            let mut ticks=0;
            for now in (1..=8001).step_by(20) {
                if !actor.ai.playing() {break;}
                actor.advance(Some(Target::Actor(&target)),&map,now,true)?;
                states.insert(actor.player.runtime.action.state.native_code());
                for output in std::mem::take(&mut actor.player.skill_environment.outputs) {
                    if let crate::character::player_skill_environment::PlayerSkillOutput::Used(n)=output {used.insert(n.skill);}
                }
                for message in actor.outgoing.drain(..) {
                    if message.opcode==dnf_protocol::peer::USE_SKILL {
                        used.insert(dnf_protocol::peer::UseSkillPacket::decode_body(&message.body)?.skill);
                    }
                }
                creations.extend(actor.ai.creations.drain(..).map(|s|s.index));
                ticks+=1;
            }
            rows.push(json!({"index":index,"key":declaration.name,"file":declaration.file,
                "states":states,"used":used,"created_requests":creations,"ticks":ticks,"unfinished":actor.ai.playing()}));
        }
    }
    Ok(rows)
}
