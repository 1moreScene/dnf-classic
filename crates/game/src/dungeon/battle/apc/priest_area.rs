//! 由 AIC 所列的原 KEY 经 APC 输入、控制端仲裁及投掷阶段生成 15h。
use super::*;
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, PassiveObjectHeader, USE_SKILL, UseSkillPacket};

/// 自选已登记的键序列以隔离随机决策。20407 的 skill:64 和 20612 的 S 分别验证两种原入口。
#[test]
fn priest_area_apc_keys() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(root.join("dnf-client/Script.pvf"), &Default::default())?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let values = dnf_pvf::monster::ai::OperatingValues::load(&pvf)?;
    let table = dnf_pvf::appearance::numbered_paths(&pvf.read("aicharacter/aicharacter.lst")?)?;
    let map = CNRDMap {
        tiles: vec![],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    let mut target = PlayerCharacter::load_job(&pvf, 0, [400., 300., 0.], 0, 0, 60, 0)?;
    target.runtime.network_identity = Some([0x111, 22]);
    for (index, name, skill, object) in [(20407, "punch", 64, 24003), (20612, "circle", 99, 24032)]
    {
        let path = relative("aicharacter/aicharacter.lst", &table[&index])?;
        let scripts = Arc::new(Scripts::load(&pvf, &values, &path, 0)?);
        let key = scripts
            .character
            .keys
            .iter()
            .position(|entry| entry.name == name)
            .context("missing priest KEY")?;
        let profile = &scripts.character.profile;
        assert!(profile.permits_object(object.into()));
        let original = profile
            .quick_skills
            .iter()
            .find(|entry| entry[0] == skill)
            .unwrap()[1];
        let info = MapMonster {
            prefix: 0,
            list_index: 0,
            monster_unique_id: 10000,
            monster_index: index.try_into()?,
            monster_level: profile.identity.level,
            monster_type: 5,
            is_box_monster: 0,
            box_index: 0,
        };
        let mut actor =
            Apc::from_scripts(&pvf, &catalog, &rules, scripts, info, [300, 300, 0], 100, 0)?;
        actor.setMaster(11, 11);
        actor.player.runtime.damage.clock = || 0;
        actor.player.update(0, &Default::default(), Some(&map))?;
        assert!(actor.player.runtime.skills.skills[&skill].level >= original);
        actor
            .ai
            .select(key as i32, 1)
            .context("unavailable priest KEY")?;
        let mut used = 0;
        let mut created = 0;
        for now in (1..3000).step_by(10) {
            actor.advance(Some(Target::Actor(&target)), &map, now, true)?;
            actor
                .player
                .objects
                .publish_creations(0, &mut actor.outgoing)?;
            for event in actor.outgoing.drain(..) {
                if event.opcode == USE_SKILL
                    && i32::from(UseSkillPacket::decode_body(&event.body)?.skill) == skill
                {
                    used += 1;
                }
                if event.opcode == CREATE_PASSIVE_OBJECT {
                    let header = PassiveObjectHeader::decode(&event.body)?;
                    if header.index == object {
                        assert!(!header.moving);
                        assert_eq!(header.owner, actor.player.runtime.network_identity);
                        created += 1;
                    }
                }
            }
            if created > 0 {
                break;
            }
        }
        assert_eq!((used, created), (1, 1), "APC {index} {name}");
    }
    Ok(())
}
