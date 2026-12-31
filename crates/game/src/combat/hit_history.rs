//! 原 4FEC00/4FC030/4FEC90 的命中历史；本体归属键与多次命中时钟键按原消费者分开。
use crate::global::attack::AddHitObject;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct HitHistory {
    pub objects: BTreeSet<u32>,
    pub repeat_times: BTreeMap<u32, i32>,
}
impl HitHistory {
    /// A137 4FEC00 最终攻击归属持有唯一历史，目标的直接归属和不同的本体各登记一次。
    #[allow(non_snake_case)]
    fn addHitObject(&mut self, target_owner: u32, target: u32) {
        AddHitObject(self, target_owner);
        if target_owner != target {
            AddHitObject(self, target);
        }
    }

    /// 当前副本角色的碰撞编号与普通命中入口一致。1 属于攻击方，角色从 2 开始。
    pub fn party_target(identity: [u16; 2]) -> u32 {
        u32::from(identity[1]) + 2
    }

    /// 原 4FD250 每次安装/重置攻击信息都经 +1AC → 43E6F0 清空两个容器，不比较资料指针。
    pub fn reset_for_attack(&mut self) {
        self.objects.clear();
        self.repeat_times.clear();
    }
    /// 原 4FEC90 使用原目标身份作时钟键；已有命中但没有时间记录时继续阻止。
    pub fn repeat_hit_blocked(&mut self, target: u32, already_hit: bool, now_ms: i32) -> bool {
        if !already_hit {
            self.repeat_times.insert(target, now_ms);
            return false;
        }
        if let Some(last) = self.repeat_times.get_mut(&target)
            && now_ms.wrapping_sub(*last) >= 1000
        {
            *last = now_ms;
            return false;
        }
        true
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct CollisionHitHistory {
    /// 原对象 +1D4 返回的碰撞归属对象；普通查询和写入均转交最终归属。
    pub owner: u32,
    pub history: HitHistory,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct CollisionHitHistories {
    pub objects: BTreeMap<u32, CollisionHitHistory>,
}
impl CollisionHitHistories {
    /// 建立已存在对象的归属关系，不为缺失对象补造自身归属。
    pub fn from_owners(owners: BTreeMap<u32, u32>) -> Result<Self> {
        let result = Self {
            objects: owners
                .into_iter()
                .map(|(id, owner)| {
                    (
                        id,
                        CollisionHitHistory {
                            owner,
                            history: HitHistory::default(),
                        },
                    )
                })
                .collect(),
        };
        for id in result.objects.keys() {
            result.resolved_owner(*id)?;
        }
        Ok(result)
    }
    /// 原递归转交依赖有效归属图；Rust 对生命周期错误显式诊断，防止悬空对象或循环调用。
    fn resolved_owner(&self, mut id: u32) -> Result<u32> {
        // 普通独立物件由自身持有历史，命中查询不必为每个候选碰撞对分配树节点。
        if self.objects.get(&id).is_some_and(|entry| entry.owner == id) {
            return Ok(id);
        }
        let mut visited = BTreeSet::new();
        loop {
            ensure!(visited.insert(id), "cyclic collision hit ownership");
            let owner = self
                .objects
                .get(&id)
                .context("missing collision hit owner")?
                .owner;
            if owner == id {
                return Ok(id);
            }
            id = owner;
        }
    }
    /// 原 4FC030 查询目标的直接 +1D4 值，而攻击方递归转交到最终归属对象。
    pub fn contains(&self, attacker: u32, target: Option<u32>) -> Result<bool> {
        let Some(target) = target else {
            return Ok(false);
        };
        let attacker = self.resolved_owner(attacker)?;
        let target = self
            .objects
            .get(&target)
            .context("missing hit target")?
            .owner;
        Ok(self.objects[&attacker].history.objects.contains(&target))
    }
    /// 原 4FEC00 记录目标的直接归属，并在不同于目标本体时额外保存目标本体身份。
    pub fn record(&mut self, attacker: u32, target: Option<u32>) -> Result<()> {
        let Some(target) = target else {
            return Ok(());
        };
        let attacker = self.resolved_owner(attacker)?;
        let target_owner = self
            .objects
            .get(&target)
            .context("missing hit target")?
            .owner;
        let history = &mut self
            .objects
            .get_mut(&attacker)
            .context("missing hit attacker")?
            .history;
        history.addHitObject(target_owner, target);
        Ok(())
    }
    /// 原时钟容器属于当前调用本体，不把重复命中时钟转交到普通命中历史的归属对象。
    pub fn repeat_hit_blocked(
        &mut self,
        attacker: u32,
        target: u32,
        already_hit: bool,
        now_ms: i32,
    ) -> Result<bool> {
        Ok(self
            .objects
            .get_mut(&attacker)
            .context("missing repeat-hit attacker")?
            .history
            .repeat_hit_blocked(target, already_hit, now_ms))
    }
    /// 原 +1AC 清除当前本体的两个容器；归属对象是否另行清除由实际安装调用决定。
    pub fn reset_for_attack(&mut self, object: u32) -> Result<()> {
        self.objects
            .get_mut(&object)
            .context("missing attack-reset object")?
            .history
            .reset_for_attack();
        Ok(())
    }
}
