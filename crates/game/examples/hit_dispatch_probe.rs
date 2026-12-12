//! 原完整命中通知入口的无窗口探针，使用实际方向、随机、接触框量化和协议消费者。
use anyhow::Result;
use dnf_game::{
    attack::AttackInfo,
    character::movement::MovementDirection,
    collision::CollisionBox,
    combat::{
        hit_direction::HitDirectionContext,
        hit_dispatch::{
            HitDispatchEnvironment, HitDispatchRequest, StuckAttackValues, StuckRecoveryState,
            dispatch_hit, quantize_hit_contact,
        },
    },
    random::{SeededRandom, next_time_random},
};
use dnf_protocol::peer::HitPacket;
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read};
#[derive(Deserialize)]
struct Case {
    request: HitDispatchRequest,
    direction: HitDirectionContext,
    target_facing: MovementDirection,
    weapon: bool,
    damage_bits: u32,
    absolute: i32,
    rate: f32,
    increase: bool,
    count: i32,
    owner: bool,
    passive: bool,
    prototype: bool,
    attacker_modifier: f32,
    target_modifier: f64,
    mode_a: bool,
    mode_b: bool,
    target_flags: u32,
    allowed: bool,
    hit_started: i32,
    same_previous: bool,
    actor_now: i32,
    stuck: StuckRecoveryState,
    global_seed: u32,
    ticks: Vec<u32>,
    deltas: [[f32; 6]; 2],
    identifiers: [[u16; 2]; 2],
}
struct Environment {
    data: Case,
    random: SeededRandom,
    clock_calls: usize,
    calls: Vec<Value>,
}
impl Environment {
    /// 明确的前置回调环境只按用例修改共享接触框，不负责判定是否命中或 STUCK。
    fn callback(
        &mut self,
        at: usize,
        attacker: u32,
        target: u32,
        contact: &mut CollisionBox,
        stuck: bool,
    ) {
        self.calls.push(json!([
            if at == 0 {
                "attacker_before"
            } else {
                "target_before"
            },
            attacker,
            target,
            stuck
        ]));
        for (value, delta) in contact
            .origin
            .iter_mut()
            .chain(contact.size.iter_mut())
            .zip(self.data.deltas[at])
        {
            *value += delta;
        }
    }
}
impl HitDispatchEnvironment for Environment {
    /// 两个附属碰撞对象分别归属于同一个攻击或目标本体。
    fn collision_owner(&mut self, object: u32) -> Result<u32> {
        self.calls.push(json!(["owner", object]));
        Ok(if object == 1 || object == 3 { 1 } else { 2 })
    }
    /// 控制门是明确对象接口，不由测试按命中结果倒推。
    fn can_receive_hit(&mut self, target: u32, attacker: u32) -> Result<bool> {
        self.calls.push(json!(["can_receive", target, attacker]));
        Ok(self.data.allowed)
    }
    /// 原类型掩码检查。
    fn target_checks_stuck(&mut self, _target: u32) -> Result<bool> {
        Ok(self.data.target_flags & 0x11 == 0x11)
    }
    /// 原资料 +108/+110 的值。
    fn stuck_attack_values(&mut self, _attacker: u32) -> Result<StuckAttackValues> {
        Ok(StuckAttackValues {
            rate: self.data.rate,
            increase_by_hits: self.data.increase,
        })
    }
    /// 原历史容器大小由环境直接提供。
    fn hit_history_count(&mut self, _attacker: u32) -> Result<i32> {
        Ok(self.data.count)
    }
    /// 原 43E500 的 -1 初值返回十亿，其它值返回有符号时间差。
    fn since_target_hit_ms(&mut self, _target: u32) -> Result<i32> {
        Ok(if self.data.hit_started == -1 {
            1_000_000_000
        } else {
            self.data.actor_now.wrapping_sub(self.data.hit_started)
        })
    }
    /// 当前攻击角色所有者与最近攻击者比较结果。
    fn same_previous_attacker(&mut self, _target: u32, _attacker: u32) -> Result<bool> {
        Ok(self.data.same_previous)
    }
    /// 使用真实共享背击消费者，不在分派器重写方向规则。
    fn is_back_attack(&mut self, _target: u32, _attacker: u32) -> Result<bool> {
        Ok(self.data.direction.is_back_attack(
            &AttackInfo {
                weapon_damage_apply: self.data.weapon,
                damage: f32::from_bits(self.data.damage_bits),
                absolute_damage: self.data.absolute,
                ..AttackInfo::default()
            },
            self.data.target_facing,
        ))
    }
    /// 角色所有者和被动原型是不同来源，缺失时保留零。
    fn attacker_stuck_modifier(&mut self, _attacker: u32) -> Result<f32> {
        Ok(
            if if self.data.passive {
                self.data.prototype
            } else {
                self.data.owner
            } {
                self.data.attacker_modifier
            } else {
                0.
            },
        )
    }
    /// 目标接口保留原 x87 返回精度；其内部属性链是本探针的明确输入。
    fn target_stuck_modifier(&mut self, _target: u32, _attacker: u32) -> Result<f64> {
        Ok(self.data.target_modifier)
    }
    /// 保留原两个全局模式门的短路结果。
    fn scale_stuck_modifiers(&mut self) -> bool {
        self.data.mode_a || self.data.mode_b
    }
    /// 使用真实 STUCK 时间消费者。
    fn since_target_stuck_ms(&mut self, _target: u32) -> Result<i32> {
        Ok(self.data.stuck.elapsed(self.data.actor_now))
    }
    /// 共享全局种子，每次抽取才读取下一份系统时间。
    fn random_value(&mut self) -> u32 {
        next_time_random(None, &mut self.random, &mut || {
            let value = self.data.ticks[self.clock_calls];
            self.clock_calls += 1;
            value
        })
    }
    /// 在实际回调之前保存目标本体时钟。
    fn record_target_stuck(&mut self, target: u32) -> Result<()> {
        self.calls.push(json!(["record_stuck", target]));
        self.data.stuck.record(self.data.actor_now);
        Ok(())
    }
    /// 原攻击方通知。
    fn before_attacker_hit(
        &mut self,
        attacker: u32,
        target: u32,
        contact: &mut CollisionBox,
        stuck: bool,
    ) -> Result<()> {
        self.callback(0, attacker, target, contact, stuck);
        Ok(())
    }
    /// 原受击方通知。
    fn before_target_hit(
        &mut self,
        target: u32,
        attacker: u32,
        contact: &mut CollisionBox,
        stuck: bool,
    ) -> Result<()> {
        self.callback(1, target, attacker, contact, stuck);
        Ok(())
    }
    /// 用实际协议编码/解码，并验证量化后的结构往返一致。
    fn send_hit(
        &mut self,
        attacker: u32,
        target: u32,
        contact: CollisionBox,
        stuck: bool,
        random_seed: u16,
    ) -> Result<()> {
        let (contact_x_bits, contact_remaining) = quantize_hit_contact(contact);
        let packet = HitPacket {
            attacker: self.data.identifiers[attacker as usize - 1],
            target: self.data.identifiers[target as usize - 1],
            contact_x_bits,
            contact_remaining,
            stuck,
            random_seed,
        };
        let body = packet.encode_body();
        anyhow::ensure!(
            HitPacket::decode_body(&body)? == packet,
            "hit body round trip"
        );
        self.calls.push(json!(["packet", body]));
        Ok(())
    }
}
/// 输出实际通知、共享随机最终状态、STUCK 时钟和原浮点率的位模式。
fn main() -> Result<()> {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text)?;
    let cases: Vec<Case> = serde_json::from_str(&text)?;
    let mut output = Vec::new();
    for data in cases {
        let request = data.request;
        let mut environment = Environment {
            random: SeededRandom {
                seed: data.global_seed,
            },
            data,
            clock_calls: 0,
            calls: Vec::new(),
        };
        let result = dispatch_hit(request, &mut environment)?;
        output.push(json!({"sent":result.sent,"stuck":result.stuck,"rate_bits":result.stuck_rate.map(f32::to_bits),"stuck_state":environment.data.stuck,"global_seed":environment.random.seed,"clock_calls":environment.clock_calls,"calls":environment.calls}));
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
