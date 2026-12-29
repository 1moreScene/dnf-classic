//! 女漫游的真实组队 05、15h 与 17h 收发。房间、角色明细和武器都从正式副本入口安装。
use super::*;
use dnf_game::{
    character::{attribute_record::AttributeRecord, movement::MovementDirection},
    jobs::gunner::GunnerState,
};
use dnf_protocol::{
    dungeon::Notification,
    party::Party,
    peer::{CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, PassiveObjectHeader, SET_STATE},
    player::{CharacterStats, PlayerData},
};

/// 两个不同的角色副本和本机房间。以实际队伍席号分配物件身份，不向观察者手工填充状态。
fn setup(skills: Vec<[u8; 2]>) -> Result<(Assets, DungeonScene, ActiveCharacter, ActiveCharacter)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for name in [
        "gunner-skill",
        "common-skill",
        "character-action",
        "dungeon-noirpera-apc",
        "dungeon-monster-actions",
        "dungeon-monster-objects",
        "dungeon-monsters",
        "dungeon-death-actions",
        "at_ranger",
        "at_ranger_sonic",
        "equipment-effect",
    ] {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    // 洛兰加载时已创建地图粒子。与其他枪手回放一样，在进房前固定测试时钟。
    assets.reset_replay_particles();
    let (mut room, local) =
        benchmark_room::setup_monsters(&mut assets, 0, 0, benchmark_room::LORIEN)?;
    let sender = 11;
    let party = Party {
        id: 1,
        title: 0,
        capacity: 4,
        members: [Some(local.actor_id), Some(sender), None, None],
        leader: 0,
    };
    let mut ch = room.view.character.clone();
    ch.level = 60;
    ch.job = 5;
    ch.growth = 0x11;
    ch.appearance = dnf_protocol::default_appearance(ch.job)?;
    let gun = ch
        .appearance
        .iter_mut()
        .find(|a| a.slot == 9)
        .context("missing Revolver")?;
    gun.item = 31090;
    gun.look = 31090;
    let mut details = benchmark_room::swordman_details(&assets, sender, 60)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, ch.job)?;
    details.stats =
        CharacterStats::new(AttributeRecord::for_level(&doc, 60, ch.grow_type())?.wire(100))?;
    details.skills = skills;
    details.equipment[0].id = 31090;
    details.equipment[0].look = 31090;
    details.equipment[0].durability = 1;
    let mut controller =
        ActiveCharacter::enter(assets.equipment()?, &assets.pvf, &ch, &details, 0)?;
    let data = PlayerData {
        details: vec![details],
        ..Default::default()
    };
    room.install_party(
        &mut assets,
        Some(party),
        local.actor_id,
        &[(sender, ch)].into(),
        &data,
        0,
    )?;
    room.await_finish()?;
    room.confirm(
        &assets,
        &MapCatalog::load(&assets.pvf)?,
        &Notification::FinishLoading.frame()?,
        0,
    )?;
    let mut at = room.world.ground_position([300, 340]);
    at[0] = room.world.collision_map().columns() as i32 * 8;
    room.world.follow_world(at);
    let peer = &mut room.others[0].active.player;
    let remote_id = peer
        .runtime
        .network_identity
        .context("missing team identity")?;
    assert!(!peer.runtime.controlling);
    let p = &mut controller.player;
    p.runtime.network_identity = Some(remote_id);
    p.runtime.controlling = true;
    p.runtime.physics.locally_controlled = true;
    p.objects.install_scene(remote_id, false, [].into());
    for player in [p, peer] {
        player.runtime.resources.facing = MovementDirection::Right;
        player.particles.set_effect_rate(2);
        assert!(
            player
                .runtime
                .teleport(room.world.collision_map(), [at[0], at[1], 0])
        );
    }
    Ok((assets, room, local, controller))
}

/// 只有队友收到原物件后才截取场景，复核观察者的真实合成结果。
fn screen(
    room: &DungeonScene,
    local: &ActiveCharacter,
    assets: &mut Assets,
    tag: &str,
) -> Result<()> {
    let mut font = crate::font::Font::new(assets.font()?)?;
    let mut scene = room.scene(assets, &mut font, local)?;
    let mut frame = crate::canvas::Canvas::desktop()?;
    assert_eq!((frame.width, frame.height), (854, 480));
    frame.begin_frame();
    scene.render_frame(assets, &mut font, &mut frame)?;
    frame.finish_frame();
    let mut full = crate::canvas::Canvas::desktop()?;
    scene.render(assets, &mut font, &mut full)?;
    assert!(frame.pixels == full.pixels, "party {tag}");
    if let Some(dir) = std::env::var_os("DNF_AT_RANGER_TOUCH_FRAMES").map(std::path::PathBuf::from)
    {
        std::fs::create_dir_all(&dir)?;
        full.save(&dir.join(format!("party-{tag}.png")))?;
    }
    Ok(())
}

/// 刺踢由正常 X 攻击衔接，观察者收到技能入口后只安装一个切割。
#[test]
fn at_ranger_cut_party() -> Result<()> {
    let (mut assets, mut room, mut local, mut controller) = setup(vec![[7, 5], [18, 1], [94, 3]])?;
    let sender = controller.actor_id;
    let p = &mut controller.player;
    let remote_id = p.runtime.network_identity.unwrap();
    p.runtime.skill_input.entries[0] = Some(7);
    let mut input = BindingInputContext::default();
    let mut events = Vec::new();
    let mut ops = Vec::new();
    let mut created = None;
    for now in (0..=700).step_by(10) {
        local
            .player
            .update(now, &Default::default(), Some(room.world.collision_map()))?;
        let bindings = &mut p.skill_environment.bindings;
        input.primary.set_key(bindings.keys[&5].key, now == 10);
        input.primary.set_key(bindings.shortcuts[0], now == 30);
        let keys = bindings.sample(&mut input, &mut p.runtime, true);
        p.update(now, &keys, Some(room.world.collision_map()))?;
        p.apply_notifications(Some(&mut events))?;
        p.objects.publish_creations(1, &mut events)?;
        p.objects.publish_removals(&mut events)?;
        for event in events.drain(..) {
            let op = event.opcode;
            if op == CREATE_PASSIVE_OBJECT {
                let h = PassiveObjectHeader::decode(&event.body)?;
                assert_eq!(h.index, 22265);
                assert_eq!(h.owner, Some(remote_id));
                assert!(created.is_none());
                assert!(room.others[0].active.player.objects.instances.is_empty());
                created = Some(event.clone());
            }
            let ok = room.receive(sender, event, &mut local, &assets.pvf)?;
            if matches!(op, SET_STATE | CREATE_PASSIVE_OBJECT | DESTROY_OBJECT) {
                assert!(ok, "message {op:x} t={now}");
                ops.push(op);
            }
            if op == CREATE_PASSIVE_OBJECT {
                let peer = &mut room.others[0].active.player;
                assert_eq!(
                    peer.runtime.action.state.job::<GunnerState>(),
                    Some(GunnerState::FastKnee)
                );
                assert_eq!(peer.objects.instances.len(), 1);
                let remote = &peer.objects.instances[0];
                let source = &p.objects.instances[0];
                assert_eq!(remote.network_identity(), source.network_identity());
                assert_eq!(remote.position(), source.position());
                assert_eq!(
                    remote.attack.as_ref().unwrap().damage_bonus,
                    source.attack.as_ref().unwrap().damage_bonus
                );
                screen(&room, &local, &mut assets, "cut")?;
                assert!(!room.receive(
                    sender,
                    created.as_ref().unwrap().clone(),
                    &mut local,
                    &assets.pvf
                )?);
            }
        }
        let peer = &mut room.others[0].active.player;
        peer.update(now, &Default::default(), Some(room.world.collision_map()))?;
        let mut echo = Vec::new();
        peer.objects.publish_creations(0, &mut echo)?;
        peer.objects.publish_removals(&mut echo)?;
        assert!(echo.is_empty());
    }
    assert!(
        ops.windows(3)
            .any(|v| v == [SET_STATE, SET_STATE, CREATE_PASSIVE_OBJECT]),
        "{ops:?}"
    );
    assert_eq!(ops.iter().filter(|&&op| op == DESTROY_OBJECT).count(), 1);
    assert!(room.others[0].active.player.objects.instances.is_empty());
    assert!(!room.receive(sender, created.unwrap(), &mut local, &assets.pvf)?);
    Ok(())
}

/// 同一房间入口接收觉醒变身、7 的两枚旋刃与 100 终结。只向控制者交付按键。
#[test]
fn at_ranger_touch_party_twin() -> Result<()> {
    use dnf_game::character::state::CharacterState;
    let (mut assets, mut room, mut local, mut controller) = setup(vec![[100, 1], [7, 5]])?;
    let sender = controller.actor_id;
    let p = &mut controller.player;
    p.runtime.skill_input.entries[0] = Some(100);
    p.runtime.skill_input.entries[1] = Some(7);
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 100,
            ..Default::default()
        });
    let mut input = BindingInputContext::default();
    let mut wire = Vec::new();
    let mut created = Vec::new();
    let mut presses = 0;
    let mut hawk_shown = false;
    let mut items = 0;
    for now in (0..=12000).step_by(10) {
        let map = room.world.collision_map();
        local.player.update(now, &Default::default(), Some(map))?;
        let peer = &mut room.others[0].active.player;
        peer.update(now, &Default::default(), Some(map))?;
        let ground = p.runtime.action.state == CharacterState::Standing && now > 0;
        let press = ground && presses < 3;
        let bindings = &mut p.skill_environment.bindings;
        input
            .primary
            .set_key(bindings.shortcuts[0], press && presses != 1);
        input
            .primary
            .set_key(bindings.shortcuts[1], press && presses == 1);
        let held = bindings.sample(&mut input, &mut p.runtime, true);
        p.update(now, &held, Some(map))?;
        p.apply_notifications(Some(&mut wire))?;
        if press {
            assert_eq!(
                p.runtime.action.state.job::<GunnerState>(),
                Some(
                    [
                        GunnerState::TwinStart,
                        GunnerState::TwinHawk,
                        GunnerState::TwinFinish
                    ][presses]
                )
            );
            presses += 1;
        }
        if p.skill_environment.inventory.take_request().is_some() {
            p.skill_environment.inventory.refresh(false);
            items += 1;
        }
        p.objects.publish_creations(1, &mut wire)?;
        p.objects.publish_removals(&mut wire)?;
        for event in wire.drain(..) {
            let op = event.opcode;
            if op == CREATE_PASSIVE_OBJECT {
                let h = PassiveObjectHeader::decode(&event.body)?;
                created.push(h.index);
                assert_eq!(h.owner, p.runtime.network_identity);
                assert!(room.receive(sender, event.clone(), &mut local, &assets.pvf)?);
                assert!(!room.receive(sender, event, &mut local, &assets.pvf)?);
            } else {
                let ok = room.receive(sender, event, &mut local, &assets.pvf)?;
                if op == SET_STATE {
                    assert!(ok, "state t={now}");
                }
            }
        }
        let peer = &mut room.others[0].active.player;
        assert_eq!(peer.runtime.action.state, p.runtime.action.state, "t={now}");
        assert_eq!(
            peer.runtime
                .common_skills
                .timed_statuses(now)
                .any(|(id, _, _)| id == 100),
            p.runtime
                .common_skills
                .timed_statuses(now)
                .any(|(id, _, _)| id == 100)
        );
        let mut echo = Vec::new();
        peer.objects.publish_creations(0, &mut echo)?;
        peer.objects.publish_removals(&mut echo)?;
        assert!(echo.is_empty());
        if press {
            screen(
                &room,
                &local,
                &mut assets,
                ["start", "hawk", "finish"][presses - 1],
            )?;
        }
        if created.len() == 2
            && room.others[0].active.player.objects.instances.len() == 2
            && !hawk_shown
        {
            screen(&room, &local, &mut assets, "throw")?;
            hawk_shown = true;
        }
        if presses == 3
            && p.runtime.action.state == CharacterState::Standing
            && room.others[0].active.player.objects.instances.is_empty()
            && p.objects.instances.is_empty()
        {
            break;
        }
    }
    assert!(hawk_shown);
    screen(&room, &local, &mut assets, "restored")?;
    assert_eq!(presses, 3);
    assert_eq!(items, 1);
    assert_eq!(created, [22273, 22274]);
    assert!(room.others[0].active.player.objects.instances.is_empty());
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    assert!(
        !p.runtime
            .common_skills
            .timed_statuses(p.runtime.resources.now_ms)
            .any(|(id, _, _)| id == 100)
    );
    Ok(())
}
