//! 通知 91 的行只由频道建立。资源池推进和抽取顺序是项目规则，详见战场服务器记录。
use super::*;
use rand::{
    Rng,
    distr::{Distribution, weighted::WeightedIndex},
};

// 与 Combat::enter 的普通怪物首个编号一致。
pub(super) const FIRST_UID: u16 = 10000;

/// 一个等级档只读一次 DGN、MAP、能力档、MOB 权重和费用。房号与角色号始终分开。
pub(super) struct Difficulty {
    pub dungeon: u16,
    pub rules: WarRoomRules,
    pub script: DungeonScript,
    pub level: WarRoomLevel,
    pub fee: u32,
    pub minimum: usize,
    pub maximum: usize,
    positions: usize,
    weights: [WeightedIndex<u32>; 4],
}

impl Difficulty {
    /// B2987D 取 2000 加档号，反查战场 MAP 与 DGN 互相登记后才能列出。
    pub(super) fn load(
        archive: &dnf_pvf::Archive,
        maps: &dnf_game::dungeon::MapCatalog,
        area: &WarArea,
        index: u8,
        level: WarRoomLevel,
    ) -> Result<Self> {
        let id = 2000 + u16::from(index);
        let script = DungeonScript::load(archive, id.into())?;
        let rules = script.war_room_rules()?.context("未登记战场")?;
        ensure!(
            maps.war_map(id, &script)? == Some(rules.map),
            "战场地图归属错误"
        );
        let map = &maps.maps[&rules.map].map;
        let [min, max] = map.player_number.context("战场人数缺失")?;
        ensure!(min > 0 && min <= max && max <= 8, "战场人数越界");
        let positions = map.dungeon.monster_spawn_pos.len();
        ensure!(
            positions > 0 && positions <= usize::from(u8::MAX) + 1,
            "战场生成点越界"
        );
        let [a, b, c, d] = rules.spawn_weights(archive)?;
        let weights = [
            WeightedIndex::new(a)?,
            WeightedIndex::new(b)?,
            WeightedIndex::new(c)?,
            WeightedIndex::new(d)?,
        ];
        Ok(Self {
            dungeon: id,
            script,
            level,
            rules,
            positions,
            weights,
            fee: area.fee(index)?,
            minimum: min.try_into()?,
            maximum: max.try_into()?,
        })
    }

    /// B27B4B 先清零，B29632 进入 BattleSpawn 再加一。开局扣款前验证所有波次和 UID 范围。
    pub(super) fn waves(
        &self,
        rng: &mut impl Rng,
        mut next: u16,
    ) -> Result<(Vec<Vec<Spawn>>, u16)> {
        let r = &self.rules;
        let cost = *r.spawn_cost.iter().min().unwrap();
        ensure!(
            cost > 0 && r.spawn_step_max > 0 && r.battle_spawn_time > 0,
            "战场波次或消耗无效"
        );
        let bound: u64 = r
            .resource_pool
            .iter()
            .skip(1)
            .map(|&n| u64::from(n / cost))
            .sum();
        ensure!(bound <= u64::from(u16::MAX - FIRST_UID), "战场怪物数量越界");
        if bound > u64::from(u16::MAX - next) {
            next = FIRST_UID;
        }
        let mut waves = Vec::new();
        for step in 1..=usize::try_from(r.spawn_step_max)? {
            let mut rows = Vec::new();
            let mut elapsed = 0u64;
            let mut left = *r.resource_pool.get(step).context("战场生成阶段越界")?;
            let initial = left;
            while elapsed < u64::from(r.battle_spawn_time) {
                let allowed: [u32; 4] = std::array::from_fn(|i| {
                    if r.spawn_cost[i] <= left {
                        r.spawn_prob[i]
                    } else {
                        0
                    }
                });
                if allowed == [0; 4] {
                    break;
                }
                let kind = WeightedIndex::new(allowed)?.sample(rng);
                let sequence = self.weights[kind].sample(rng);
                let base = r
                    .base_interval
                    .checked_add(rng.random_range(0..=r.random_interval))
                    .context("战场生成间隔溢出")?;
                let interval = (base as f32 * r.interval_rate[kind]) as u32;
                ensure!(
                    interval > 0 && r.spawn_cost[kind] > 0,
                    "战场生成间隔或消耗为零"
                );
                rows.push(Spawn {
                    uid: next,
                    kind: kind.try_into()?,
                    level: self.level.basis,
                    sequence: sequence.try_into()?,
                    position: rng.random_range(0..self.positions).try_into()?,
                    interval: interval.try_into()?,
                });
                next += 1;
                left -= r.spawn_cost[kind];
                elapsed += u64::from(interval);
            }
            ensure!(left < initial, "战场资源池不足以生成任何怪物");
            waves.push(rows);
        }
        Ok((waves, next))
    }
}

/// 按已下发的整张表核对实际出场时间，命令 42 不能越过未到期或被上限挡住的怪物。
pub(super) struct Spawns {
    rows: Vec<Spawn>,
    active: BTreeMap<u16, Spawn>,
    cursor: usize,
    next: Instant,
    limit: usize,
}

impl Spawns {
    /// 首只可立即出场，后一只的间隔保存在前一行。
    pub(super) fn new(rows: Vec<Spawn>, start: Instant, limit: u8) -> Self {
        Self {
            rows,
            active: BTreeMap::new(),
            cursor: 0,
            next: start,
            limit: limit.into(),
        }
    }

    /// 无击杀时不轮询。收到报告时只展开在此刻之前可能出场的行，最多到同时在场上限。
    pub(super) fn active(&mut self, uid: u16, now: Instant) -> Option<Spawn> {
        while self.next <= now && self.active.len() < self.limit {
            let Some(&row) = self.rows.get(self.cursor) else {
                break;
            };
            self.active.insert(row.uid, row);
            self.cursor += 1;
            self.next += Duration::from_millis(row.interval.into());
        }
        self.active.get(&uid).copied()
    }

    /// 当波全部到期并已退场才能提前进入休战，未出场的后续行不计为清场。
    pub(super) fn cleared(&self) -> bool {
        self.cursor == self.rows.len() && self.active.is_empty()
    }

    /// 满场暂停不积累可一次性生成的名额，释放后从当前时刻重新计后继间隔。
    pub(super) fn retire(&mut self, uid: u16, now: Instant) {
        if self.active.len() == self.limit {
            self.next = self.next.max(now);
        }
        self.active.remove(&uid);
    }
}
