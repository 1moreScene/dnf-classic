//! ACT 的 CNChangeStatus、CNPullSimulationAddTimeLimit 和 CNDiseaseHost。
//! 附加对象由受体持有，来源只保存实例身份。动作切换不改变它们的时钟。
use super::*;
use crate::{
    character::equipment_effects::object_distance, numeric::truncate_i32, random::interpolate_range,
};
use dnf_pvf::equipment::ChangeStatus;

#[derive(Clone, Debug)]
pub enum Appendage {
    MindControl([i32; 3]),
    Change {
        duration: i32,
        changes: Vec<ChangeStatus>,
    },
    Delete {
        duration: i32,
        changes: Vec<ChangeStatus>,
    },
    Pull {
        speed: [i32; 2],
        duration: i32,
    },
    Disease {
        duration: i32,
        radius: i32,
        damage: i32,
        delay: i32,
    },
}
impl Appendage {
    /// 92B1A0 是 ACT 自己的属性名称表。与装备共用结构和能力消费者，保留这张表的编号。
    fn kind(tag: &str) -> Result<i32> {
        Ok(match tag.to_ascii_uppercase().as_str() {
            "[PHYSICAL ATTACK]" => 0,
            "[MAGICAL ATTACK]" => 1,
            "[MAGICAL DEFENSE]" => 2,
            "[PHYSICAL DEFENSE]" => 3,
            "[EQUIPMENT PHYSICAL ATTACK]" => 4,
            "[EQUIPMENT PHYSICAL DEFENSE]" => 5,
            "[JUMP POWER]" => 8,
            "[ATTACK SPEED]" => 10,
            "[MOVE SPEED]" => 11,
            "[CAST SPEED]" => 12,
            "[HP MAX]" => 13,
            "[HP REGEN RATE]" => 14,
            "[PHYSICAL CRITICAL HIT RATE]" => 15,
            "[MAGICAL CRITICAL HIT RATE]" => 16,
            "[PHYSICAL BACK ATTACK CRITICAL RATE]" => 17,
            "[MAGICAL BACK ATTACK CRITICAL RATE]" => 18,
            "[FIRE ELEMENT]" => 20,
            "[WATER ELEMENT]" => 21,
            "[DARK ELEMENT]" => 22,
            "[LIGHT ELEMENT]" => 23,
            "[ALL ELEMENT]" => 24,
            "[ALL ACTIVE STATUS RESISTANCE]" => 26,
            "[STUCK]" => 27,
            "[MP REGEN RATE]" => 29,
            "[HIT RECOVERY]" => 30,
            "[EQUIPMENT MAGICAL ATTACK]" => 31,
            "[EQUIPMENT MAGICAL DEFENSE]" => 32,
            "[MP MAX]" => 48,
            _ => bail!("unsupported APPENDAGE attribute {tag}"),
        })
    }
    /// AF7B9B 只对百分号置位，符号来自数值本身。AF8468 经 899580 将小数向零截断。
    pub(super) fn parse(d: &Declaration, fields: &[Declaration], i: &mut usize) -> Result<Self> {
        Ok(match d.tag.as_str() {
            "[MIND CONTROL APPENDAGE]" => {
                ensure!(d.values.len() == 3, "invalid MIND CONTROL APPENDAGE");
                Self::MindControl(d.numbers()?)
            }
            "[PULL APPENDAGE]" => {
                ensure!(d.values.len() == 3, "invalid PULL APPENDAGE");
                let [x, y, duration] = d.numbers()?;
                Self::Pull {
                    speed: [x, y],
                    duration,
                }
            }
            "[DISEASE APPENDAGE]" => {
                // AF4E62..AF4E95 将第三项排到第二项之前再构造 CNDiseaseHost。
                ensure!(d.values.len() == 4, "invalid DISEASE APPENDAGE");
                let [duration, radius, damage, delay] = d.numbers()?;
                Self::Disease {
                    duration,
                    radius,
                    damage,
                    delay,
                }
            }
            _ => {
                ensure!(d.values.len() == 1, "invalid APPENDAGE time");
                let duration = d.integer(0)?;
                let delete = d.tag == "[DELETE APPENDAGE]";
                let end = if delete {
                    "[/DELETE APPENDAGE]"
                } else {
                    "[/APPENDAGE]"
                };
                let mut changes = vec![];
                loop {
                    let name = next(fields, i)?;
                    if name.tag == end {
                        break;
                    }
                    let kind = Self::kind(&name.tag)?;
                    let op = next(fields, i)?;
                    ensure!(
                        matches!(op.tag.as_str(), "[%]" | "[+]" | "[-]") && op.values.len() == 1,
                        "invalid APPENDAGE operand at {}",
                        op.line
                    );
                    let value = op.first()?.parse::<f32>()?;
                    ensure!(value.is_finite(), "nonfinite APPENDAGE operand");
                    changes.push(ChangeStatus {
                        kind,
                        percent: op.tag == "[%]",
                        value: truncate_i32(f64::from(value)) as f32,
                    });
                }
                ensure!(!changes.is_empty(), "empty APPENDAGE");
                if delete {
                    Self::Delete { duration, changes }
                } else {
                    Self::Change { duration, changes }
                }
            }
        })
    }
}

struct Modifier {
    source: Option<Key>,
    change: ChangeStatus,
    start: i32,
    duration: i32,
}
struct Pull {
    source: Key,
    anchor: [i32; 3],
    speed: [i32; 2],
    duration: i32,
    start: i32,
    last: i32,
}
struct Disease {
    source: Key,
    start: i32,
    duration: i32,
    damage: i32,
    applied: i32,
    next: i32,
    host: Option<Host>,
}
struct Host {
    radius: i32,
    delay: i32,
    near: Vec<(Key, i32)>,
}
/// 房间先计算扩散请求，再递交，避免同一帧递归感染和可变别名。
#[derive(Clone, Copy, Debug)]
pub struct Spread {
    pub target: Key,
    source: Key,
    duration: i32,
    damage: i32,
}
/// 5BF010 依次写入 +A0、+A4 和 +70 的计时上限。保留原参数，不能将第一项视为持续毫秒。
struct MindControl {
    arguments: [i32; 3],
    start: i32,
    layer: Option<crate::character::active_status::StatusLayer>,
}
#[derive(Default)]
pub struct Appendages {
    mind: Vec<MindControl>,
    modifiers: Vec<Modifier>,
    pulls: Vec<Pull>,
    diseases: Vec<Disease>,
}
#[derive(Default)]
pub struct Update {
    pub disease_numbers: Vec<i32>,
    pub position: Option<[i32; 3]>,
    pub damage: i32,
    pub mind_ended: bool,
    pub spread: Vec<Spread>,
}
impl Appendages {
    /// AEF504..AEF5E4 同一能力、操作和数值替换旧记录。牵引只替换同一来源。
    pub fn attach(&mut self, source: Candidate, effect: Appendage, now: i32) {
        match effect {
            Appendage::MindControl(arguments) => {
                self.mind.push(MindControl {
                    arguments,
                    start: now,
                    layer: None,
                });
            }
            Appendage::Change { duration, changes } => {
                for change in changes {
                    self.modifiers.retain(|m| m.change != change);
                    self.modifiers.push(Modifier {
                        source: Some(source.key),
                        change,
                        start: now,
                        duration,
                    });
                }
            }
            // AF0C32 先核对 +34 的来源，再逐个比较能力、百分号和数值。声明的时间不参与匹配。
            Appendage::Delete { changes, .. } => {
                self.modifiers
                    .retain(|m| m.source != Some(source.key) || !changes.contains(&m.change));
            }
            Appendage::Pull { duration, speed } => {
                self.pulls.retain(|p| p.source != source.key);
                self.pulls.push(Pull {
                    source: source.key,
                    anchor: source.position,
                    speed,
                    duration,
                    start: now,
                    last: now,
                });
            }
            Appendage::Disease {
                duration,
                radius,
                damage,
                delay,
            } => {
                self.diseases.push(Disease::new(
                    source.key,
                    now,
                    duration,
                    damage,
                    Some(Host {
                        radius,
                        delay,
                        near: vec![],
                    }),
                ));
            }
        }
    }
    /// 5BF1A0 安装时从 PVF 读取原动画。独立时钟随本条附加对象回收。
    pub fn advance_visuals(&mut self, pvf: &dnf_pvf::Archive, now: i32) -> Result<()> {
        use crate::{
            animation::{AnimationClip, CNRDAnimation},
            character::active_status::StatusLayer,
        };
        for record in &mut self.mind {
            if record.layer.is_none() {
                let path = "common/commoneffect/animation/status_effect/mindcontrol.ani";
                let clip = AnimationClip::from_animation(
                    &dnf_pvf::ani::Animation::parse_for_playback(&pvf.read(path)?)?,
                )?;
                record.layer = Some(StatusLayer {
                    path: path.to_owned(),
                    animation: CNRDAnimation::new(clip.into(), record.start)?,
                    owner: None,
                    z: 0,
                    back: false,
                });
            }
            if let Some(layer) = &mut record.layer {
                layer.animation.advance(now)?;
            }
        }
        Ok(())
    }

    /// 5BF240 的声音清理依据附加对象的寿命，动画播完也仍可能持有声音。
    pub(crate) fn has_mind_control(&self) -> bool {
        !self.mind.is_empty()
    }

    /// 5BF140 只在前层绘制，受体屏幕坐标已减去当前 Z。
    pub fn layers(&self) -> impl Iterator<Item = &crate::character::active_status::StatusLayer> {
        self.mind
            .iter()
            .filter_map(|m| m.layer.as_ref())
            .filter(|l| !l.animation.finished)
    }

    /// 5B6EC1 查找有效 CNDisease，扩散实例只得到剩余时间和伤害，不再持有传播列表。
    pub fn infect(&mut self, s: Spread, now: i32) {
        if self.diseases.is_empty() && s.duration > 0 {
            self.diseases
                .push(Disease::new(s.source, now, s.duration, s.damage, None));
        }
    }
    /// 与装备光环一起投影，每次都从稳定的基础属性重算。
    pub fn changes(&self) -> impl Iterator<Item = &ChangeStatus> {
        self.modifiers.iter().map(|m| &m.change)
    }
    /// 5B6054 检查期限。普通 ACT 附加属性没有额外的 +5C 分类。
    pub fn timed_changes(&self) -> impl Iterator<Item = &ChangeStatus> {
        self.modifiers.iter().filter(|m| m.duration != 0).map(|m| &m.change)
    }
    /// 过门只保留自身计时的能力变化，旧地图的牵引、传染和控制关系解除。
    pub(crate) fn change_room(&mut self, now: i32) {
        self.modifiers.retain(|m| m.duration > 0 && now.wrapping_sub(m.start) < m.duration);
        // 579780 → 578DA0 清除已离场来源，避免新房复用编号后误删旧效果。
        for modifier in &mut self.modifiers {
            if !matches!(modifier.source, Some(Key::Character(_))) {
                modifier.source = None;
            }
        }
        self.pulls.clear();
        self.mind.clear();
        self.diseases.clear();
    }
    /// 578EA0 的非零期限取大于等于。5BBED0 只在牵引源消失时立即撤销。
    pub fn advance(
        &mut self,
        me: Candidate,
        actors: &[Candidate],
        now: i32,
        mut passable: impl FnMut([i32; 3]) -> bool,
    ) -> Update {
        let mut out = Update::default();
        // 5BF290 先检查独立期限，再检查受体死亡。+60 的输入计时器没有确认启用前不注入方向。
        let count = self.mind.len();
        self.mind
            .retain(|m| me.alive && now.wrapping_sub(m.start) < m.arguments[2]);
        out.mind_ended = self.mind.len() != count;
        if !me.alive {
            *self = Self::default();
            return out;
        }
        self.modifiers
            .retain(|m| m.duration == 0 || now.wrapping_sub(m.start) < m.duration);
        self.pulls.retain_mut(|p| {
            if !actors.iter().any(|a| a.key == p.source && a.alive) {
                return false;
            }
            // AF359F 标记失效以后仍会执行本次达到 30 毫秒的位移。
            let dt = now.wrapping_sub(p.last);
            if dt >= 30 {
                p.last = now;
                let from = out.position.unwrap_or(me.position);
                if let Some(to) = p.destination(from, dt, &mut passable) {
                    out.position = Some(to);
                }
            }
            p.duration == 0 || now.wrapping_sub(p.start) < p.duration
        });
        self.diseases
            .retain_mut(|d| d.advance(me, actors, now, &mut out));
        out
    }
}
impl Pull {
    /// 5BC0A0..5BC252 先对双轴候选点做通行检查，再按各轴的三十像素范围保留原坐标。
    fn destination(
        &self,
        from: [i32; 3],
        dt: i32,
        passable: &mut impl FnMut([i32; 3]) -> bool,
    ) -> Option<[i32; 3]> {
        let mut next = from;
        for i in 0..2 {
            let n = if self.anchor[i] > from[i] {
                self.speed[i]
            } else {
                self.speed[i].wrapping_neg()
            };
            let delta =
                truncate_i32(f64::from(n) * f64::from(dt as f32) * f64::from(-1.0f32 / 30.));
            next[i] = from[i].wrapping_sub(delta);
        }
        if !passable(next) {
            return None;
        }
        for i in 0..2 {
            if from[i].abs_diff(self.anchor[i]) < 30 {
                next[i] = from[i];
            }
        }
        (next != from).then_some(next)
    }
}
impl Disease {
    /// 5B6A80 从受体时钟起算，首次结算在五百毫秒后。
    fn new(source: Key, start: i32, duration: i32, damage: i32, host: Option<Host>) -> Self {
        Self {
            source,
            start,
            duration,
            damage,
            host,
            applied: 0,
            next: start.wrapping_add(500),
        }
    }
    /// 5B70E0 先处理上一轮的近邻，再扫描距离，最后由 5B6AE0 计算累计伤害差。
    fn advance(&mut self, me: Candidate, actors: &[Candidate], now: i32, out: &mut Update) -> bool {
        let elapsed = now.wrapping_sub(self.start);
        if let Some(host) = &mut self.host {
            let near = |a: &Candidate| {
                a.key != me.key
                    && a.alive
                    && matches!(a.kind, Kind::Character(_) | Kind::Apc | Kind::Monster(_))
                    && object_distance(me.position, a.position) <= host.radius
            };
            for &(target, entry) in &host.near {
                if now.wrapping_sub(entry) > host.delay
                    && elapsed < self.duration
                    && actors.iter().any(|a| a.key == target && a.alive)
                {
                    out.spread.push(Spread {
                        target,
                        source: self.source,
                        duration: self.duration.wrapping_sub(elapsed),
                        damage: self.damage,
                    });
                }
            }
            host.near
                .retain(|(key, _)| actors.iter().any(|a| a.key == *key && near(a)));
            for a in actors.iter().filter(|a| near(a)) {
                if !host.near.iter().any(|(key, _)| *key == a.key) {
                    host.near.push((a.key, now));
                }
            }
        }
        if now.wrapping_sub(self.next) >= 0 {
            let total = self.duration.wrapping_mul(self.damage) / 1000;
            let cumulative =
                truncate_i32(interpolate_range(0., total as f32, elapsed, self.duration));
            let amount=cumulative.wrapping_sub(self.applied);
            out.disease_numbers.push(amount);
            out.damage=out.damage.wrapping_add(amount);
            self.applied = cumulative;
            self.next = now.wrapping_add(500);
        }
        elapsed <= self.duration
    }
}
