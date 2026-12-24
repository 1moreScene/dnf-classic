//! APC 与玩家共用的 FastKnee 输入、动画判交、命中包和受击反馈。
use super::*;
use dnf_game::{character::runtime_resources::ActionOutput, combat::character_hit::receive_attack_hit};

/// 两性、两朝向从真实技能快捷键出招，实际 ANI 命中后交给公共 HP、声音、特效及反应消费者。
#[test]
fn noirpera_apc_fastknee_player_hit() -> Result<()> {
    melee_player_hit(7,"MACH_HIT",60.)
}

/// 回旋踢使用本体 ANI 原攻击框；两性朝向均产生同一公共命中包及 WINDMILL_HIT。
#[test]
fn noirpera_apc_windmill_player_hit() -> Result<()> {
    melee_player_hit(3,"WINDMILL_HIT",40.)
}

/// 普通爆头的实际独立弹命中玩家；成功声音与两份无碰撞 ANI 使用目标原身高和前后引用。
#[test]
fn noirpera_apc_headshot_player_hit()->Result<()> {
    use dnf_game::passive_object::GraphicObject;
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=dnf_pvf::Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let rules=dnf_game::combat::damage::DamageRules::load(&pvf)?;
    for job in [2,5] {for right in [false,true] {
        let mut a=PlayerCharacter::load_job(&pvf,job,[300.,300.,0.],0,0,60,1)?;
        let point=[if right {440.}else{160.},300.,0.];
        let mut b=PlayerCharacter::load_job(&pvf,0,point,0,0,60,0)?;
        a.runtime.network_identity=Some([0x111,10000]);b.runtime.network_identity=Some([0x111,11]);
        a.runtime.damage.clock=||0;b.runtime.damage.clock=||0;
        a.skill_environment.modifier.ai=Some(Default::default());
        a.install_skills(&pvf,&[[5,16]])?;a.runtime.skill_input.entries[0]=Some(5);
        a.runtime.resources.facing=if right {MovementDirection::Right}else{MovementDirection::Left};
        a.update(0,&Default::default(),None)?;b.update(0,&Default::default(),None)?;
        let mut keys=dnf_game::input::BindingInputContext::default();keys.primary.set_key(a.skill_environment.bindings.shortcuts[0],true);
        let held=a.skill_environment.bindings.sample(&mut keys,&mut a.runtime,true);
        a.update(1,&held,None)?;a.apply_local_notifications()?;
        let hp=b.runtime.hp.value;let height=b.runtime.height;
        let mut last_stuck=-1;let mut clock:fn()->u32=||0;
        let mut hit_time=None;let mut rotation=0.;
        for now in (11..1001).step_by(10) {
            a.update(now,&Default::default(),None)?;a.apply_local_notifications()?;
            b.update(now,&Default::default(),None)?;
            let mut objects=std::mem::take(&mut a.objects.instances);
            if objects.is_empty() {continue;}
            let packet=attempt_player_hit(&mut a,&mut b,objects.first_mut(),None,[100,0],
                HitTiming{last_hit:None,last_stuck:&mut last_stuck,clock:&mut clock})?;
            a.objects.instances=objects;
            if let Some(packet)=packet {
                assert!(!packet.stuck);
                rotation=a.objects.instances[0].animation.as_ref().unwrap().rotation;
                let mut objects=std::mem::take(&mut a.objects.instances);
                let received=receive_attack_hit(&packet,&mut a,&mut b,&rules,objects.first_mut())?;
                a.objects.instances=objects;
                assert!(received.received);hit_time=Some(now);break;
            }
        }
        let now=hit_time.context("HeadShot never contacted the actual player ANI")?;
        assert!(b.runtime.hp.value<hp);
        assert!(a.runtime.resources.outputs.iter().any(|o|matches!(o,ActionOutput::GlobalSound(tag) if tag=="R_GUN_HEADHIT")));
        a.objects.advance(now+1,a.runtime.position(),true)?;
        let graphics=a.objects.effects.iter().filter(|e|e.path.contains("/headshotmonster")).collect::<Vec<_>>();
        assert_eq!(graphics.len(),2);
        for (i,effect) in graphics.iter().enumerate() {
            assert_eq!(effect.position,[point[0] as i32+if right {15}else{-15},300,height-10]);
            assert_eq!(effect.right,right);assert_eq!(effect.animation.rotation,rotation);
            let reference=effect.reference.context("HeadShot reference missing")?;
            assert_eq!(reference.object,GraphicObject::Network([0x111,11]));assert_eq!(reference.before,i==0);
        }
        assert_eq!(graphics[0].follow_offset,None);assert_eq!(graphics[1].follow_offset,None);
    }}
    Ok(())
}

/// 输入、资源、判交及实际 HP 和反馈链共用同一执行器，技能只提供原索引和原声音断言。
fn melee_player_hit(skill:u8,sound:&str,distance:f32) -> Result<()> {
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=dnf_pvf::Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let rules=dnf_game::combat::damage::DamageRules::load(&pvf)?;
    for job in [2,5] {
        for right in [false,true] {
            let mut a=PlayerCharacter::load_job(&pvf,job,[300.,300.,0.],0,0,60,1)?;
            let mut b=PlayerCharacter::load_job(&pvf,0,[if right {300.+distance} else {300.-distance},300.,0.],0,0,60,0)?;
            a.runtime.network_identity=Some([0x111,10000]);b.runtime.network_identity=Some([0x111,11]);
            a.runtime.damage.clock=||0;b.runtime.damage.clock=||0;
            a.skill_environment.modifier.ai=Some(Default::default());
            a.install_skills(&pvf,&[[skill,20]])?;
            a.runtime.skill_input.entries[0]=Some(i32::from(skill));
            a.runtime.resources.facing=if right {MovementDirection::Right} else {MovementDirection::Left};
            a.update(0,&Default::default(),None)?;b.update(0,&Default::default(),None)?;
            let mut keys=dnf_game::input::BindingInputContext::default();
            keys.primary.set_key(a.skill_environment.bindings.shortcuts[0],true);
            let held=a.skill_environment.bindings.sample(&mut keys,&mut a.runtime,true);
            a.update(1,&held,None)?;a.apply_local_notifications()?;
            let hp=b.runtime.hp.value;
            let mut accepted=None;
            let mut clock:fn()->u32=||0;
            let mut stuck=-1;
            for now in (1..=1001).step_by(10) {
                a.update(now,&Default::default(),None)?;
                a.apply_local_notifications()?;
                if let Some(packet)=attempt_player_hit(&mut a,&mut b,None,None,[100,0],
                    HitTiming {last_hit:None,last_stuck:&mut stuck,clock:&mut clock})? {
                    assert!(!packet.stuck,"job {job} right {right}");
                    let received=receive_attack_hit(&packet,&mut a,&mut b,&rules,None)?;
                    assert!(received.received);
                    assert!(received.effect.is_some());
                    accepted=Some(packet);
                    break;
                }
            }
            let packet=accepted.context("melee never contacted the actual player ANI")?;
            assert_eq!(packet.attacker,[0x111,10000]);assert_eq!(packet.target,[0x111,11]);
            assert!(b.runtime.hp.value<hp,"job {job} right {right}");
            assert!(a.runtime.resources.outputs.iter().chain(&b.runtime.resources.outputs)
                .any(|o|matches!(o,ActionOutput::SoundResource(tag) if tag==sound)));
            assert!(b.runtime.pending_request().is_some());
            assert!(attempt_player_hit(&mut a,&mut b,None,None,[100,0],
                HitTiming {last_hit:None,last_stuck:&mut stuck,clock:&mut clock})?.is_none());
        }
    }
    Ok(())
}

/// 光电鳗从真实快捷键、准备、蓄力松键到三份完整PTL；玩家命中在六回调中暂改反应并最终恢复。
#[test]
fn noirpera_apc_fluorescent_player_hit()->Result<()> {
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=dnf_pvf::Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let rules=dnf_game::combat::damage::DamageRules::load(&pvf)?;
    for right in [false,true] {
        let mut a=PlayerCharacter::load_job(&pvf,3,[300.,300.,0.],0,0,60,1)?;
        let mut b=PlayerCharacter::load_job(&pvf,0,[300.,300.,0.],0,0,60,0)?;
        a.runtime.network_identity=Some([0x111,10000]);b.runtime.network_identity=Some([0x111,11]);
        a.runtime.damage.clock=||0;b.runtime.damage.clock=||0;
        a.skill_environment.modifier.ai=Some(Default::default());
        a.install_skills(&pvf,&[[17,20]])?;a.runtime.skill_input.entries[0]=Some(17);
        a.runtime.resources.facing=if right {MovementDirection::Right}else{MovementDirection::Left};
        a.update(0,&Default::default(),None)?;b.update(0,&Default::default(),None)?;
        let hp=b.runtime.hp.value;let mut clock:fn()->u32=||0;let mut last_stuck=-1;let mut hit=false;
        let mut keys=dnf_game::input::BindingInputContext::default();
        let shortcut=a.skill_environment.bindings.shortcuts[0];
        for now in (1..2001).step_by(10) {
            keys.primary.set_key(shortcut,now<801);
            let held=a.skill_environment.bindings.sample(&mut keys,&mut a.runtime,true);
            a.update(now,&held,None)?;a.apply_local_notifications()?;b.update(now,&Default::default(),None)?;
            let mut objects=std::mem::take(&mut a.objects.instances);
            if objects.is_empty() {continue;}
            assert_eq!(objects.len(),3);
            assert!(objects.iter().all(|o|o.definition.index==23010 && o.particle.is_some()));
            let before=objects[0].attack.as_ref().unwrap().damage_reaction;
            let packet=attempt_player_hit(&mut a,&mut b,objects.first_mut(),None,[100,0],
                HitTiming{last_hit:None,last_stuck:&mut last_stuck,clock:&mut clock})?;
            if let Some(packet)=packet {
                assert!(!packet.stuck);
                let result=receive_attack_hit(&packet,&mut a,&mut b,&rules,objects.first_mut())?;
                assert!(result.received);assert_eq!(result.callbacks.len(),6);
                assert_eq!(objects[0].attack.as_ref().unwrap().damage_reaction,before);
                assert!(b.runtime.hp.value<hp);
                b.apply_local_notifications()?;
                assert_eq!(b.runtime.action.damage_phase,dnf_game::character::state::DamagePhase::Impact);
                hit=true;
            }
            a.objects.instances=objects;
            if hit {break;}
        }
        assert!(hit,"fluorescent failed to contact actual player animation facing{right}");
    }
    Ok(())
}
