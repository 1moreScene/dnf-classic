//! 606180 → 6CE4C0、6CEA00。观察者按网络号和对象号记录进入范围时的 MP。
use super::*;

#[derive(Default)]
pub(super) struct Mirror {
    initial: BTreeMap<Identity, (i32, [i32; 3])>,
    spent: Option<i32>,
}

impl PassiveObject {
    /// 6CEACC 严格小于半径才比较。基准只在第一次进入时写入，同一次遍历允许多人同时触发。
    pub(crate) fn mirror_sparks(
        &mut self,
        scene: &crate::action::Subject<'_>,
        local: bool,
    ) -> Vec<(Arc<ObjectDefinition>, [i32; 3], bool, i32)> {
        let mut shots = Vec::new();
        let factory::Class::MagicMirrorObserver(_, radius, child) = &self.definition.class else {
            return shots;
        };
        let origin = self.position();
        let Some(mirror) = &mut self.mirror else {
            return shots;
        };
        if self.dead || mirror.spent.is_some() {
            return shots;
        }
        for target in scene.enemies() {
            let (Some(identity), Some(mp)) = (target.network, target.mp) else {
                continue;
            };
            if crate::global::motion::GetDistanceObject(origin, target.position, false) >= *radius {
                continue;
            }
            let (initial, position) = mirror
                .initial
                .entry(identity)
                .or_insert((mp, target.position));
            *position = target.position;
            let initial = *initial;
            if local && initial > mp {
                shots.push((child.clone(), target.position, target.right, initial - mp));
                mirror.spent = Some(self.last);
            }
        }
        shots
    }

    /// 6CEBC5 的来源是观察者主人。接收端可比对距离和已登记的 MP 上限，不重复抽取受击目标。
    pub(crate) fn accept_mirror_spark(
        &mut self,
        pos: [i32; 3],
        amount: i32,
        now: i32,
    ) -> Option<Arc<ObjectDefinition>> {
        let factory::Class::MagicMirrorObserver(_, radius, child) = &self.definition.class else {
            return None;
        };
        if self.dead || amount <= 0 || crate::global::motion::GetDistanceObject(self.position(), pos, false) >= *radius {
            return None;
        }
        let mirror = self.mirror.as_mut()?;
        if mirror.spent.is_some_and(|at| at != now) {
            return None;
        }
        let key = mirror
            .initial
            .iter()
            .filter(|(_, (mp, _))| *mp >= amount)
            .min_by_key(|(_, (_, point))| crate::global::motion::GetDistanceObject(*point, pos, false))
            .map(|(id, _)| *id)?;
        mirror.initial.remove(&key);
        mirror.spent = Some(now);
        Some(child.clone())
    }
}
