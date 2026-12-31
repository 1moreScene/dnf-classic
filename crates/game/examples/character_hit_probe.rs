//! 实际双角色的公共命中、HP 和死亡组合验证；不创建窗口，不替代原指令比较。
use anyhow::Result;
use dnf_game::{
    character::{StateRequest, state::CharacterState},
    combat::{
        character_hit::receive_initial_character_hit, damage::DamageRules,
        defense_response::DefenseAppendage,
    },
    jobs::swordman::runtime::SwordmanCharacter,
};
use dnf_protocol::peer::{HitPacket, HpPacket};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::BTreeSet,
    io::{self, Read},
    rc::Rc,
};

#[derive(Deserialize)]
struct Case {
    stuck: bool,
    controlling: bool,
    protected: bool,
    armor: bool,
    guard: Option<i32>,
    hp: Option<i32>,
    absolute_damage: Option<i32>,
    ignore_armor: Option<i32>,
    advance_ms: i32,
}
struct Observer(Rc<RefCell<Vec<i32>>>);
impl DefenseAppendage for Observer {
    /// 活动效果只观察真实查询时刻，不改写生产结果。
    fn active(&self) -> bool {
        true
    }
    /// 每次查询看到独立初始化的一百百分比。
    fn receive_defense(&mut self, _attacker: u32, percent: &mut i32) -> Result<i32> {
        self.0.borrow_mut().push(*percent);
        Ok(0)
    }
}

/// 固定时钟是测试刺激，运行对象继续调用原公共随机入口。
fn clock() -> u32 {
    1234
}

/// 每个样本读取同一活动实例，记录动作主体、冻结状态及实际 HP 输出。
fn snapshot(actor: &SwordmanCharacter) -> Value {
    let base = &actor.runtime;
    json!({"hp":base.hp,"state":base.action.state.native_code(),"phase":base.action.damage_phase.native_code(),
        "pending":base.queue.pending.as_ref().map(|v|json!({"state":v.state.native_code(),"arguments":v.arguments})),
        "motion":base.resources.motions.current_path(),"frame":base.resources.motions.motion_snapshot().map(|v|v.frame),
        "paused":base.resources.motions.getCurrentAnimation().is_some_and(|(_,clock)|clock.IsPause()),
        "hit_enabled":base.hit_enabled,"attack_enabled":base.attack_enabled,
        "position":base.physics.axes.map(|v|v.position),"velocity":base.physics.axes.map(|v|v.velocity),
        "hp_outputs":base.hp_outputs,"death_outputs":base.death_outputs})
}

/// 生产接收入口处理真实 ANI/ATK；显式改值只用于触发边界，不进入游戏默认配置。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let archive =
        dnf_pvf::Archive::open("dnf-client/Script.pvf", &dnf_pvf::KeyMaterial::default())?;
    let rules = DamageRules::load(&archive)?;
    let mut results = Vec::new();
    for case in cases {
        let mut source = SwordmanCharacter::load_initial(&archive, [0.; 3], 0, 0)?;
        let mut target = SwordmanCharacter::load_initial(&archive, [20., 0., 0.], 0, 0)?;
        source.runtime.network_identity = Some([1, 1]);
        target.runtime.network_identity = Some([2, 1]);
        source.runtime.damage.clock = clock;
        target.runtime.damage.clock = clock;
        source.runtime.damage.random = target.runtime.damage.random.clone();
        source.receive_state(&StateRequest {
            state: CharacterState::NormalAttack,
            arguments: vec![0],
            priority: 0,
            sent: false,
        })?;
        source.runtime.resources.motions.advance(0)?;
        if let Some(value) = case.absolute_damage {
            source.runtime.resources.motions.attack.absolute_damage = value;
        }
        if let Some(value) = case.ignore_armor {
            source.runtime.resources.motions.attack.ignore_super_armor = value;
        }
        if let Some(value) = case.hp {
            target.runtime.assign_hp(value, false);
        }
        target.runtime.hp_outputs.clear();
        target.runtime.controlling = case.controlling;
        target.runtime.defense.protected = case.protected;
        target.runtime.defense.super_armor = case.armor;
        target.swordman_mut()?.defense.guard_damage_percent = case.guard;
        let queries = Rc::new(RefCell::new(Vec::new()));
        target
            .runtime
            .defense
            .appendages
            .push(Some(Box::new(Observer(queries.clone()))));
        let before = snapshot(&target);
        let packet = HitPacket {
            attacker: [1, 1],
            target: [2, 1],
            contact_x_bits: 10f32.to_bits(),
            contact_remaining: [0, 0, 1, 1, 1],
            stuck: case.stuck,
            random_seed: 123,
        };
        let result = receive_initial_character_hit(
            &HitPacket::decode_body(&packet.encode_body())?,
            &mut source,
            &mut target,
            &rules,
        )?;
        let received = snapshot(&target);
        target.apply_local_notifications()?;
        let mut transitions = vec![snapshot(&target)];
        for now in (10..=case.advance_ms).step_by(10) {
            target.update(now, &BTreeSet::new(), None)?;
            target.apply_local_notifications()?;
            let sample = snapshot(&target);
            let last = transitions.last().expect("initial sample");
            if sample["state"] != last["state"] || sample["phase"] != last["phase"] {
                transitions.push(sample);
            }
        }
        // 接收 HP 通知写同一存储，但不反向产生请求或回显。
        let remote = HpPacket {
            identity: [2, 1],
            requested: 17,
            decrease: 0,
        };
        let mut remote_target = SwordmanCharacter::load_initial(&archive, [0.; 3], 0, 0)?;
        remote_target.runtime.network_identity = Some([2, 1]);
        remote_target.runtime.controlling = false;
        remote_target
            .runtime
            .receive_hp(&HpPacket::decode_body(&remote.encode_body())?)?;
        results.push(json!({"before":before,"received":received,"transitions":transitions,"final":snapshot(&target),"defense_queries":*queries.borrow(),
            "callbacks":result.callbacks,"damage":result.damage.map(|v|json!({"damage":v.damage,"critical":v.critical})),
            "remote":snapshot(&remote_target),"packet":remote.encode_body(),"source_paused":source.runtime.hit_pause.is_some()}));
    }
    println!("{}", json!(results));
    Ok(())
}
