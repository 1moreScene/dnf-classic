//! 直接从原按键、状态请求和角色允许表核对两版枪械取消，并验证女枪双鹰回旋跨房间接枪资格。
use crate::{
    character::{StateRequest, input::LogicalKey, state::CharacterState},
    input::BindingInputContext,
    jobs::{
        gunner::{
            self, GunnerState,
            ranger::{FAST_SHOOT, TURNING_SHOOT},
            ranger_hawk::double,
        },
        player::PlayerCharacter,
    },
    world::CNRDMap,
};
use anyhow::{Context, Result};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, ObjectMessage, StationaryObjectPacket};
use dnf_pvf::Archive;

const OWNER: [u16; 2] = [0x111, 10000];
const HAWK: i32 = 51;
const SEAT: u8 = 2;
const CUBE_SLOT: u16 = 169;
const CUBE_ID: u32 = 3037;
const CUBES: u32 = 5;

/// 两个版本均从同一 PVF 加载原角色、枪械、动作和技能。
fn source() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 两席使用相同的角色身份和独立的请求队列，持有双鹰所需的无色小晶块。
fn actor(a: &Archive, job: u8, skills: &[[u8; 2]], peer: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [430., 300., 0.], 0, 0, 60, 1)?;
    p.runtime.network_identity = Some(OWNER);
    p.skill_environment.network_identity = Some(OWNER);
    p.runtime.controlling = !peer;
    p.runtime.physics.locally_controlled = !peer;
    p.objects.install_scene(OWNER, peer, [].into());
    p.install_skills(a, skills)?;
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: CUBE_SLOT,
            id: CUBE_ID,
            additional: CUBES,
            ..Default::default()
        });
    p.update(0, &Default::default(), None)?;
    p.apply_local_notifications()?;
    Ok(p)
}

/// 采样真实绑定，不提前应用状态通知，以便在原请求被改写前检查参数。
fn input(p: &mut PlayerCharacter, now: i32, slot: Option<usize>, attack: bool) -> Result<()> {
    let mut keys = BindingInputContext::default();
    let b = &mut p.skill_environment.bindings;
    if let Some(n) = slot {
        keys.primary.set_key(b.shortcuts[n], true);
    }
    keys.primary
        .set_key(b.keys[&(LogicalKey::Attack as i32)].key, attack);
    let held = b.sample(&mut keys, &mut p.runtime, true);
    p.update(now, &held, None)
}

/// 检查已学 84 时用 4 取消的实际允许位、按键请求、最终状态和扣费，未学时作为反例。
fn try_knee(p: &mut PlayerCharacter, time: i32, expect: bool) -> Result<()> {
    let knee = gunner::launch();
    assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
    assert_eq!(
        p.runtime.skills.skills[&knee.skill].IsCommandEnable(),
        expect
    );
    let mp = p.usage.mp.value;
    input(p, time, Some(1), false)?;
    let accepted = p
        .runtime
        .pending_request()
        .is_some_and(|r| r.state == knee.state && r.arguments.as_slice() == knee.arguments);
    assert_eq!(accepted, expect);
    p.apply_local_notifications()?;
    assert_eq!(p.runtime.action.state == knee.state, expect);
    if expect {
        assert!(p.usage.mp.value < mp);
    } else {
        assert_eq!(p.usage.mp.value, mp);
    }
    Ok(())
}

/// 等待拔枪末帧产生的同状态两参数请求。确认之后才是发射阶段，不能靠固定毫秒猜测。
fn enter_firing(p: &mut PlayerCharacter, expected_index: i32) -> Result<i32> {
    for time in (3..=1503).step_by(5) {
        input(p, time, None, false)?;
        let transition = p.runtime.pending_request().is_some_and(|r| {
            r.state == CharacterState::NormalAttack
                && matches!(r.arguments.as_slice(), [index, _] if *index == expected_index)
        });
        p.apply_local_notifications()?;
        assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
        if transition {
            return Ok(time);
        }
    }
    anyhow::bail!("没有到达发射阶段")
}

/// 每条射击都独立覆盖拔枪、发射和未中断收招后下一次普通攻击，不让成功的取消改变下一项前置。
#[test]
fn phase6_followup_gunner_shooting_cancel() -> Result<()> {
    let a = source()?;
    let knee = gunner::launch();
    for job in [2, 5] {
        for skill in [
            gunner::HEAD_SHOT,
            FAST_SHOOT,
            TURNING_SHOOT,
            gunner::LIFT_SHOT,
        ] {
            let index = i32::from(skill != FAST_SHOOT);
            for learned in [false, true] {
                let mut learned_skills = vec![[4, 5], [47, 5], [5, 3], [20, 1], [11, 1]];
                if learned {
                    learned_skills.push([knee.passive as u8, 1]);
                }
                for phase in ["draw", "fire", "next"] {
                    let mut p = actor(&a, job, &learned_skills, false)?;
                    p.runtime.skill_input.entries[0] = Some(skill);
                    p.runtime.skill_input.entries[1] = Some(knee.skill);
                    input(&mut p, 1, Some(0), false)?;
                    let req = p
                        .runtime
                        .pending_request()
                        .context("枪械技能没有请求动作")?;
                    assert_eq!(
                        req.state.job::<GunnerState>(),
                        Some(GunnerState::NormalAttackSkill)
                    );
                    assert_eq!(req.arguments, [index, skill]);
                    p.apply_local_notifications()?;
                    assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
                    let allowed = learned && skill == FAST_SHOOT;
                    assert_eq!(
                        p.runtime.skills.skills[&knee.skill].IsCommandEnable(),
                        allowed
                    );
                    input(&mut p, 2, None, false)?;
                    p.apply_local_notifications()?;
                    if phase == "draw" {
                        try_knee(&mut p, 3, allowed)?;
                    } else {
                        let t = enter_firing(&mut p, index)?;
                        assert_eq!(
                            p.runtime.skills.skills[&knee.skill].IsCommandEnable(),
                            allowed
                        );
                        if phase == "fire" {
                            try_knee(&mut p, t + 1, allowed)?;
                        } else {
                            let mut ended = None;
                            for now in (t + 1..=t + 3001).step_by(10) {
                                input(&mut p, now, None, false)?;
                                p.apply_local_notifications()?;
                                if p.runtime.action.state == CharacterState::Standing {
                                    ended = Some(now);
                                    break;
                                }
                            }
                            let now = ended.context("枪械技能未自然收招")?;
                            assert!(p.runtime.skills.skills[&knee.skill].IsCommandEnable());
                            input(&mut p, now + 10, None, true)?;
                            p.apply_local_notifications()?;
                            input(&mut p, now + 20, None, false)?;
                            p.apply_local_notifications()?;
                            try_knee(&mut p, now + 30, learned)?;
                        }
                    }
                    let enabled = if phase == "next" { learned } else { allowed };
                    println!(
                        "PROBE gunner_shoot job={job} skill={skill} phase={phase} learned={learned} cancel={enabled} charged={enabled}"
                    );
                }
            }
        }
    }
    Ok(())
}

/// 保留同帧 05 与 15 的发送次序，观察席通过正式收包入口创建双枪并接收状态。
fn hawk_frame(
    host: &mut PlayerCharacter,
    eye: &mut PlayerCharacter,
    map: &CNRDMap,
    now: i32,
    press: bool,
) -> Result<()> {
    input(host, now, press.then_some(0), false)?;
    eye.update(now, &Default::default(), None)?;
    let mut out = Vec::new();
    host.apply_notifications(Some(&mut out))?;
    host.objects.publish_creations(SEAT, &mut out)?;
    for msg in out {
        if msg.opcode == CREATE_PASSIVE_OBJECT {
            let packet = StationaryObjectPacket::<20>::decode_body(&msg.body)?;
            assert_eq!(packet.index, double::INDEX);
            assert!(eye.receive_skill_object(packet, SEAT, now)?);
        } else if let Some(packet) = ObjectMessage::decode(&msg, [0; 2], OWNER, |_| None)? {
            assert!(eye.receive_object(packet, SEAT, map, &mut None)?);
        }
    }
    Ok(())
}

/// 只计原双鹰物件，不把手部附层或其它房间对象算进发射次数。
fn hawks(p: &PlayerCharacter) -> usize {
    p.objects
        .instances
        .iter()
        .filter(|o| !o.dead && o.definition.index == u32::from(double::INDEX))
        .count()
}

/// 模拟 DELETE_ITEM 工作者取走唯一请求，按实发数量回写库存。观察席不应提交本地扣料。
fn settle_cubes(host: &mut PlayerCharacter, eye: &mut PlayerCharacter, before: u32) -> Result<u32> {
    assert!(eye.skill_environment.inventory.take_request().is_none());
    let bag = &mut host.skill_environment.inventory;
    assert!(!bag.can_submit());
    let rows = bag.take_request().context("缺少双鹰无色小晶块消费")?;
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!((row.slot, row.id), (CUBE_SLOT, CUBE_ID));
    assert!(row.amount > 0 && row.amount <= before);
    let remaining = before - row.amount;
    assert!(bag.take_request().is_none());
    bag.refresh(false);
    bag.observe(&dnf_protocol::inventory::Item {
        slot: row.slot,
        id: row.id,
        additional: remaining,
        ..Default::default()
    });
    assert!(bag.can_submit());
    Ok(remaining)
}

/// 已投出双枪时能接枪。换房期间分别中断待发和已投状态，旧 41[1] 不得通过，冷却结束后重投。
#[test]
fn phase6_followup_at_gunner_hawk_room() -> Result<()> {
    let a = source()?;
    let path = "map/lorien/s2.map";
    let map = CNRDMap::load(&a, path, &dnf_pvf::town::Map::parse(&a.read(path)?)?)?;
    let catch = StateRequest {
        state: double::state(),
        arguments: vec![1],
        priority: 3,
        sent: true,
    };
    for phase in ["catch", "windup", "flight"] {
        let mut host = actor(&a, 5, &[[51, 1], [4, 5]], false)?;
        let mut eye = actor(&a, 5, &[[51, 1], [4, 5]], true)?;
        for p in [&mut host, &mut eye] {
            let slot = p
                .runtime
                .skill_input
                .entries
                .iter()
                .position(|x| *x == Some(HAWK))
                .context("未学习双鹰回旋")?;
            p.runtime.skill_input.entries.swap(0, slot);
        }
        hawk_frame(&mut host, &mut eye, &map, 1, true)?;
        for p in [&host, &eye] {
            assert_eq!(p.runtime.action.state, double::state());
            assert_eq!(hawks(p), 0);
        }
        if phase != "windup" {
            hawk_frame(&mut host, &mut eye, &map, 901, false)?;
            for p in [&host, &eye] {
                assert_eq!(p.runtime.action.state, CharacterState::Standing);
                assert_eq!(hawks(p), 2);
            }
        }
        if phase == "catch" {
            for (seat, p) in [&mut host, &mut eye].into_iter().enumerate() {
                p.receive_state(&catch)?;
                assert_eq!(p.runtime.action.state, double::state());
                println!("PROBE gunner_hawk job=5 phase={phase} seat={seat} catch=true");
            }
            continue;
        }
        let now = if phase == "windup" { 11 } else { 911 };
        for (seat, p) in [&mut host, &mut eye].into_iter().enumerate() {
            p.leave_room_objects(now)?;
            p.place_in_scene(122, now, [410, 305])?;
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            assert_eq!(hawks(p), 0);
            assert!(
                p.effects
                    .animations
                    .iter()
                    .filter(|e| e.path.contains("/doublegunhawk/"))
                    .all(|e| !e.attached)
            );
            assert!(p.receive_state(&catch).is_err());
            println!(
                "PROBE gunner_hawk job=5 phase={phase} seat={seat} clean=true old_catch=false"
            );
        }
        let ready = now
            + host.runtime.skills.skills[&HAWK]
                .remaining_cool_time(now)
                .max(0)
            + 100;
        hawk_frame(&mut host, &mut eye, &map, ready, false)?;
        assert_eq!((hawks(&host), hawks(&eye)), (0, 0));
        // 换房和冷却结束不应冒充背包事务回执。第一次请求在途时，状态仍是缺料。
        assert_eq!(host.shortcut_status(HAWK, 0).reason, Some("materials"));
        let remaining = settle_cubes(&mut host, &mut eye, CUBES)?;
        assert_eq!(host.shortcut_status(HAWK, 0).reason, None);
        hawk_frame(&mut host, &mut eye, &map, ready + 10, true)?;
        assert_eq!(host.runtime.action.state, double::state());
        let after = settle_cubes(&mut host, &mut eye, remaining)?;
        assert_eq!(CUBES - remaining, remaining - after);
        println!(
            "PROBE gunner_hawk job=5 phase={phase} cubes={CUBES},{remaining},{after} pending_block=true"
        );
        hawk_frame(&mut host, &mut eye, &map, ready + 910, false)?;
        for (seat, p) in [&mut host, &mut eye].into_iter().enumerate() {
            assert_eq!(hawks(p), 2);
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            p.receive_state(&catch)?;
            println!("PROBE gunner_hawk job=5 phase={phase} seat={seat} reentry=2 new_catch=true");
        }
    }
    Ok(())
}
