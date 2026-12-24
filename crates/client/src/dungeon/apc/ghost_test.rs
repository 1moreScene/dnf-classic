//! 用原 AIC 的技能和穿戴状态验证鬼剑士的职业物件经过房间与 APC 权限校验。
use super::*;
use dnf_game::{
    character::{StateRequest, state::CharacterState},
    jobs::swordman::state::SwordmanState,
};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, PassiveObjectHeader};

/// 沙影 1301 的卡洛一级和死亡墓碑六级分别走运动与静止创建，均须由当前控制席发送。
#[test]
fn ghost_apc_party_delivery() -> Result<()> {
    deliver(82, 20045)?;
    deliver(44, 20014)
}

/// 两端使用同样的职业状态，仅控制端按实际动作创建物件。
fn deliver(id: i32, expected: u16) -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut room, mut local) = equipment::tests::party_room(&mut assets, 10, 0)?;
    let (mut host, _) = equipment::tests::party_room(&mut assets, 9, 0)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    for scene in [&mut host, &mut room] {
        scene.combat.battle.monsters.clear();
        scene.fixture_apc(&mut assets, &maps, 1301, 0)?;
        let player = &mut scene.combat.battle.apcs[0].player;
        let skill = &player.runtime.skills.skills[&id];
        let modifier = &mut player.skill_environment.modifier;
        let prepare = skill.casting_time(modifier);
        let args = if id == 44 {
            vec![
                0,
                0,
                id,
                prepare,
                skill.level_data(1, skill.level, Some(modifier)),
                1,
                4,
                0,
            ]
        } else {
            vec![
                0,
                0,
                id,
                prepare,
                skill.static_data(0, Some(modifier)),
                0,
                4,
                4,
            ]
        };
        let mut states = vec![
            (CharacterState::Casting, args),
            (CharacterState::Casting, vec![1]),
        ];
        if id == 82 {
            states.push((CharacterState::Standing, vec![]));
            states.push((CharacterState::for_job(SwordmanState::Kalla), vec![0]));
        }
        for (state, arguments) in states {
            player.receive_state(&StateRequest {
                state,
                arguments,
                priority: 1,
                sent: true,
            })?;
        }
    }
    let pvf = &assets.pvf;
    let sender = host.fixture_controlled_apc()?;
    assert!(!room.combat.battle.apcs[0].player.runtime.controlling);
    for now in (10..=2000).step_by(10) {
        sender.update(now, &Default::default(), None)?;
        let mut out = vec![];
        sender.objects.publish_creations(0, &mut out)?;
        if let Some(msg) = out.into_iter().find(|m| m.opcode == CREATE_PASSIVE_OBJECT) {
            let header = PassiveObjectHeader::decode(&msg.body)?;
            assert_eq!(header.index, expected);
            assert_eq!(header.moving, id == 82);
            assert_eq!(header.owner, sender.runtime.network_identity);
            local.player.runtime.resources.now_ms = now;
            assert!(!room.receive(10, msg.clone(), &mut local, pvf)?);
            assert!(room.receive(9, msg.clone(), &mut local, pvf)?);
            assert!(!room.receive(9, msg, &mut local, pvf)?);
            let replica = &room.combat.battle.apcs[0].player.objects.instances;
            assert_eq!(replica.len(), 1);
            assert_eq!(replica[0].network_identity(), Some(header.identity));
            return Ok(());
        }
    }
    anyhow::bail!("沙影施放 {id} 时未产生 {expected}")
}
