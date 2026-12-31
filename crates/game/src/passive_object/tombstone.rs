//! 649000 读取鬼剑士技能 44 的地下城等级列。怪物创建时没有玩家装备修正。
use crate::global::motion::IsMovablePosCollisionObject;
use crate::global::skill::GetLevelData;
use super::*;
use crate::skill::{CNRDSkill, SkillDataTables};
use dnf_pvf::{appearance::numbered_paths, skill::SkillDocument};

/// 5658E0 通过职业和技能编号读取原脚本，不要求玩家学习技能。
pub(crate) fn skill(pvf: &Archive) -> Result<CNRDSkill> {
    let lists = numbered_paths(&pvf.read("skill/skilllist.lst")?)?;
    let paths = numbered_paths(&pvf.read(&format!(
        "skill/{}",
        lists.get(&0).context("swordman skills")?
    ))?)?;
    let doc = SkillDocument::parse(&pvf.read(&format!(
        "skill/{}",
        paths.get(&44).context("tombstone rain")?
    ))?)?;
    Ok(CNRDSkill::new(
        44,
        SkillDataTables::from_document(&doc, 0, 0)?,
    ))
}

pub(crate) struct Rain {
    pub(crate) emitter: Arc<ObjectDefinition>,
    pub(crate) stone: Arc<ObjectDefinition>,
    pub(crate) level: i32,
    radius: i32,
    duration: i32,
    interval: i32,
}

impl Rain {
    /// 649000 用前三列决定半径、时长与每秒数量，首发时刻是零。
    pub(crate) fn load(pvf: &Archive, level: i32) -> Result<Self> {
        let script = skill(pvf)?;
        let value = |i| GetLevelData(&script, i, level, None);
        let rate = value(2);
        ensure!(
            rate > 0 && value(0) > 0 && value(1) > 0,
            "invalid tombstone rain level"
        );
        Ok(Self {
            emitter: ObjectDefinition::load(pvf, 20014)?.into(),
            stone: ObjectDefinition::load(pvf, 20015)?.into(),
            level,
            radius: value(0),
            duration: value(1),
            interval: 1000 / rate,
        })
    }

    /// 64904D..6490B6 雨区保存本次创建等级，后续每块墓碑沿用同一级。
    pub(crate) fn configure(&mut self, level: i32, radius: i32, duration: i32, rate: i32) -> Result<()> {
        ensure!(level > 0 && radius > 0 && duration > 0 && rate > 0, "invalid tombstone parameters");
        self.level = level;
        self.radius = radius;
        self.duration = duration;
        self.interval = 1000 / rate;
        Ok(())
    }
    /// 6490E0、649420 在三角数表中取首个不小于随机值的半径，Y 轴使用 102A120 的 29%。
    fn offset(&self, random: impl FnMut() -> u32) -> [i32; 2] {
        Self::area_offset(self.radius,random)
    }

    /// 6490E0 同时供墓碑和 693D18 的电圈闪光使用，两个随机数依次决定半径和角度。
    pub(super) fn area_offset(radius:i32,mut random: impl FnMut() -> u32) -> [i32; 2] {
        let sum = |i: i32| i * (i + 1) / 2;
        let v = (random() % (sum(radius) + 1) as u32) as i32;
        let (mut l, mut h) = (0, radius);
        while l < h {
            let mid = (l + h) / 2;
            if sum(mid) < v {
                l = mid + 1;
            } else {
                h = mid;
            }
        }
        let (s, c) = crate::global::math::ToRadian(f64::from(random() % 360)).sin_cos();
        let axis = |f: f64, m: i32| {
            crate::numeric::truncate_i32(
                f64::from(f as f32) * f64::from(m) * f64::from(l) * f64::from(0.01_f32),
            )
        };
        [axis(c, 100), axis(s, 29)]
    }
    /// 子对象继承雨区高度。接收端只校验范围，不再抽取落点。
    pub(crate) fn contains(&self, [x, y, z]: [i32; 3], p: [i32; 3]) -> bool {
        let dx = f64::from(p[0]) - f64::from(x);
        let dy = (f64::from(p[1]) - f64::from(y)) / 0.29;
        p[2] == z && dx * dx + dy * dy <= f64::from(self.radius).powi(2)
    }
}

pub(crate) struct Shower {
    pub(crate) id: u32,
    pub(crate) position: [i32; 3],
    start: i32,
    next: i32,
    received: i32,
}
impl Shower {
    /// 6490B6 将上次生成时刻设为负间隔。
    pub(crate) fn new(id: u32, position: [i32; 3], now: i32) -> Self {
        Self {
            id,
            position,
            start: now,
            next: 0,
            received: 0,
        }
    }
    /// 649280 每次更新最多生成一块。无效地形消耗本次机会，过期检查在生成之后。
    pub(crate) fn advance(
        &mut self,
        def: &Rain,
        now: i32,
        map: &crate::world::CNRDMap,
        team: u16,
        mut random: impl FnMut() -> u32,
    ) -> (Option<([i32; 3], bool)>, bool) {
        let elapsed = now.wrapping_sub(self.start);
        let mut result = None;
        if elapsed >= self.next {
            self.next += def.interval;
            let [dx, dy] = def.offset(&mut random);
            let [x, y, z] = self.position;
            let position = [x + dx, y + dy, z];
            if IsMovablePosCollisionObject(
                map,
                &crate::world::CollisionFootprint {
                    position,
                    width: 1,
                    depth: 1,
                    team: team.into(),
                    bounded_by_map: true,
                },
                0,
                &[],
            ) {
                result = Some((position, random() % 2 != 0));
            }
        }
        (result, elapsed >= def.duration)
    }
    /// 6492B4 观察席跳到 649374，仍逐帧推进生成时刻和结束检查，不抽落点。
    pub(crate) fn advance_remote(&mut self, def: &Rain, now: i32) -> bool {
        let elapsed = now.wrapping_sub(self.start);
        if elapsed >= self.next {
            self.next += def.interval;
        }
        elapsed >= def.duration
    }
    /// 649388 含结束帧的最后一次生成。到包次数与本地计时分开，地形失败不产生消息。
    pub(crate) fn accept(&mut self, def: &Rain, p: [i32; 3]) -> bool {
        if self.received > def.duration || !def.contains(self.position, p) {
            return false;
        }
        self.received += def.interval;
        true
    }
}
