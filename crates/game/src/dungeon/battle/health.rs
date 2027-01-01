//! 通知 29 的等级、MOB 能力表、地下城难度与怪物最终生命。
use crate::numeric::truncate_i32;
use anyhow::{Context, Result, ensure};
use dnf_pvf::{
    monster::{BaseParameter, MonsterDocument, MonsterTables},
    town::dungeon::{DungeonScript, Parameter},
};

#[derive(Clone, Copy, Debug)]
pub struct MonsterDifficulty {
    /// 8ADB2B 从 dungeon.lst 反查，4BA8C6 用它选择地面粒子。
    pub(crate) dungeon_index: Option<u16>,
    /// 通知 28 给出的领主格。没有迷宫的场景不参与 504BE7 的坐标检查。
    pub(crate) boss_position: Option<[u8; 2]>,
    pub basis: i32,
    pub difficulty: u8,
    /// 43FBB0 读取死亡之塔类型，切图重置和怪物能力表共用。
    pub(in crate::dungeon) tower: bool,
    /// 战场由 DGN 的专用地图字段确定，不按地图编号区间推断。
    pub(in crate::dungeon) war_room: bool,
    revision: bool,
    bonus: Option<[f32; 13]>,
}

impl MonsterDifficulty {
    /// B29886 的指针按房间绑定。只在战场加载一次，生成模板和后续升级按登记者等级取同一行。
    pub(super) fn summon_equalization(&self, archive: &dnf_pvf::Archive)
        -> Result<Option<(dnf_pvf::parameter::PvpEqualization, f32)>> {
        // 44AE58 → B18790 → 587DA0。召唤怪沿直接来源取角色登记行，只做一次 HP 乘法。
        if self.revision {
            let id = self.dungeon_index.context("missing revision dungeon")?;
            let script = DungeonScript::load(archive, id.into())?;
            let table = script.revision_table.context("missing dungeon revision")?;
            return Ok(Some((dnf_pvf::parameter::PvpEqualization::for_revision(&table)?, 1.)));
        }
        if !self.war_room {
            return Ok(None);
        }
        let index = self.dungeon_index
            .and_then(|id| id.checked_sub(crate::dungeon::warroom::FIRST_DUNGEON))
            .context("invalid war dungeon")?;
        let table = dnf_pvf::town::dungeon::WarRoomEqualize::load(archive)?;
        let level = table.levels.get(usize::from(index)).context("unknown war dungeon")?;
        let rates = dnf_pvf::parameter::PvpEqualization::for_war_room(archive, level)?;
        Ok(Some((rates, table.slave_hp_equalization)))
    }

    /// 两塔均使用所属地下城的登记号和 DGN 表，不能由当前 MAP 反推。
    pub fn for_tower(script: &DungeonScript, difficulty: u8, id: u16) -> Result<Self> {
        let mut value = Self::new(script, difficulty)?;
        ensure!(value.tower, "not a tower");
        value.dungeon_index = Some(id);
        Ok(value)
    }

    /// 无地下城和怪物生成表的战斗地图不提供难度加成。
    pub(crate) fn without_dungeon()->Self{
        Self{dungeon_index:None,boss_position:None,basis:0,difficulty:0,tower:false,war_room:false,revision:false,bonus:None}
    }

    /// 50CB00 和 9289E0 先查 DGN 的十三行，缺省时才按怪物实际等级取难度附表。
    pub fn new(script: &DungeonScript, difficulty: u8) -> Result<Self> {
        ensure!(difficulty < 4, "invalid difficulty");
        let basis = script.basis_level.context("missing dungeon basis level")?;
        ensure!(
            (1..=255).contains(&basis),
            "invalid dungeon basis level {basis}"
        );
        let bonus = script.parameters.iter().find_map(|(_, param)| match param {
            Parameter::DifficultyBonus(rows) => Some(std::array::from_fn(|i| rows[i][usize::from(difficulty)])),
            _ => None,
        });
        Ok(Self {
            dungeon_index: None,
            boss_position: None,
            basis,
            difficulty,
            tower: script.parameters.iter().any(|(tag,p)| tag=="[dungeon type]"
                && matches!(p, Parameter::Text(kind) if kind=="tower of death")),
            war_room: script.parameters.iter().any(|(tag,_)| tag=="[warroom map index]"),
            revision: script.revision_table.is_some(),
            bonus,
        })
    }

    /// 50CCE4…50CD3E 从战场或混沌场景的 +94→+78 传入 DGN 编号。
    /// 926BF3 先保存实际等级，926C73 的塔覆盖优先于 926C86 的专用表查行。
    pub(super) fn base_parameters(
        &self, tables: &MonsterTables, mob: &MonsterDocument, level: u8,
    ) -> Result<BaseParameter> {
        let table = if self.tower { 1 } else { mob.ability_table()? };
        let index = match table {
            // 两张表的首列分别只登记该模式的 dungeon.lst 行，缺少对应行时拒绝构造。
            2 | 3 => self.dungeon_index.context("missing war room or chaos dungeon")?.into(),
            _ => i32::from(level),
        };
        let mut values = tables.row(table, index)?;
        // 后续 MOB 插值、AI、难度和召唤成长仍读通知等级，不能把表键作为等级。
        values[0] = level.into();
        Ok(values)
    }

    /// 9289E0 先取地下城整组声明，缺省时才查本难度对应的怪物等级行。
    fn extra(&self, tables: &MonsterTables, level: i32, index: usize) -> Option<f32> {
        self.bonus.as_ref().or_else(|| tables.levels[usize::from(self.difficulty)].get(&level))
            .map(|row| row[index])
    }

    /// 92810B、92830D 和 928A5D、928CD0 先存单精度中间值。无附表时直接截断首个乘积。
    fn multiply(&self, tables: &MonsterTables, level: i32, index: usize, value: i32) -> i32 {
        let d = usize::from(self.difficulty);
        let base = f64::from(value) * f64::from(tables.monster[index][d]);
        truncate_i32(match self.extra(tables, level, index) {
            Some(extra) => f64::from(base as f32) * f64::from(extra),
            None => base,
        })
    }

    /// 92835C、9287D1、928D1B 只给非零移动速度加上截断后的两表乘积。
    pub(super) fn apply_speeds(&self, tables: &MonsterTables, level: i32, rates: &mut Rates) {
        rates.attack = self.multiply(tables, level, 5, rates.attack);
        if rates.movement != 0 {
            let base = tables.monster[6][usize::from(self.difficulty)];
            let extra = self.extra(tables, level, 6).unwrap_or(1.);
            rates.movement = rates.movement.wrapping_add(truncate_i32(f64::from(base) * f64::from(extra)));
        }
    }
}

/// 不在十一列基础表中的等级属性，与基础表一起进入 925B60。
pub(super) struct Rates {
    pub movement: i32,
    pub attack: i32,
    pub recovery: i32,
    pub stuck: i32,
}

/// 925B60 先检查是否有独立的领主 HP 项，再按原声明顺序只应用选中的一组。
pub(super) fn apply_abilities(
    doc: &MonsterDocument,
    values: &mut BaseParameter,
    boss: bool,
) -> Result<Rates> {
    // 55951D…5598A9 初始化两组速度及恢复端点，未声明时均为零。
    let scaled = |tag| {
        doc.last(tag)
            .map_or(Ok(0), |_| doc.scaled(tag, values[0]))
    };
    let mut rates = Rates {
        movement: scaled("[move speed]")?,
        attack: scaled("[attack speed]")?,
        recovery: scaled("[hit recovery]")?,
        stuck: scaled("[stuck resistance]")?,
    };
    let abilities = doc.ability_category()?;
    let use_boss = boss && abilities.iter().any(|a| a.index == 13);
    for a in abilities {
        // 926004 分派表的 0、1、11、12 分别写 +238、+228、+258、+150。
        let value = match a.index {
            0 => &mut rates.attack,
            1 => &mut rates.movement,
            2..=5 => &mut values[a.index - 1],
            6..=9 => &mut values[a.index + 1],
            10 if !use_boss => &mut values[5],
            11 => &mut rates.recovery,
            12 => &mut rates.stuck,
            13 if use_boss => &mut values[5],
            _ => continue,
        };
        *value = if a.multiply {
            // D15FF4 存的是 0.01f，直接除以 100 会改变整数边界上的结果。
            truncate_i32(f64::from(*value) * f64::from(a.amount) * f64::from(0.01_f32))
        } else {
            value.wrapping_add(a.amount / 100)
        };
    }
    Ok(rates)
}

/// 925800、925790 改写基础 HP，4BD2F0 在最终属性层叠加不死族倍率，7A6D60 读取上限。
pub(super) fn hp_attribute(
    tables: &MonsterTables,
    values: &BaseParameter,
    categories: &[usize],
    kind: u8,
    difficulty: Option<MonsterDifficulty>,
) -> Result<crate::character::attributes::AttributeValue> {
    let mut hp = values[5];
    if let Some(difficulty) = difficulty {
        hp = difficulty.multiply(tables, values[0], 4, hp);
    }
    let factor = match kind {
        0 => 1.,
        1 => 1.5,
        2 => 3.,
        3 => 2.5,
        _ => anyhow::bail!("invalid map monster type {kind}"),
    };
    hp = truncate_i32(f64::from(hp) * factor);
    let mut rate = 1_f32;
    for &category in categories {
        if category == 7 {
            rate *= 1.2;
        }
    }
    Ok(crate::character::attributes::AttributeValue { base: hp, multiplier: rate })
}

/// B08F50、B28E80 在入场时登记等级，怪物升级重建属性仍使用这次登记的行。
#[derive(Clone, Copy)]
pub(super) struct RegisteredHealth {
    pub level: i32,
    rate: f32,
    slave: Option<f32>,
    war_rates: Option<[f32; 13]>,
}

impl RegisteredHealth {
    /// B08FEC、B09015 各经一次 4C42F0。必须在两次乘法之间向零截断。
    pub(super) fn apply(self, base: i32) -> i32 {
        let hp = truncate_i32(f64::from(base) * f64::from(self.rate));
        self.slave.map_or(hp, |factor| truncate_i32(f64::from(hp) * f64::from(factor)))
    }
}

impl super::Template {
    /// 451290 对未登记对象返回单位倍率，通知 91 的模板不走召唤物登记。
    pub(super) fn war_rates(&self) -> Option<[f32; 13]> {
        self.registered_hp.and_then(|h| h.war_rates)
    }

    /// 94591A → 44AE28 → 4512F0 → B28ED9。战场先乘两个倍率存为单精度，再经 4C42F0 一次截断。
    pub(super) fn register_war_summon(
        &mut self, table: &dnf_pvf::parameter::PvpEqualization, slave: f32, level: i32,
    ) {
        let row = table.row(level);
        self.registered_hp = Some(RegisteredHealth {
            level,
            rate: row[2] * slave,
            slave: None,
            war_rates: Some(row),
        });
        self.hp = self.summon_hp(self.hp_attribute);
    }

    /// 4957EC 与 94591A 在队伍和直接主人确定之后才按 0x211 选择生命倍率。
    pub(super) fn register_tower(
        &mut self, table: &dnf_pvf::parameter::TowerEqualization, level: i32, team: u16, master: bool,
    ) {
        self.registered_hp = Some(RegisteredHealth {
            level,
            rate: table.rate(level, 2, team, 0x211),
            slave: master.then_some(table.slave_hp_rate),
            war_rates: None,
        });
        self.hp = self.summon_hp(self.hp_attribute);
    }
}

impl super::Battle {
    /// 角色的首个召唤可能早于本层首次更新，按身份登记一次，不拿控制方代替召唤者。
    pub(super) fn register_player_level(&mut self, player: &crate::jobs::player::PlayerCharacter) {
        if let Some(id) = player.runtime.network_identity {
            if self.summon_equalization.is_some() {
                // 4DF523 等级变化会重写战场登记，塔层保持入场等级。
                self.registered_players.insert(id, player.runtime.level.into());
            } else if self.tower.is_some() {
                self.registered_players.entry(id).or_insert(player.runtime.level.into());
            }
        }
    }

    /// 44ADDB → 451A60、44AE28 → 4512F0 只认直接来源登记的等级。未登记时传入 -1。
    pub(in crate::dungeon) fn registered_level(&self, id: [u16; 2]) -> i32 {
        self.registered_players.get(&id).copied()
            .or_else(|| self.apcs.iter().find(|a| a.identity() == id).and_then(|a| a.tower_level))
            .or_else(|| self.monsters.iter().find(|m| m.identity() == id).and_then(|m| m.data.registered_hp.map(|h| h.level)))
            .unwrap_or(-1)
    }
}

#[cfg(test)]
#[path = "health_test.rs"]
mod tests;
