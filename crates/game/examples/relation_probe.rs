//! 敌我基础关系与活动附加效果遍历的比较入口；测试操作不作为游戏效果种类。
use anyhow::Result;
use dnf_game::combat::relation::{
    EnemyRelationContext, RelationAppendage, apply_enemy_relation_appendages,
};
use serde::Deserialize;
use std::io::{self, Read};

#[derive(Deserialize)]
struct Appendage {
    active: bool,
    operation: u8,
    #[serde(skip)]
    trace: Vec<(bool, bool)>,
}
impl RelationAppendage for Appendage {
    /// 测试提供原有效性 getter 的值，遍历由生产公共消费者负责。
    fn is_active(&self) -> bool {
        self.active
    }
    /// 独立测试效果通过原形状的虚接口接收同一结果，记录真实传入/传出位。
    fn modify_enemy_relation(&mut self, target: u32, enemy: &mut bool) {
        assert_eq!(target, 2);
        let before = *enemy;
        match self.operation {
            0 => {}
            1 => *enemy = false,
            2 => *enemy = true,
            3 => *enemy = !*enemy,
            _ => unreachable!("invalid test appendage operation"),
        }
        self.trace.push((before, *enemy));
    }
}
#[derive(Deserialize)]
struct Case {
    context: EnemyRelationContext,
    appendages: Vec<Option<Appendage>>,
}
/// 通过独立环境实现原虚回调，记录遍历序号和传入/传出位，不在生产代码添加测试效果。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let output: Vec<_> = cases
        .into_iter()
        .map(|mut case| {
            let enemy = case.context.is_enemy(|enemy| {
                apply_enemy_relation_appendages(&mut case.appendages, 2, enemy);
            });
            let trace: Vec<_> = case
                .appendages
                .into_iter()
                .enumerate()
                .flat_map(|(index, value)| {
                    value.into_iter().flat_map(move |value| {
                        value
                            .trace
                            .into_iter()
                            .map(move |(before, after)| (index, before, after))
                    })
                })
                .collect();
            serde_json::json!({"enemy":enemy,"trace":trace})
        })
        .collect();
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
