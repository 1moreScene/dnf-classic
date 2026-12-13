//! 命中接收顺序与原分支的无窗口比较入口。
use anyhow::Result;
use dnf_game::{
    collision::CollisionBox,
    combat::hit_receive::{HitCallback, HitReceiveEnvironment, receive_hit},
};
use dnf_protocol::peer::HitPacket;
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read};
#[derive(Deserialize)]
struct Case {
    packet: HitPacket,
    present: [bool; 2],
    owners: [u32; 2],
    target_active: bool,
    character: Option<u32>,
    deltas: [f32; 6],
}
struct Environment {
    case: Case,
    calls: Vec<Value>,
    seed: i32,
}
impl HitReceiveEnvironment for Environment {
    /// 记录原对象查询以前已经恢复的种子。
    fn set_hit_seed(&mut self, seed: i32) {
        self.seed = seed;
    }
    /// 缺失对象仍记录两次真实查询。
    fn find_collision_object(&mut self, identity: [u16; 2]) -> Result<Option<u32>> {
        let index = usize::from(identity != self.case.packet.attacker);
        self.calls.push(json!(["find", identity]));
        Ok(self.case.present[index].then_some(index as u32 + 1))
    }
    /// 碰撞归属单独记录，不能用原标识替代归属。
    fn collision_owner(&mut self, object: u32) -> Result<u32> {
        self.calls.push(json!(["owner", object]));
        Ok(self.case.owners[object as usize - 1])
    }
    /// 修改同一接触框，后续回调必须观察此前的结果。
    fn hit_callback(
        &mut self,
        callback: HitCallback,
        receiver: u32,
        other: u32,
        contact: &mut CollisionBox,
        stuck: bool,
    ) -> Result<()> {
        let index = match callback {
            HitCallback::AttackerBefore => 0,
            HitCallback::TargetBefore => 1,
            HitCallback::Attacker => 2,
            HitCallback::Target => 3,
            HitCallback::AttackerAfter => 4,
            HitCallback::TargetAfter => 5,
        };
        self.calls.push(json!([
            "callback",
            callback.native_slot(),
            receiver,
            other,
            contact.origin[0].to_bits(),
            stuck
        ]));
        contact.origin[0] += self.case.deltas[index];
        Ok(())
    }
    /// 类型查询发生在六个回调以后。
    fn target_is_active(&mut self, target: u32) -> Result<bool> {
        self.calls.push(json!(["active", target]));
        Ok(self.case.target_active)
    }
    /// 目标效果通知与角色攻击效果保持分离。
    fn target_hit_effects(
        &mut self,
        target: u32,
        attacker: u32,
        _contact: &mut CollisionBox,
        stuck: bool,
    ) -> Result<()> {
        self.calls
            .push(json!(["target_effects", target, attacker, stuck]));
        Ok(())
    }
    /// 保留原重复角色归属读取。
    fn attacker_character(&mut self, attacker: u32) -> Result<Option<u32>> {
        self.calls.push(json!(["character", attacker]));
        Ok(self.case.character)
    }
    /// 攻击效果先于角色完成回调。
    fn character_hit_effects(
        &mut self,
        character: u32,
        attacker: u32,
        target: u32,
        _contact: &mut CollisionBox,
        stuck: bool,
    ) -> Result<()> {
        self.calls.push(json!([
            "character_effects",
            character,
            attacker,
            target,
            stuck
        ]));
        Ok(())
    }
    /// 原角色后续回调不能由接收层省略。
    fn character_hit_finished(
        &mut self,
        character: u32,
        attacker: u32,
        target: u32,
        _contact: &mut CollisionBox,
        stuck: bool,
    ) -> Result<()> {
        self.calls
            .push(json!(["finished", character, attacker, target, stuck]));
        Ok(())
    }
    /// 临时修正在全部通知完成以后清除。
    fn clear_attack_modifiers(&mut self, character: u32) -> Result<()> {
        self.calls.push(json!(["clear", character]));
        Ok(())
    }
}
/// 每例执行同一生产接收函数，不以探针决定回调顺序。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let output: Result<Vec<_>> = cases
        .into_iter()
        .map(|case| {
            let packet = case.packet.clone();
            let mut environment = Environment {
                case,
                calls: Vec::new(),
                seed: 0,
            };
            let received = receive_hit(&packet, &mut environment)?;
            Ok(json!({"received":received,"seed":environment.seed,"calls":environment.calls}))
        })
        .collect();
    println!("{}", serde_json::to_string(&output?)?);
    Ok(())
}
