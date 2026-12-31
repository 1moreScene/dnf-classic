//! 73E7DB → 696510 → 695890 → 697560 → 696FD0。石块和爆炸的直接创建者分别是炉体和石块。
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetIntData, GetPower, GetSkill};
use super::*;
use crate::{
    interval_timer::IntervalTimer,
    numeric::truncate_i32,
    passive_object::{ObjectSpawn, StationaryCreation},
};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket, passive_network};

const LANDINGS: [[i32; 2]; 8] = [
    [160, 20],
    [125, 60],
    [0, 75],
    [-125, 60],
    [-160, 0],
    [-125, -60],
    [0, -75],
    [125, -60],
];
#[derive(Default)]
pub(super) struct Control {
    refresh: Option<IntervalTimer>,
    pub(super) volley: Option<IntervalTimer>,
    sequence: u8,
    pub(super) directions: [Option<MovementDirection>; 2],
}

impl Control {
    /// 74CDE5 方向与频率每 500 毫秒采样一次，发射使用炉体自己的计时器。
    pub(super) fn reset(&mut self, now: i32) {
        let mut refresh = IntervalTimer::new(500, -1, true, false);
        refresh.resetInstant(now);
        *self = Self {
            refresh: Some(refresh),
            ..Self::default()
        };
    }
}

/// 696FD0、696510 使用父物件当前坐标和独立的 15h 方向 4。
fn offset(index: u16) -> i32 {
    match index {
        23058 => 105,
        23059 | 23060 => 20,
        _ => 60,
    }
}

/// 69591C 与 695947 按方向缩小落点分布，随后分别消耗一枚符号和一枚距离随机数。
fn destination(
    draw: &mut impl FnMut() -> u32,
    base: [i32; 3],
    mut point: [i32; 2],
    dirs: [Option<MovementDirection>; 2],
) -> [i32; 3] {
    for (axis, span, shift) in [(0, 35, 120), (1, 15, 40)] {
        if let Some(dir) = dirs[axis]
            && dir != MovementDirection::Stopped
        {
            point[axis] = truncate_i32(f64::from(point[axis]) * f64::from(0.66_f32))
                + if matches!(dir, MovementDirection::Left | MovementDirection::Up) {
                    -shift
                } else {
                    shift
                };
        }
        let sign = if draw() % 2 == 0 { -1 } else { 1 };
        point[axis] += base[axis] + sign * (draw() % span) as i32;
    }
    [point[0], point[1], 0]
}

/// 695A2F…695CEA 原档位、可选伤害、样式、三坐标、比例、旋转和批次。每一块正好七次随机调用。
fn stone(
    draw: &mut impl FnMut() -> u32,
    at: [i32; 3],
    point: [i32; 2],
    dirs: [Option<MovementDirection>; 2],
    grade: i32,
    failed: u16,
    seq: u8,
) -> Vec<u8> {
    let landing = destination(draw, at, point, dirs);
    let mut data = Vec::with_capacity(if grade == 0 { 23 } else { 21 });
    data.push(grade as u8);
    if grade == 0 {
        data.extend(failed.to_le_bytes());
    }
    data.push((draw() % 2) as u8);
    for x in landing {
        data.extend(x.to_le_bytes());
    }
    data.extend((80 + (draw() % 30) as u16).to_le_bytes());
    data.extend(((draw() % 628) as f32 * 0.01).to_le_bytes());
    data.push(seq);
    data
}

/// 逐字节比较 695890 的独立原指令输出与 Rust 实际发送辅助函数。
#[test]
fn witch_devices_stone_bytes() -> Result<()> {
    use MovementDirection::*;
    let v: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../docs/pvf-script/evidence/witch-devices.json"
    ))?;
    for row in v["stones"]["rows"].as_array().unwrap() {
        let mut stream = v["stones"]["samples"].as_array().unwrap().iter();
        let dirs = std::array::from_fn(|i| {
            Some([Left, Right, Up, Down, Stopped][row["directions"][i].as_u64().unwrap() as usize])
        });
        for (i, point) in LANDINGS.into_iter().enumerate() {
            let data = stone(
                &mut || stream.next().unwrap().as_u64().unwrap() as u32,
                [350, 230, 0],
                point,
                dirs,
                row["grade"].as_i64().unwrap() as i32,
                446,
                7,
            );
            let hex = data.iter().map(|b| format!("{b:02x}")).collect::<String>();
            assert_eq!(row["data"][i], hex, "石块 {i} {dirs:?}");
        }
        assert_eq!(stream.next(), None);
    }
    Ok(())
}

impl Devices {
    /// 696510 先读两个单精度的速率，再按千倍整数插值。控制席和观察席沿用同一个动画速度。
    pub(super) fn furnace_work(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        id: u32,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        if self.furnace.refresh.as_mut().is_some_and(|t| t.isOnEvent(now)) {
            let rate = self.repeat.rate(now) as f32;
            let data =
                control::furnace_data(r, m, rate, r.resources.input_directions.map(|x| x as u8));
            let identity = w
                .instances
                .iter()
                .find(|o| o.id == id)
                .context("furnace missing")?
                .network_identity();
            self.notify(r.network_identity, 106, data);
            self.notify(identity, 106, data);
            self.furnace_speed(r, w, &data, None)?;
            self.furnace_speed(r, w, &data, Some(id))?;
        }
        let skill = &r.skills.skills[&106];
        if !self.furnace.volley.as_mut().is_some_and(|t| t.isOnEvent(now)) {
            return Ok(());
        }
        let at = w
            .instances
            .iter()
            .find(|o| o.id == id)
            .context("furnace missing")?
            .position();
        let failed = GetPower(skill, 4, Some(m)) as u16;
        for point in LANDINGS {
            let data = stone(
                &mut || r.damage.random_value(),
                at,
                point,
                self.furnace.directions,
                self.grade,
                failed,
                self.furnace.sequence,
            );
            self.furnace_child(r, m, w, id, 23058, 0, &data, None)?;
        }
        self.furnace.sequence = self.furnace.sequence.wrapping_add(1);
        r.resources
            .play(["HFURNACE_FAIL", "BROOM_SPIN", "BECK_FIREBALL"][self.grade as usize]);
        if self.grade == 0 {
            r.resources.play("CLAY_SHOOT");
        }
        Ok(())
    }

    /// 696FD0 普通和大成功落地会爆炸，失败的石块沿用 ATK 自身的定伤。
    pub(super) fn blast_data(
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        index: u16,
        seq: u8,
        jump: bool,
    ) -> Result<(i32, Vec<u8>)> {
        let s = GetSkill(&r.skills, 106)
            .filter(|s| s.level > 0)
            .context("missing furnace")?;
        let (damage, size) = match index {
            23059 => (2, 15),
            23060 => (3, 12),
            23057 => (1, if jump { 13 } else { 16 }),
            23061 => (5, 13),
            _ => anyhow::bail!("invalid furnace explosion"),
        };
        let mut data = (GetIntData(s, size, Some(m)) as u16).to_le_bytes().to_vec();
        if matches!(index, 23059 | 23060) {
            data.push(seq);
        }
        Ok((GetPower(s, damage, Some(m)), data))
    }

    /// 696510 的炉体自爆和 696FD0 的石块爆炸使用不同的攻击列。
    pub(super) fn furnace_explode(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        id: u32,
        index: u16,
        jump: bool,
    ) -> Result<()> {
        let (_, seq) = w
            .instances
            .iter()
            .find(|o| o.id == id)
            .and_then(|o| o.furnace_data())
            .context("missing furnace source")?;
        let (mut level, data) = Self::blast_data(r, m, index, seq, jump)?;
        if matches!(index, 23057 | 23061) {
            let o = w
                .instances
                .iter_mut()
                .find(|o| o.id == id)
                .context("missing furnace")?;
            let [lo, hi] = (level as u16).to_le_bytes();
            self.notify(o.network_identity(), 106, [0, lo, hi, data[0], data[1]]);
            level = i32::from(level as u16);
            o.furnace_finish(r.resources.now_ms);
        }
        self.furnace_child(r, m, w, id, index, level, &data, None)
    }

    /// 共用 15h 的原对象登记，生成后保留直接父对象，不把石块重定向到角色。
    fn furnace_child(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        id: u32,
        index: u16,
        level: i32,
        data: &[u8],
        peer: Option<([u16; 2], [i32; 3])>,
    ) -> Result<()> {
        let o = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing furnace parent")?;
        let group = if matches!(index, 23058..=23060) {
            let seq = *data.last().context("missing stone sequence")?;
            Some(o.furnace_group(seq).context("missing furnace volley")?)
        } else {
            None
        };
        let master = Some(o.candidate().key);
        let owner = o.network_identity();
        let mut at = o.position();
        at[2] += offset(index);
        if let Some((_, pos)) = peer {
            at = pos;
        }
        if !w.permits_creation(master, index.into()) {
            return Ok(());
        }
        let definition = self
            .templates
            .get(&index)
            .context("missing furnace template")?
            .definition
            .clone();
        let slot = w.stationary_with_binding(
            ObjectSpawn {
                definition,
                level,
                master,
            },
            at,
            true,
            r.resources.now_ms,
            peer.map(|([n, i], _)| (n, Some(i))),
        )?;
        let o = w
            .instances
            .iter_mut()
            .find(|o| o.id == slot)
            .context("missing furnace child")?;
        o.install_mage_parameters(r, m, data)?;
        if let Some(g) = group {
            o.bind_furnace_group(g);
        }
        if peer.is_none() && owner.is_some() {
            o.stationary_creation = Some(Box::new(StationaryCreation::Additional(
                StationaryObjectPacket {
                    owner,
                    identity: [u16::MAX, 0],
                    index,
                    parameter: level,
                    position: at.map(|x| x as i16),
                    direction: ObjectDirection::Neutral,
                    data: [],
                },
                data.to_vec(),
            )));
        }
        Ok(())
    }

    /// 94500B 按真实父对象及附加区宽度接收，石块的随机数据不得影响接收端随机序列。
    pub(super) fn furnace_receive<const N: usize>(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
        seat: u8,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || p.owner.is_none()
            || p.owner == Some(p.identity)
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.direction != ObjectDirection::Neutral
            || w.instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
        {
            return Ok(false);
        }
        let parent = if matches!(p.index, 23059 | 23060) {
            23058
        } else {
            23056
        };
        let Some(o) = w
            .instances
            .iter()
            .find(|o| o.definition.index == parent && o.network_identity() == p.owner)
        else {
            return Ok(false);
        };
        let Some((grade, seq)) = o.furnace_data() else {
            return Ok(false);
        };
        if !w.permits_creation(Some(o.candidate().key), p.index.into()) {
            return Ok(false);
        }
        if p.index == 23058 {
            if p.parameter != 0 || N != if grade == 0 { 23 } else { 21 } || p.data[0] != grade as u8
            {
                return Ok(false);
            }
            if grade == 0
                && p.data[1..3]
                    != (GetPower(&r.skills.skills[&106], 4, Some(m)) as u16).to_le_bytes()
            {
                return Ok(false);
            }
            let j = if grade == 0 { 3 } else { 1 };
            let goal = |i: usize| i32::from_le_bytes(p.data[i..i + 4].try_into().unwrap());
            // X 最大为 trunc(160×0.66)+120+34，Y 最大为 trunc(75×0.66)+40+14。
            if p.data[j] > 1
                || goal(j + 9) != 0
                || goal(j + 1).abs_diff(i32::from(p.position[0])) >= 260
                || goal(j + 5).abs_diff(i32::from(p.position[1])) >= 104
                || !(80..110).contains(&u16::from_le_bytes([p.data[j + 13], p.data[j + 14]]))
                || !(0.0..6.28).contains(&f32::from_bits(goal(j + 15) as u32))
            {
                return Ok(false);
            }
        } else {
            if matches!(p.index, 23060 | 23061) != (grade == 2) || parent == 23058 && grade == 0 {
                return Ok(false);
            }
            let mut valid = false;
            for jump in [false, true] {
                let (level, data) = Self::blast_data(r, m, p.index, seq, jump)?;
                let level = if parent == 23056 {
                    i32::from(level as u16)
                } else {
                    level
                };
                valid |= p.parameter == level && p.data.as_slice() == data;
            }
            if !valid {
                return Ok(false);
            }
        }
        self.furnace_child(
            r,
            m,
            w,
            o.id,
            p.index,
            p.parameter,
            &p.data,
            Some((p.identity, p.position.map(i32::from))),
        )?;
        Ok(true)
    }
}
