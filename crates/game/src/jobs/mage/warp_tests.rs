//! 原734690逐点移动与两份19通知经真实输入、费用及状态入口核对。
use super::warp::destination;
use crate::{character::{StateRequest,movement::MovementDirection as D,state::CharacterState},jobs::player::PlayerCharacter};
use anyhow::{Context,Result};
use dnf_pvf::Archive;
use serde_json::Value;

/// 固定同版CPU记录，保留每个已检查的地图坐标，禁止用本实现生成期待值。
fn evidence()->Result<Value>{Ok(serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),"/../../docs/pvf-script/evidence/noirpera-mage-native.json"))?)?)}
/// 原方向四停止，两个轴仍各自保留输入方向。
fn direction(v:&Value)->D{match v.as_i64().unwrap(){0=>D::Left,1=>D::Right,2=>D::Up,3=>D::Down,4=>D::Stopped,_=>panic!("invalid native direction")}}
/// 原144组包含MP门，本测试对成功入口逐个核对真实逐点调用与最终六项状态向量。
#[test]
fn noirpera_mage_warp_destination()->Result<()> {
    for row in evidence()?["warp_use"].as_array().unwrap().iter().filter(|v|!v["states"].as_array().unwrap().is_empty()) {
        let mut visited=Vec::new();let blocked=!row["blocked"].is_null();
        let end=destination([300,230],[direction(&row["direction"][0]),direction(&row["direction"][1])],if row["right"].as_bool().unwrap(){D::Right}else{D::Left},300,|p|{visited.push(p);!blocked||p[0]<=450});
        let state=&row["states"][0];let native=state["arguments"].as_array().unwrap();
        assert_eq!(end,[native[1].as_i64().unwrap() as i32,native[2].as_i64().unwrap() as i32],"{row}");
        assert_eq!(serde_json::to_value(visited)?,row["visited"],"{row}");
    }Ok(())
}
/// 真实快捷键在受击动作中两次提交公共费用，收19才开始冷却；半份MP只保留第一份已提交费用。
#[test]
fn noirpera_mage_warp_input_cost()->Result<()> {
    use crate::character::player_skill_environment::PlayerSkillOutput;
    let a=Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    for initial in [0,33,34,67,68,1000] {
        let mut p=PlayerCharacter::load_job(&a,3,[300.,230.,50.],4,0,60,1)?;p.install_skills(&a,&[[3,10]])?;
        p.runtime.network_identity=Some([0x111,7]);p.usage.mp.value=initial;
        p.receive_state(&StateRequest{state:CharacterState::Knockback,arguments:vec![4,100,0,0,1000],priority:3,sent:true})?;
        let slot=p.runtime.skill_input.entries.iter().position(|s|*s==Some(3)).context("missing Warp binding")?;p.runtime.skill_input.entries.swap(slot,0);
        let mut devices=crate::input::BindingInputContext::default();devices.primary.set_key(p.skill_environment.bindings.shortcuts[0],true);
        let held=p.skill_environment.bindings.sample(&mut devices,&mut p.runtime,true);p.update(10,&held,None)?;
        let uses=p.skill_environment.outputs.iter().filter_map(|o|if let PlayerSkillOutput::Used(n)=o{Some(n)}else{None}).collect::<Vec<_>>();
        let row=evidence()?["warp_use"].as_array().unwrap().iter().find(|v|v["initial_mp"]==initial && v["right"]==true && v["blocked"].is_null() && v["direction"]==serde_json::json!([4,4])).unwrap().clone();
        assert_eq!(p.usage.mp.value,row["mp"].as_i64().unwrap() as i32,"{row}");assert_eq!(uses.len(),row["peers"].as_array().unwrap().len(),"{row}");
        assert_eq!(p.runtime.skills.skills[&3].cool_time_duration_ms,0);
        let state=p.runtime.pending_request();
        assert_eq!(state.is_some_and(|r|r.state==CharacterState::for_job(super::MageState::WarpOnDamage)),initial>=68,"{row}");
        if initial<68 {continue;}
        let arguments=p.runtime.pending_request().unwrap().arguments.clone();
        p.apply_local_notifications()?;
        assert_eq!(p.runtime.action.state,CharacterState::for_job(super::MageState::WarpOnDamage));assert_eq!(p.runtime.position(),[arguments[1],arguments[2],0]);
        assert!(!p.runtime.damage_box_enabled);assert_eq!(p.objects.instances.len(),1);assert_eq!(p.objects.instances[0].definition.index,23001);
        assert_eq!(p.runtime.skills.skills[&3].cool_time_duration_ms,21000);assert_eq!(p.runtime.skills.skills[&3].cool_time_end_ms,21010);
        p.update(509,&Default::default(),None)?;assert!(!p.runtime.damage_box_enabled);
        p.update(510,&Default::default(),None)?;assert!(p.runtime.damage_box_enabled);assert_eq!(p.runtime.action.state,CharacterState::for_job(super::MageState::WarpOnDamage));
        p.update(560,&Default::default(),None)?;p.apply_local_notifications()?;assert_eq!(p.runtime.action.state,CharacterState::Standing);
    }Ok(())
}

/// 5A1D70 触发替身草人不消耗手动输入的第一笔费用，也不因同次受击重复检查。
#[test]
fn equipment_warp_on_hit() -> Result<()> {
    use crate::character::player_skill_environment::PlayerSkillOutput;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut p = PlayerCharacter::load_job(&a, 3, [300., 230., 50.], 4, 0, 60, 1)?;
    p.install_skills(&a, &[[3, 10]])?;
    p.runtime.network_identity = Some([0x111, 7]);
    p.usage.mp.value = 1000;
    p.runtime.resources.worn_ids[9] = 33636;
    p.receive_state(&StateRequest {
        state: CharacterState::Knockback,
        arguments: vec![4, 100, 0, 0, 1000],
        priority: 3,
        sent: true,
    })?;
    p.runtime.damage.clock = || 0;
    p.runtime.damage.random.borrow_mut().seed = (0..200000)
        .find(|&seed| {
            let mut rng = crate::random::SeededRandom { seed };
            rng.next_value() % 100 < 3
        })
        .unwrap();
    p.update(10, &Default::default(), None)?;
    assert_eq!(
        p.skill_environment
            .outputs
            .iter()
            .filter(|o| matches!(o, PlayerSkillOutput::Used(_)))
            .count(),
        1
    );
    assert_eq!(p.usage.mp.value, 966);
    p.apply_local_notifications()?;
    assert_eq!(
        p.runtime.action.state,
        CharacterState::for_job(super::MageState::WarpOnDamage)
    );
    assert_eq!(p.objects.instances[0].definition.index, 23001);
    Ok(())
}
