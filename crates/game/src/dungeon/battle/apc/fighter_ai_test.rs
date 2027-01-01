//! 原 AIC 自然选招与公共用技。末日风暴的双席夹具单独选择已登记的 KEY。
use super::*;

/// 使用原诺伊佩拉地图和三项已接入技能，区分自然选招、用技与命中事件的创建请求。
#[test]
fn noirpera_fighter_ai_natural_actions()->Result<()> {
    use dnf_protocol::peer::{USE_SKILL,UseSkillPacket};
    use crate::character::state::CharacterState;
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=crate::test_archive()?;
    let maps=MapCatalog::load(&pvf)?;let map=&maps.maps[&7106];
    let collision=CNRDMap::load(&pvf,&map.path,&map.map)?;
    let catalog=Catalog::load_runtime(&pvf)?;let rules=EquipmentRules::load(&pvf)?;
    let values=dnf_pvf::monster::ai::OperatingValues::load(&pvf)?;
    let mut results=Vec::new();
    for (index,folder,skill,state,cool,offset) in [
        (5606,"paul",80,51,vec![],100),
        (5606,"paul",58,34,vec![80,86],100),
        (5609,"patlabor",37,14,vec![],350),
        (5609,"patlabor",20,14,vec![37],350),
    ] {
        let path=format!("aicharacter/_weresist/fighter/{folder}/body.aic");
        let scripts=Arc::new(Scripts::load(&pvf,&values,&path,0)?);
        let info=MapMonster {prefix:0,list_index:0,monster_unique_id:10000,monster_index:index,
            monster_level:scripts.character.profile.identity.level,monster_type:5,is_box_monster:0,box_index:0};
        let mut actor=Apc::from_scripts(&pvf,&catalog,&rules,scripts,info,[300,300,0],100,0)?;
        actor.setMaster(11,11);actor.player.runtime.damage.clock=||0;
        actor.player.update(0,&Default::default(),Some(&collision))?;
        for id in &cool {
            actor.player.runtime.skills.start_cool_time(*id,crate::skill::CoolTimeRequest {level:-1,multiplier:1.,duration_override_ms:None,now_ms:0},
                Some(&mut actor.player.skill_environment.owner()))?;
            assert!(!actor.player.ai_can_use_skill(*id,1).unwrap());
        }
        let mut target=PlayerCharacter::load_job(&pvf,0,[300.+offset as f32,300.,0.],0,0,60,0)?;
        target.runtime.network_identity=Some([0x111,22]);
        let mut used_at=None;
        for now in (1..=5001).step_by(10) {
            actor.advance(Some(Target::Actor(&target)),&collision,now,true)?;
            let used=actor.outgoing.drain(..).filter(|p|p.opcode==USE_SKILL)
                .map(|p|UseSkillPacket::decode_body(&p.body)).collect::<Result<Vec<_>>>()?;
            if let Some(notification)=used.iter().find(|p|p.skill==skill) {
                assert!(notification.level>0);
                assert_eq!(actor.player.runtime.action.state.native_code(),state);
                assert_eq!(actor.player.runtime.action.current_attack_skill,i32::from(skill));
                used_at=Some(now);break;
            }
        }
        let now=used_at.context("natural AIC never used expected implemented Fighter skill")?;
        let mut creations=Vec::new();
        if skill==80 {
            // 原成功事件经过 Apc::event 的当前攻击号、按键冷却及 KEY 分派；这里不伪造子对象。
            actor.event(&target,actor.player.runtime.hp.value,false,true,now)?;
            actor.advance(Some(Target::Actor(&target)),&collision,now+1,true)?;
            creations.extend(actor.ai.creations.iter().map(|v|v.index));
            assert_eq!(creations,[8089]);
        }
        assert_ne!(actor.player.runtime.action.state,CharacterState::Dead);
        results.push(serde_json::json!({"index":index,"skill":skill,"state":state,"used_at":now,"cooling_other_skills":cool,
            "event_creation_requests":creations,"scope":"实际自然think→KEY→19/05；事件创建仅验收请求，物件与命中另测。"}));
    }
    std::fs::write(root.join("artifacts/noirpera/fighter-ai-natural-actions.json"),serde_json::to_vec_pretty(&results)?)?;
    Ok(())
}

/// 原房间迁移复用同一 APC，已生效霸体保留原期限；准备阶段迁移不得补发成功效果。
#[test]
fn noirpera_fighter_super_armor_actual_room()->Result<()> {
    use crate::character::{StateRequest,state::CharacterState};
    let pvf=crate::test_archive()?;
    let catalog=Catalog::load_runtime(&pvf)?;let rules=EquipmentRules::load(&pvf)?;
    let values=dnf_pvf::monster::ai::OperatingValues::load(&pvf)?;
    let path="aicharacter/_weresist/fighter/patlabor/body.aic";
    let scripts=Arc::new(Scripts::load(&pvf,&values,path,0)?);
    let info=MapMonster{prefix:0,list_index:0,monster_unique_id:10000,monster_index:5609,
        monster_level:scripts.character.profile.identity.level,monster_type:5,is_box_monster:0,box_index:0};
    let mut a=Apc::from_scripts(&pvf,&catalog,&rules,scripts,info,[300,300,0],100,0)?;
    a.setMaster(11,11);
    a.player.receive_state(&StateRequest{state:CharacterState::Buff,arguments:vec![20],priority:1,sent:false})?;
    let mut now=0;
    while a.player.runtime.action.state==CharacterState::Buff {
        now+=10;assert!(now<5000);a.player.update(now,&Default::default(),None)?;a.player.apply_local_notifications()?;
    }
    let r=&mut a.player.runtime;
    let skill=&r.skills.skills[&20];
    let duration=skill.level_data(0,skill.level,Some(&mut a.player.skill_environment));
    assert!(r.common_skills.active(20));
    let end=now+duration;
    a.enter_room(10001,now+100)?;
    assert!(a.player.runtime.common_skills.active(20));
    assert_eq!(a.player.runtime.resources.motions.object_damage_type(),None);
    a.player.update(now+101,&Default::default(),None)?;
    assert_eq!(a.player.runtime.resources.motions.object_damage_type(),Some(1));
    a.player.update(end-1,&Default::default(),None)?;
    assert!(a.player.runtime.common_skills.active(20));
    a.player.update(end,&Default::default(),None)?;
    assert!(!a.player.runtime.common_skills.active(20));
    // 同一真实 Apc::enter_room 路径在准备期取消 +2DB8，进入站立时不会错误安装新效果。
    a.player.receive_state(&StateRequest{state:CharacterState::Buff,arguments:vec![20],priority:1,sent:false})?;
    a.enter_room(10002,end+1)?;
    assert_eq!(a.player.runtime.action.state,CharacterState::Standing);
    assert!(!a.player.runtime.common_skills.active(20));
    Ok(())
}

impl Apc {
    /// 从原始 AIC 加载两个 5309，使用原装备、技能和注册的 gigantic 键。按第零席设置控制权。
    pub(crate) fn typhoon_pair(pvf: &Archive, target: &PlayerCharacter) -> Result<(Apc, Apc, i32)> {
        use dnf_protocol::peer::{USE_SKILL, UseSkillPacket};
        let catalog = Catalog::load_runtime(pvf)?;
        let rules = EquipmentRules::load(pvf)?;
        let values = dnf_pvf::monster::ai::OperatingValues::load(pvf)?;
        let table = dnf_pvf::appearance::numbered_paths(&pvf.read("aicharacter/aicharacter.lst")?)?;
        let path = relative("aicharacter/aicharacter.lst", &table[&5309])?;
        let scripts = Arc::new(Scripts::load(pvf, &values, &path, 0)?);
        let key = scripts
            .character
            .keys
            .iter()
            .position(|v| v.name == "gigantic")
            .context("missing gigantic KEY")?;
        let profile = &scripts.character.profile;
        assert_eq!(profile.quick_skills[key], [63, 1]);
        assert!(profile.permits_object(21017));
        let map = CNRDMap {
            original_gate_cells: Default::default(),
            tiles: vec![],
            extended_tiles: vec![],
            virtual_movable_area: vec![],
            passive_objects: vec![],
        };
        let make = |local| -> Result<Apc> {
            let info = MapMonster {
                prefix: 0,
                list_index: 0,
                monster_unique_id: 10001,
                monster_index: 5309,
                monster_level: profile.identity.level,
                monster_type: 5,
                is_box_monster: 0,
                box_index: 0,
            };
            let mut actor = Apc::from_scripts(
                pvf,
                &catalog,
                &rules,
                scripts.clone(),
                info,
                [400, 300, 0],
                0,
                0,
            )?;
            actor.setMaster(11, local);
            actor.player.runtime.damage.clock = || 0;
            actor.player.update(0, &Default::default(), Some(&map))?;
            Ok(actor)
        };
        let (mut p, q) = (make(11)?, make(22)?);
        p.ai.select(key as i32, 1)
            .context("unavailable gigantic KEY")?;
        for now in (1..401).step_by(10) {
            p.advance(Some(Target::Actor(target)), &map, now, true)?;
            if p.player.runtime.action.state.native_code() == 22 {
                assert!(p.outgoing.iter().any(|m| {
                    m.opcode == USE_SKILL
                        && UseSkillPacket::decode_body(&m.body)
                            .is_ok_and(|packet| packet.skill == 63)
                }));
                return Ok((p, q, now));
            }
        }
        anyhow::bail!("5309 KEY did not enter state 22")
    }
}
