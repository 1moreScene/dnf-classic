//! 同一组输入在六个职业分别执行。只经两版都存在的角色、投掷和状态接口核对结果。
use crate::{
    character::{
        StateRequest,
        casting::Casting,
        state::{CharacterState, DamagePhase},
    },
    global::skill::{GetAttackBonusRate, GetIntData, GetLevelData},
    input::BindingInputContext,
    jobs::{basic::BasicJob, common::QUICK, player::PlayerCharacter},
};
use anyhow::{Context, Result};
use dnf_protocol::{
    avatar::Cell,
    inventory::Item,
    peer::{CREATE_PASSIVE_OBJECT, THROW_MASTERY, ThrowMasteryPacket},
};
use dnf_pvf::Archive;

const DISK: Cell = Cell { slot: 3, id: 6001 };
const CANCEL: u8 = 171;
const MASTERY: u8 = 177;
const OWNER: [u16; 2] = [0x111, 10000];
const JOBS: [u8; 6] = [
    0,
    BasicJob::Fighter.native_code(),
    BasicJob::Gunner.native_code(),
    BasicJob::Mage.native_code(),
    BasicJob::Priest.native_code(),
    BasicJob::AtGunner.native_code(),
];

/// 按既有公共技能用例打开实际客户端档案。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 逐职业安装当前用例的技能，控制标记同时应用于角色、物理、技能消耗与物件世界。
fn actor(a: &Archive, job: u8, learned: &[[u8; 2]], local: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [300., 210., 0.], 0, 0, 60, 0)?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = local;
    p.runtime.physics.locally_controlled = local;
    p.skill_environment.controlling = local;
    p.objects.remote = !local;
    p.install_skills(a, learned)?;
    Ok(p)
}

/// 经过原 05 接收与动作确认入口，不直接赋值当前状态和取消许可。
fn enter(p: &mut PlayerCharacter, state: CharacterState, arguments: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: arguments.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 同一堆实际可投的飞盘，用库存入口保留槽位与数量限制。
fn stock(p: &mut PlayerCharacter) {
    p.skill_environment.inventory.observe(&Item {
        slot: DISK.slot,
        id: DISK.id,
        additional: 1,
        ..Default::default()
    });
}

/// 仅有本次投掷的一件存活物件，取得其实际攻击加成。
fn attack_bonus(p: &PlayerCharacter) -> Result<i32> {
    assert_eq!(p.objects.instances.len(), 1);
    let obj = &p.objects.instances[0];
    assert!(!obj.dead);
    Ok(obj.attack.as_ref().context("投掷物缺少 ATK")?.damage_bonus)
}

/// 4DC7D0、4E238A 与 944F0D。各职业分别从普攻确认 171，再实投并验证 177 的一次性交付。
#[test]
fn phase6_followup_common_throw() -> Result<()> {
    let a = archive()?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let item = catalog.1.stackables[&DISK.id]
        .projectile
        .as_deref()
        .context("缺少飞盘 STK")?;
    for job in JOBS {
        let mut denied = actor(&a, job, &[[MASTERY, 1]], true)?;
        stock(&mut denied);
        assert!(denied.can_throw_item());
        enter(&mut denied, CharacterState::NormalAttack, &[0])?;
        assert!(!denied.can_throw_item(), "职业 {job} 未学强制投掷");
        assert!(!denied.prepare_throw(&a, DISK, item)?);
        assert!(denied.runtime.pending_request().is_none());
        let skills = [[CANCEL, 1], [MASTERY, 1]];
        let mut p = actor(&a, job, &skills, true)?;
        let mut q = actor(&a, job, &skills, false)?;
        stock(&mut p);
        stock(&mut q);
        assert!(!q.prepare_throw(&a, DISK, item)?);
        enter(&mut p, CharacterState::NormalAttack, &[0])?;
        assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
        let cancel = p.runtime.common_skills.cancel_requested;
        assert_eq!(p.can_throw_item(), cancel, "职业 {job} 取消许可");
        assert!(cancel, "职业 {job} 普攻未产生强制投掷许可");
        assert!(p.prepare_throw(&a, DISK, item)?);
        assert!(!p.prepare_throw(&a, DISK, item)?);
        let request = p
            .runtime
            .pending_request()
            .context("缺少投掷动作请求")?
            .clone();
        assert_eq!(request.state, CharacterState::Casting);
        assert_eq!(request.arguments[2], DISK.id as i32);
        p.apply_local_notifications()?;
        assert!(p.release_throw().is_none());
        let charge = p
            .runtime
            .casting
            .context("缺少投掷准备")?
            .getThrowChargeTime();
        assert!(charge >= 0);
        p.runtime.resources.now_ms = charge;
        Casting::update(&mut p.runtime);
        p.apply_local_notifications()?;
        let mut release = None;
        // 1-2 动画各职业的出手帧不同，以实际动画推进到本次投掷可用的首个时刻。
        for dt in (0..=1000).step_by(5) {
            let now = charge + dt;
            p.runtime.resources.now_ms = now;
            p.runtime.resources.motions.advance(now)?;
            if let Some(cell) = p.release_throw() {
                assert_eq!(cell, DISK);
                release = Some(now);
                break;
            }
        }
        let now = release.with_context(|| format!("职业 {job} 未到达投掷出手"))?;
        assert!(p.release_throw().is_none());
        let before = p.usage.mp.value;
        let remote_mp = q.usage.mp.value;
        p.use_throw(&a, item, 0, now, false)?;
        let spent = before - p.usage.mp.value;
        assert!(spent > 0);
        let messages = p.objects.take_messages();
        let relevant: Vec<_> = messages
            .iter()
            .filter(|m| matches!(m.opcode, CREATE_PASSIVE_OBJECT | THROW_MASTERY))
            .collect();
        assert_eq!(
            relevant.iter().map(|m| m.opcode).collect::<Vec<_>>(),
            [CREATE_PASSIVE_OBJECT, THROW_MASTERY]
        );
        let create = &relevant[0].body;
        let bonus = ThrowMasteryPacket::decode_body(&relevant[1].body)?;
        let expected = GetAttackBonusRate(&p.runtime.skills.skills[&i32::from(MASTERY)], 0, None);
        assert_eq!(i32::from(bonus.bonus), expected);
        assert!(expected > 0);
        assert!(!q.receive_throw(&a, create, 0, now)?);
        q.use_throw(&a, item, 0, now, true)?;
        assert!(!q.receive_throw(&a, create, 1, now)?);
        assert!(q.objects.instances.is_empty());
        assert!(q.receive_throw(&a, create, 0, now)?);
        assert!(!q.receive_throw(&a, create, 0, now)?);
        let raw = attack_bonus(&q)?;
        assert!(!q.receive_throw_bonus(ThrowMasteryPacket {
            bonus: bonus.bonus + 1,
            ..bonus
        })?);
        assert!(!q.receive_throw_bonus(ThrowMasteryPacket {
            identity: [bonus.identity[0], bonus.identity[1] ^ 1],
            ..bonus
        })?);
        assert_eq!(attack_bonus(&q)?, raw);
        assert!(q.receive_throw_bonus(bonus)?);
        assert!(!q.receive_throw_bonus(bonus)?);
        assert_eq!(q.usage.mp.value, remote_mp);
        assert_eq!(attack_bonus(&q)?, raw + expected);
        assert_eq!(attack_bonus(&p)?, attack_bonus(&q)?);
        println!(
            "PROBE common job={job} skill={CANCEL} normal={cancel} args={:?} release={now} denied=true duplicate=false",
            request.arguments
        );
        println!(
            "PROBE common job={job} skill={MASTERY} cost={spent} raw={raw} bonus={expected} order=15,11 wrong_seat=false wrong_value=false wrong_id=false replay=false"
        );
    }
    Ok(())
}

/// 4E940B 分别验证本职业的 05 宽度、命令编号、控制与观察两端时钟和退出。
#[test]
fn phase6_followup_common_quick_state() -> Result<()> {
    let a = archive()?;
    for job in JOBS {
        for local in [true, false] {
            let mut p = actor(&a, job, &[[QUICK as u8, 1]], local)?;
            for args in [vec![], vec![QUICK, 0], vec![176]] {
                assert!(enter(&mut p, CharacterState::QuickStanding, &args).is_err());
                assert!(!p.skill_hold(QUICK).unwrap().active);
            }
            enter(&mut p, CharacterState::QuickStanding, &[QUICK])?;
            assert_eq!(p.runtime.action.state, CharacterState::QuickStanding);
            assert!(!p.runtime.damage_box_enabled);
            let initial = p.skill_hold(QUICK).unwrap();
            assert!(initial.active);
            assert_eq!(initial.progress, 0.);
            p.update(1, &Default::default(), None)?;
            let held = p.skill_hold(QUICK).unwrap();
            assert!(held.active && held.progress > 0.);
            enter(&mut p, CharacterState::Standing, &[])?;
            assert!(!p.skill_hold(QUICK).unwrap().active);
            println!(
                "PROBE common job={job} skill={QUICK} local={local} malformed=3 damage_box=false elapsed1={:08x} exit=true",
                held.progress.to_bits()
            );
        }
    }
    Ok(())
}

/// 从状态四恢复段按第一格快捷键进入受身，记录实际 05 和技能列限定的最短持键门。
#[test]
fn phase6_followup_common_quick_input() -> Result<()> {
    let a = archive()?;
    for job in JOBS {
        let mut p = actor(&a, job, &[[QUICK as u8, 1]], true)?;
        p.runtime.skill_input.entries.fill(None);
        p.runtime.skill_input.entries[0] = Some(QUICK);
        enter(
            &mut p,
            CharacterState::Damage,
            &[4, DamagePhase::Recovery.native_code(), 0, 0, 0],
        )?;
        assert_eq!(p.runtime.action.damage_phase, DamagePhase::Recovery);
        let s = &p.runtime.skills.skills[&QUICK];
        let min = GetIntData(s, 0, None);
        let max = GetLevelData(s, 0, s.level, None);
        assert!(min > 0 && max >= min);
        let mut input = BindingInputContext::default();
        let key = p.skill_environment.bindings.shortcuts[0];
        input.primary.set_key(key, true);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut input, &mut p.runtime, true);
        p.update(1, &held, None)?;
        let req = p
            .runtime
            .pending_request()
            .with_context(|| format!("职业 {job} 恢复段未产生受身请求"))?;
        assert_eq!(req.state, CharacterState::QuickStanding);
        assert_eq!(req.arguments, [QUICK]);
        p.apply_local_notifications()?;
        assert!(p.skill_hold(QUICK).unwrap().active);
        input.primary.set_key(key, false);
        let released = p
            .skill_environment
            .bindings
            .sample(&mut input, &mut p.runtime, true);
        p.update(min, &released, None)?;
        assert!(p.runtime.pending_request().is_none());
        assert!(p.skill_hold(QUICK).unwrap().active);
        p.update(min + 1, &released, None)?;
        assert_eq!(
            p.runtime.pending_request().map(|r| r.state),
            Some(CharacterState::Standing)
        );
        p.apply_local_notifications()?;
        assert!(!p.skill_hold(QUICK).unwrap().active);
        println!(
            "PROBE common job={job} skill={QUICK} recovery=true shortcut=0 min={min} max={max} release={}",
            min + 1
        );
    }
    Ok(())
}
