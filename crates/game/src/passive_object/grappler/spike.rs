//! 6FC9C0、6FCA90 注册的岩石和地面只负责显示，攻击和命中仍由 21034、21038 处理。
use crate::global::object::{GetDirection, GetXPos};
use super::super::graphic_motion::{Deadline, Motion};
use super::*;
use crate::character::runtime::CharacterRuntime;
use crate::{numeric::truncate_i32, random::interpolate_range};

pub(crate) struct SpikeClips {
    stone: [Motion; 3],
    explosion: [Arc<Motion>; 2],
    floor: Motion,
    disappear: Arc<Motion>,
}

impl SpikeClips {
    /// 65A860、65AB90 按原版动作表预载石块、破碎及地面图形。
    pub(crate) fn load(a: &Archive) -> Result<Box<Self>> {
        macro_rules! path {
            ($($name:literal),+) => { concat!("passiveobject/character/fighter/animation/wildcannonspike/", $($name,)+ ".ani") }
        }
        macro_rules! pair {
            ($name:literal) => {
                Motion::load(a, path!($name), Some(path!($name, "layer")))?
            };
        }
        Ok(Box::new(Self {
            stone: [pair!("stone1"), pair!("stone2"), pair!("stone3")],
            explosion: [Arc::new(pair!("stoneexp1")), Arc::new(pair!("stoneexp2"))],
            floor: Motion::load(a, path!("floor"), None)?,
            disappear: Arc::new(Motion::load(a, path!("floordisappear"), None)?),
        }))
    }
}

#[derive(Default)]
pub(crate) struct SpikeTrail {
    stones: Vec<(i32, Deadline)>,
    floors: Vec<Deadline>,
    stone_x: i32,
    floor_x: i32,
}

/// 449870 按施放方向将水平位移换算为前进距离。
fn direction(r: &CharacterRuntime) -> i32 {
    if GetDirection(&r.resources) == MovementDirection::Right {
        1
    } else {
        -1
    }
}

impl SpikeTrail {
    /// 65A860…65AB5C 依次选主体、破碎、共享比例及独立朝向。两个动作都带第 1 层。
    fn stone(
        &mut self,
        clips: &SpikeClips,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        [x, y]: [i32; 2],
        moving: bool,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let stone = &clips.stone[(r.damage.random_value() % 3) as usize];
        let explosion = &clips.explosion[(r.damage.random_value() % 2) as usize];
        let scale = interpolate_range(0.8, 1.2, (r.damage.random_value() % 100) as i32, 99);
        let right = r.damage.random_value() % 2 != 0;
        // 6E4F82 在构造完成后才从同一个随机源取行进时的 Y 偏移。
        let y = if moving {
            y + (r.damage.random_value() % 10) as i32
        } else {
            y
        };
        let mut fx = stone.start(now, [x, y, 0], right)?;
        fx.scale = scale as f32;
        let deadline = fx.schedule_motion(
            now,
            explosion.clone(),
            Some((100, (2, [200, 100, 0, 150]))),
            Some([2, 150]),
        );
        if moving && self.stones.len() < 11 {
            deadline.schedule(now, 800);
        }
        self.stones.push((x, deadline));
        w.effects.push(fx);
        Ok(())
    }

    /// 65ACC1 将地面和消失动作置于地图底层。
    fn floor(
        &mut self,
        clips: &SpikeClips,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        x: i32,
        y: i32,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let mut fx = clips.floor.start(now, [x, y, 0], direction(r) > 0)?;
        fx.ground = true;
        self.floors
            .push(fx.schedule_motion(now, clips.disappear.clone(), None, None));
        w.effects.push(fx);
        Ok(())
    }

    /// 6F4857…6F4A71 落地点的九个偏移和两个独立的距离起点。
    pub(crate) fn begin(
        &mut self,
        clips: &SpikeClips,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let [x, y, _] = r.position();
        let sign = direction(r);
        for (dx, dy) in [
            (-54, -17),
            (-34, -33),
            (-2, -38),
            (41, -27),
            (67, -20),
            (-63, 26),
            (-26, 40),
            (12, 30),
            (48, 34),
        ] {
            self.stone(clips, r, w, [x + sign * dx, y + dy], false)?;
        }
        self.stone_x = x;
        self.floor_x = x;
        self.floor(clips, r, w, x, y)
    }

    /// 6F4BA4…6F4C05 进入滑行时，按前后距离设置已有岩石的破碎时间。
    pub(crate) fn slide(&self, r: &CharacterRuntime) {
        let x = GetXPos(r);
        let sign = direction(r);
        for (sx, deadline) in &self.stones {
            let delay = interpolate_range(500., 1000., (sx - x) * sign + 60, 130);
            deadline.schedule(r.resources.now_ms, truncate_i32(delay));
        }
        for deadline in &self.floors {
            deadline.schedule(r.resources.now_ms, 700);
        }
    }

    /// 6E4E01…6E50DE 按已经走过的距离补齐跨过的所有间隔，停步和后退不生成图形。
    pub(crate) fn advance(
        &mut self,
        clips: &SpikeClips,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let [x, y, _] = r.position();
        let sign = direction(r);
        while (x - self.stone_x) * sign >= 25 {
            self.stone_x += 25 * sign;
            for dy in [-30, 30] {
                self.stone(clips, r, w, [self.stone_x + 50 * sign, y + dy], true)?;
            }
        }
        while (x - self.floor_x) * sign >= 130 {
            self.floor_x += 130 * sign;
            self.floor(clips, r, w, self.floor_x + 50 * sign, y)?;
        }
        Ok(())
    }

    /// 21038 接手后只在第一次到达第十三帧时安排结束。
    pub(crate) fn is_empty(&self) -> bool {
        self.stones.is_empty() && self.floors.is_empty()
    }

    /// 6E1F70 缩短尚未结束的图形期限并放弃句柄。已切到消失动作的图形不会重新启动。
    pub(crate) fn release(&mut self, now: i32, delay: i32) {
        for (_, deadline) in self.stones.drain(..) {
            deadline.schedule(now, delay);
        }
        for deadline in self.floors.drain(..) {
            deadline.schedule(now, delay);
        }
    }
}
