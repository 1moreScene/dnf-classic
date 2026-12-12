//! 原命中资格入口的可替换对象环境，记录实际公共接口调用顺序。
use anyhow::Result;
use dnf_game::{
    collision::CollisionBox,
    combat::{
        hit_attempt::{AttackPermissions, HitAttempt, HitEnvironment, attempt_hit},
        hit_history::CollisionHitHistories,
    },
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read},
};

#[derive(Deserialize)]
struct Environment {
    controlled: BTreeSet<u32>,
    attack_owners: BTreeMap<u32, u32>,
    bypass_friend_filter: BTreeSet<u32>,
    enemy_results: Vec<bool>,
    contact: Option<CollisionBox>,
    defense_type: i32,
    #[serde(skip)]
    enemy_index: usize,
    #[serde(skip)]
    calls: Vec<serde_json::Value>,
}
impl HitEnvironment for Environment {
    /// 记录控制权的短路查询顺序。
    fn is_controlled(&mut self, object: u32) -> Result<bool> {
        self.calls.push(serde_json::json!(["controlled", object]));
        Ok(self.controlled.contains(&object))
    }
    /// 保留原目标在先的攻击归属查询顺序。
    fn attack_owner(&mut self, object: u32) -> Result<u32> {
        self.calls.push(serde_json::json!(["owner", object]));
        Ok(self.attack_owners[&object])
    }
    /// 目标直读字段不增加伪造的原虚接口调用。
    fn bypass_friend_filter(&self, target: u32) -> Result<bool> {
        Ok(self.bypass_friend_filter.contains(&target))
    }
    /// 用明确的可变化关系输入验证本入口不能缓存第一次关系查询。
    fn is_enemy(&mut self, attacker: u32, target: u32) -> Result<bool> {
        self.calls
            .push(serde_json::json!(["enemy", attacker, target]));
        let value = self.enemy_results[self.enemy_index.min(self.enemy_results.len() - 1)];
        self.enemy_index += 1;
        Ok(value)
    }
    /// 几何本身另有整函数比较，此处记录其作为命中链消费者的位置。
    fn intersect_hit(&mut self, attacker: u32, target: u32) -> Result<Option<CollisionBox>> {
        self.calls
            .push(serde_json::json!(["geometry", attacker, target]));
        Ok(self.contact)
    }
    /// 记录原百分比初值及本入口真正传递的碰撞归属对象。
    fn defense_response(&mut self, target: u32, attacker: u32, percent: i32) -> Result<i32> {
        self.calls
            .push(serde_json::json!(["defense", target, attacker, percent]));
        Ok(self.defense_type)
    }
    /// 只记录通知入口和原两个门标志，不冒充已完成实际 P2P 发送。
    fn dispatch_hit(
        &mut self,
        attacker: u32,
        target: u32,
        contact: CollisionBox,
        require_control: bool,
        check_stuck: bool,
    ) -> Result<()> {
        self.calls.push(serde_json::json!([
            "dispatch",
            attacker,
            target,
            contact,
            require_control,
            check_stuck
        ]));
        Ok(())
    }
}
#[derive(Deserialize)]
struct Case {
    owners: BTreeMap<u32, u32>,
    permissions: AttackPermissions,
    environment: Environment,
    requests: Vec<HitAttempt>,
}
/// 持有同一历史运行多个命中尝试，输出资格、几何、全部接口调用与两个实际历史。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let output:Result<Vec<_>>=cases.into_iter().map(|mut case| {
        let mut histories=CollisionHitHistories::from_owners(case.owners)?;let mut trace=Vec::new();
        for request in case.requests {
            let outcome=attempt_hit(case.permissions,request,&mut histories,&mut case.environment)?;
            trace.push(serde_json::json!({"outcome":outcome,"objects":histories.objects,"calls":std::mem::take(&mut case.environment.calls)}));
        }
        Ok(trace)
    }).collect();
    println!("{}", serde_json::to_string(&output?)?);
    Ok(())
}
