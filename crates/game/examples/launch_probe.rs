//! 用生产职业动作、13h 命中回调与 05h 状态通知检查浮空。输入只描述场景与动作。
use anyhow::{Context, Result, ensure};
use dnf_game::{
    character::{
        StateRequest, attribute_record::AttributeRecord, attributes::CharacterAttributes,
        state::CharacterState,
    },
    combat::{character_hit::receive_attack_hit, damage::DamageRules},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::{HitPacket, HpDamagePacket, SET_STATE, SetStatePacket};
use dnf_pvf::{Archive, character::Document};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read};

#[derive(Deserialize)]
struct Case {
    job: u8,
    pvp: bool,
    state: i32,
    args: Vec<i32>,
    skill: Option<[u8; 2]>,
    target: Option<u8>,
    level: Option<i8>,
    prior_percent: Option<i32>,
    #[serde(default)]
    counter: bool,
    #[serde(default)]
    projectile: bool,
    // 只用于穷举反弹和忽略重量标记，真实技能用例不覆盖任何攻击字段。
    flags: Option<[i32; 2]>,
}

/// 使用当前 CHR 建立同等级角色。决斗场重装模式四的技能和天平属性。
fn player(
    pvf: &Archive,
    rules: &DamageRules,
    job: u8,
    id: u16,
    pvp: bool,
    skill: Option<[u8; 2]>,
    level: i8,
) -> Result<PlayerCharacter> {
    let x = if id == 1 { 430. } else { 474. };
    let mut p = PlayerCharacter::load_job(pvf, job, [x, 234., 0.], 0, 0, level, 0)?;
    p.runtime.network_identity = Some([1, id]);
    p.runtime.damage.clock = || 0;
    if let Some(row) = skill {
        p.install_skills(pvf, &[row])?;
    }
    if pvp {
        let table = rules
            .pvp_equalization
            .as_ref()
            .context("missing PVP table")?;
        p.install_pvp_skills(pvf, table, &[])?;
        let (_, doc) = Document::for_job(pvf, job)?;
        // 用与角色服务相同的 83 字节记录进房，另外核对资料过期时从 CHR 重建的分支。
        let raw = AttributeRecord::for_level(&doc, level, 0)?.wire(100);
        let stats = CharacterAttributes::from_pvp(&doc, level, 0, Some(&raw), table)?;
        let rebuilt = CharacterAttributes::from_pvp(&doc, level, 0, None, table)?;
        ensure!(
            stats.integer("[weight]")? == rebuilt.integer("[weight]")?,
            "weight mismatch"
        );
        p.apply_growth_attributes(stats)?;
        p.enter_pvp(pvf)?;
        p.runtime
            .assign_hp(p.runtime.attributes.integer("[hp max]")?, true);
    }
    Ok(p)
}

/// 用一次已知的前击回报进入浮空阶段，先让实际角色按 14h 刷新重力，再由下一击取值。
fn previous_hit(p: &mut PlayerCharacter, percent: i32, lift: i32) -> Result<()> {
    enter(p, 4, vec![0, 0, 1, 0, lift])?;
    let r = &mut p.runtime;
    let applied = r.attributes.integer("[hp max]")? * percent / 100;
    let report = HpDamagePacket {
        attacker: [1, 1],
        target: [1, 2],
        contact_x_bits: 0,
        contact_remaining: [0; 5],
        damage: applied,
        applied,
        hp: r.hp.value - applied,
        critical: false,
        additional: 0,
        response: 0,
    };
    r.assign_hp(report.hp, true);
    r.record_damage_report(HpDamagePacket::decode_body(&report.message().body)?)?;
    p.update(16, &Default::default(), None)
}

/// 角色动作从接收入口安装，攻击资料随真实动作切换。
fn enter(p: &mut PlayerCharacter, state: i32, arguments: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state: CharacterState::from_native(state),
        arguments,
        priority: 0,
        sent: true,
    })
}

/// 采样技能实际写入的 ATK、控制端下发的五个参数、受击入口速度以及远端回放。
fn sample(pvf: &Archive, rules: &DamageRules, q: Case) -> Result<Value> {
    let level = q.level.unwrap_or(60);
    let mut source = player(pvf, rules, q.job, 1, q.pvp, q.skill, level)?;
    enter(&mut source, q.state, q.args)?;
    let attack = if q.projectile {
        // 射击起手的本体 ATK 和实际子弹不同，等职业动作生成攻击对象后取样。
        ensure!(
            q.target.is_none() && q.flags.is_none(),
            "projectile sample only"
        );
        for now in (0..=2000).step_by(16) {
            source.update(now, &Default::default(), None)?;
            source.apply_state_notification(None)?;
            if source.objects.instances.iter().any(|o| o.attack.is_some()) {
                break;
            }
        }
        source
            .objects
            .instances
            .iter_mut()
            .find_map(|o| o.attack.as_mut())
            .context("missing projectile attack")?
    } else {
        &mut source.runtime.resources.motions.attack
    };
    if let Some([ignore, bounce]) = q.flags {
        attack.ignore_weight = ignore;
        attack.bounce = bounce;
    }
    let mut result = json!({
        "rank": q.skill.map(|[id,_]| source.runtime.skills.skills[&i32::from(id)].level),
        "weight": source.runtime.resources.attributes.weight,
        "lift": attack.lift_up, "push": attack.push_aside, "reaction": attack.damage_reaction,
        "ignore": attack.ignore_weight, "bounce": attack.bounce,
    });
    let Some(job) = q.target else {
        return Ok(result);
    };
    let mut victim = player(pvf, rules, job, 2, q.pvp, None, level)?;
    let lift = attack.lift_up;
    if let Some(percent) = q.prior_percent {
        previous_hit(&mut victim, percent, lift)?;
        let r = &victim.runtime;
        result["prior"] = json!({
            "maximum":r.attributes.integer("[hp max]")?, "damage":r.action.gravity_damage_total,
            "axis":r.physics.axes[2], "adjustment":r.resources.attributes.gravity.actor_adjustment,
        });
    }
    if q.counter {
        enter(&mut victim, 8, vec![0])?;
    }
    let hit = HitPacket {
        attacker: [1, 1],
        target: [1, 2],
        contact_x_bits: 474_f32.to_bits(),
        contact_remaining: [234, 0, 10, 10, 10],
        stuck: false,
        random_seed: 1,
    };
    let received = receive_attack_hit(&hit, &mut source, &mut victim, rules, None)?;
    ensure!(
        received.received && !victim.runtime.hp.dead,
        "invalid strike"
    );
    let seed = 87654321;
    victim.runtime.damage.random.borrow_mut().seed = seed;
    let mut out = Vec::new();
    victim.apply_state_notification(Some(&mut out))?;
    let msg = out
        .iter()
        .find(|m| m.opcode == SET_STATE)
        .context("missing 05h")?;
    let packet = SetStatePacket::decode_body(&msg.body)?;
    let mut peer = player(pvf, rules, job, 2, q.pvp, None, level)?;
    // 先在两个独立实例重演同一段受击历史。此处只投递下一击的 05h，04h 由双客户端另验。
    if let Some(percent) = q.prior_percent {
        previous_hit(&mut peer, percent, lift)?;
    }
    peer.runtime.controlling = false;
    peer.runtime.physics.locally_controlled = false;
    if q.counter {
        enter(&mut peer, 8, vec![0])?;
    }
    peer.runtime.damage.random.borrow_mut().seed = seed;
    enter(&mut peer, packet.state.into(), packet.arguments.clone())?;
    let r = &victim.runtime;
    result["target"] = json!({
        "counter":received.counter_attack, "weight":r.resources.attributes.weight,
        "state":packet.state, "args":packet.arguments, "seed":seed,
        "axis":r.physics.axes[2], "peer":peer.runtime.physics.axes[2],
        "saved":r.damage.saved_lift, "peer_saved":peer.runtime.damage.saved_lift,
    });
    Ok(result)
}

/// 一批用例共享只读归档和战斗参数，每次命中使用新的角色实例。
fn main() -> Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let pvf = Archive::open("dnf-client/Script.pvf", &Default::default())?;
    let rules = DamageRules::load(&pvf)?;
    let cases: Vec<Case> = serde_json::from_str(&input)?;
    let mut output = Vec::new();
    for (i, case) in cases.into_iter().enumerate() {
        output.push(sample(&pvf, &rules, case).with_context(|| format!("case {i}"))?);
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
