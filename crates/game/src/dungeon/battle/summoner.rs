//! CNMage 直接召唤的怪物。+164 从施法者取技能参数，+664 则读 16h 保存的技能等级。
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttackPower};
use super::*;
pub(super) mod casillas;
mod contracts;
pub(super) use contracts::ContractAttack;
mod king;
pub(super) use king::King;
pub(super) mod explosion;
pub(super) use casillas::{Casillas, Slash};

use crate::jobs::constants::mage::SUMMON_ECHEVERRA as KING_SKILL;

/// 精灵王伊伽贝拉的怪物登记号。
const ELEMENTAL_KING: u16 = 904;
/// 7F3F47 工厂读原值，发射时再按持有人的修正重读。
const WAVE_INTERVAL: i32 = 9;

/// 这些登记来自 DDBD48 各 SKL 的 S2，排除同类地图怪物和纯设备来源。
pub(super) fn mage_monster(index: u16) -> bool {
    matches!(index, 900..=ELEMENTAL_KING | 60006..=60009 | 60020..=60024 | 60030)
}

pub(super) struct SkillData {
    pub(super) meteor: Option<Box<braze::Meteor>>,
    departure_limit: [usize; 2],
    pub(super) support: Option<Box<contract_support::Parameters>>,
    /// 与实际原槽独立，保留包含空槽的 L4…L20。
    pub(super) columns: [i32; 17],
    /// 7F3F47 的 S9 以及 7F3FC9 的三个 MOB 原字段。
    wave_interval: u16,
    thunder: [i32; 3],
    fire_level: i32,
}

impl SkillData {
    /// 860910、860A0C、82663A 由 4F2E70 复制单个无符号短整数，工厂参数仍为零。
    pub(super) fn projectile_damage(&self, index: u32) -> Option<u16> {
        let column = match index {
            30564 => 12,
            30565 => 9,
            30566 => 8,
            _ => return None,
        };
        Some(self.columns[column - 4] as u16)
    }
}

/// 860859 的 EBX 为 8，860987 比较 9，826595 比较 6。公共投掷判定用严格大于前一帧。
pub(super) fn projectiles(
    pvf: &Archive,
    id: u16,
    slot: usize,
    throws: &mut Vec<Throw>,
) -> Result<()> {
    let (index, path, frame, offset) = match (id, slot) {
        (902, 2) => (
            30360,
            "monster/soceress/particle/energyball.ptl",
            3,
            [70, 0, 63],
        ),
        (ELEMENTAL_KING, 1) => (
            30553,
            "monster/spikeking/particle/grandwave.ptl",
            4,
            [100, 0, 60],
        ),
        (60030, 1) => (
            30566,
            "monster/babydragon/particle/niddle.ptl",
            9,
            [75, 0, 30],
        ),
        (60030, 2) => (
            30565,
            "monster/babydragon/particle/fireball.ptl",
            8,
            [20, 0, 45],
        ),
        (60023, 1) => (
            30564,
            "monster/spirit/particle/firewave.ptl",
            6,
            [30, 0, 10],
        ),
        _ => return Ok(()),
    };
    let object = Projectile::load(pvf, index, path)?;
    throws.push(Throw {
        reverse: Some(false),
        life: object.lifetime().unwrap_or(-1),
        offset,
        after_frame: frame - 1,
        yaw: object.initial_yaw()?,
        object,
    });
    Ok(())
}

/// 80ED60、83B980、7D4340、7F464D、828340、8604D0 按原攻击槽关闭尚未习得的动作。
fn unlocked(mob: &Doc, id: u16, level: u8, slot: usize) -> Result<bool> {
    let col = match (id, slot) {
        (901, 1) => 13,
        (901, 2..=4) => 14,
        (901, 5..=6) => slot + 10,
        (902, 1..=5) => slot + 11,
        (903, 1..=2) => slot + 4,
        (ELEMENTAL_KING, 2) => 29,
        (ELEMENTAL_KING, 5) => 30,
        (60020, 1) => 2,
        (60021 | 60023, 1) => 1,
        (60022, 1) => 5,
        (60030, 1..=3) => slot,
        _ => return Ok(true),
    };
    Ok(level == 0 || i32::from(level) >= mob.field("[int data]")?.integer(col)?)
}

impl Template {
    /// 对应各原类 +164 的 562690 循环。60030 跳过咬击，60024 跳过百分比 HP 消耗列。
    pub(super) fn install_summon_skill(
        &mut self,
        pvf: &Archive,
        mob: &Doc,
        id: u16,
        level: u8,
        columns: [i32; 17],
    ) -> Result<()> {
        ensure!(mage_monster(id), "unexpected summon skill source {id}");
        if id == 900 {
            return self.install_hodor_skill(mob, level, columns);
        }
        for skill in &mut self.skills {
            let slot = skill.index;
            skill.enabled &= unlocked(mob, id, level, slot)?;
            let column = match id {
                60030 => slot.checked_sub(1),
                60024 => Some(slot + 1),
                _ => Some(slot),
            };
            if let Some(column) = column {
                skill.cooltime = columns[column];
            }
            let Some(attack) = &mut skill.attack else {
                continue;
            };
            match (id, slot) {
                // 828C35、828E51、8290A9 写 +244，比例 100 对应零加成。
                (60020, 1) => {
                    SetCurrentAttackBonusRate(attack, columns[3] - 100);
                    attack.active_status[0].probability = columns[4] as f32 * 0.1;
                    attack.active_status[0].level = columns[5];
                }
                (60021 | 60023, 0..=1) => SetCurrentAttackBonusRate(attack, columns[slot + 2] - 100),
                // 860C66、860CFE 写 +234 固定伤害。针和火球由独立 OBJ 取 L8、L9。
                (60030, 0) => SetCurrentAttackPower(attack, columns[3] as f32),
                (60030, 3) => SetCurrentAttackPower(attack, columns[6] as f32),
                _ => {}
            }
        }
        let mut data = SkillData {
            meteor: None,
            departure_limit: [0; 2],
            support: contract_support::Parameters::load(pvf, id, mob)?,
            columns,
            wave_interval: 0,
            thunder: [0; 3],
            fire_level: 0,
        };
        if id == 902 {
            let ints = mob.field("[int data]")?;
            data.fire_level = ints.integer(0)?;
            data.departure_limit = [ints.integer(7)?.try_into()?, ints.integer(8)?.try_into()?];
            data.meteor = Some(Box::new(braze::Meteor::load(pvf, 30362, ints.integer(9)?)?));
        }
        if id == ELEMENTAL_KING {
            let skill = crate::skill::learning::load(pvf, crate::jobs::constants::job::MAGE as u8, KING_SKILL as u8)?;
            data.wave_interval = *skill.static_data.get(WAVE_INTERVAL as usize)
                .context("missing elemental king wave interval")? as u16;
            let ints = mob.field("[int data]")?;
            data.thunder = [ints.integer(25)?, ints.integer(26)?, ints.integer(27)?];
        }
        self.summon_skill = Some(Box::new(data));
        Ok(())
    }
}
