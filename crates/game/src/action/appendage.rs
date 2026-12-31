//! ACT 的 CNChangeStatus、CNPullSimulationAddTimeLimit 和 CNDiseaseHost。
//! 附加对象由受体持有，来源只保存实例身份。动作切换不改变它们的时钟。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::{CreateAnimation, IsEnd, ProcAnimation};
use crate::global::motion::GetUniformVelocity;
mod revenge;
pub(crate) mod elemental_weak;
use super::*;
use crate::numeric::truncate_i32;
use crate::global::object::ObjectPosition;
use dnf_pvf::equipment::ChangeStatus;

#[derive(Clone, Debug)]
pub enum Appendage {
    MindControl([i32; 3]),
    HellOfHeal { percent: i32, duration: i32 },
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
            "[PHYSICAL ATTACK]" => stat::STRENGTH,
            "[MAGICAL ATTACK]" => stat::INTELLIGENCE,
            "[MAGICAL DEFENSE]" => stat::SPIRIT,
            "[PHYSICAL DEFENSE]" => stat::VITALITY,
            "[EQUIPMENT PHYSICAL ATTACK]" => stat::PHYSICAL_ATTACK,
            "[EQUIPMENT PHYSICAL DEFENSE]" => stat::PHYSICAL_DEFENSE,
            "[JUMP POWER]" => stat::JUMP_POWER,
            "[ATTACK SPEED]" => stat::ATTACK_SPEED,
            "[MOVE SPEED]" => stat::MOVE_SPEED,
            "[CAST SPEED]" => stat::CAST_SPEED,
            "[HP MAX]" => stat::HP_MAX,
            "[HP REGEN RATE]" => stat::HP_REGEN,
            "[PHYSICAL CRITICAL HIT RATE]" => stat::PHYSICAL_CRITICAL,
            "[MAGICAL CRITICAL HIT RATE]" => stat::MAGICAL_CRITICAL,
            "[PHYSICAL BACK ATTACK CRITICAL RATE]" => stat::PHYSICAL_BACK_CRITICAL,
            "[MAGICAL BACK ATTACK CRITICAL RATE]" => stat::MAGICAL_BACK_CRITICAL,
            "[FIRE ELEMENT]" => stat::FIRE_RESISTANCE,
            "[WATER ELEMENT]" => stat::WATER_RESISTANCE,
            "[DARK ELEMENT]" => stat::DARK_RESISTANCE,
            "[LIGHT ELEMENT]" => stat::LIGHT_RESISTANCE,
            "[ALL ELEMENT]" => stat::ALL_ELEMENT_RESISTANCE,
            "[ALL ACTIVE STATUS RESISTANCE]" => stat::ALL_ACTIVE_STATUS_RESISTANCE,
            "[STUCK]" => stat::STUCK_RESISTANCE,
            "[MP REGEN RATE]" => stat::MP_REGEN,
            // 92B1A0 的原文字确为 [hit recovery]；返回三十，实际消费 +358 而非 +258。
            "[HIT RECOVERY]" => stat::EXTRA_SPEED_RATE,
            "[EQUIPMENT MAGICAL ATTACK]" => stat::MAGICAL_ATTACK,
            "[EQUIPMENT MAGICAL DEFENSE]" => stat::MAGICAL_DEFENSE,
            "[MP MAX]" => stat::MP_MAX,
            _ => bail!("unsupported APPENDAGE attribute {tag}"),
        })
    }
    /// AF7B9B 只对百分号置位，符号来自数值本身。AF8468 经 899580 将小数向零截断。
    pub(super) fn parse(d: &Declaration, fields: &[Declaration], i: &mut usize, reader: Reader) -> Result<Self> {
        Ok(match d.tag.as_str() {
            "[HELLOFHEAL APPENDAGE]" => {
                ensure!(d.values.len() == 2, "invalid HELLOFHEAL APPENDAGE");
                let [percent, duration] = d.numbers()?;
                Self::HellOfHeal { percent, duration }
            }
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
                // AF7BE1 只读持续时间，下一次取标签时跳过多余数值。
                ensure!(d.values.len() == 1 || (reader == Reader::Playback && d.tag == "[APPENDAGE]"), "invalid APPENDAGE time");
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
                    changes.push(crate::global::status::CreateChangeStatus(
                        kind,
                        op.tag == "[%]",
                        truncate_i32(f64::from(value)) as f32,
                    ));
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

/// 578EA0 共用计时信息。ACT 能力变化、牵引和地狱治疗各持有自己的实例。
struct AppendageInfo {
    start: i32,
    duration: i32,
}

impl AppendageInfo {
    /// A17 挂接时采用本次配置的期限，不复制角色时钟或另存一份截止时刻。
    fn new(start: i32, duration: i32) -> Self {
        Self { start, duration }
    }

    /// A16 578EAD 读取配置期限，零表示不按时间自动移除。
    #[allow(non_snake_case)]
    fn getValidTime(&self) -> i32 {
        self.duration
    }

    /// 578EA5 以挂接起点求经过时间，生命周期判断和状态栏都使用受体当前时钟。
    fn elapsed(&self, now: i32) -> i32 {
        now.wrapping_sub(self.start)
    }

    /// 零期限由来源撤销，普通更新保留它。非零期限在到达边界时移除。
    fn expired(&self, now: i32) -> bool {
        self.getValidTime() != 0 && self.elapsed(now) >= self.getValidTime()
    }

    /// 只有未结束的正期限效果参与状态栏倒计时及换房保留。
    fn remaining(&self, now: i32) -> Option<i32> {
        let remaining = self.getValidTime().saturating_sub(self.elapsed(now));
        (self.getValidTime() > 0 && remaining > 0).then_some(remaining)
    }
}

/// 5B8FC0 清空 +88 的前次生命值，每个附加对象独立取样。
struct HellOfHeal {
    percent: i32,
    info: AppendageInfo,
    previous: i32,
}
struct Modifier {
    order: u64,
    source: Option<Key>,
    change: ChangeStatus,
    info: AppendageInfo,
}

impl Modifier {
    /// A352 579095、578DA0 返回本次挂接仍有效的来源标识，来源离场不等于附加到期。
    #[allow(non_snake_case)]
    fn getSource(&self) -> Option<Key> {
        self.source
    }

    /// 579780 → 578DA0 清除旧场景来源，避免新房复用编号后误删旧效果。
    fn change_room(&mut self, now: i32) -> bool {
        if self.info.remaining(now).is_none() {
            return false;
        }
        if !matches!(self.getSource(), Some(Key::Character(_))) {
            self.source = None;
        }
        true
    }
}

#[cfg(test)]
#[path = "appendage_test.rs"]
mod members_test;
/// 477160、4770B0 创建的常驻对象由来源负责撤销，+5C 分类决定是否向本机界面登记。
struct NativeModifier {
    order: u64,
    source: Key,
    category: i32,
    changes: Vec<ChangeStatus>,
}
struct Pull {
    source: Key,
    anchor: [i32; 3],
    speed: [i32; 2],
    info: AppendageInfo,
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
    pub(crate) revenge: revenge::CNCosmoFiendRevengeAppendage,
    mind: Vec<MindControl>,
    modifiers: Vec<Modifier>,
    native_changes: Vec<NativeModifier>,
    element_tolerances: Vec<ChangeStatus>,
    pub(crate) elemental_weak: elemental_weak::Targets,
    draw_changes: Vec<(u32, Key, crate::action::DrawGate, Vec<ChangeStatus>)>,
    pulls: Vec<Pull>,
    diseases: Vec<Disease>,
    heal_checks: Vec<HellOfHeal>,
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
    /// 75BE4B、75BE6A 查询受体仍在 +3E8 内的动作附加，已撤销的绘制实例不能单独计数。
    pub(crate) fn has_live_appendage(&self) -> bool {
        self.revenge.attached() || !self.mind.is_empty() || !self.modifiers.is_empty()
            || !self.native_changes.is_empty() || !self.element_tolerances.is_empty()
            || !self.elemental_weak.is_empty() || !self.pulls.is_empty() || !self.diseases.is_empty()
            || !self.heal_checks.is_empty() || self.draw_changes.iter().any(|(_, _, gate, _)| gate.active())
    }

    /// 4776F0→5AD820 的 CNChangeElementTolerance 独立于 CNChangeStatus，按实际附加顺序保留实例。
    pub(crate) fn append_element_tolerance(&mut self,change:ChangeStatus) {
        self.element_tolerances.push(change);
    }
    /// 5E6900 只结束受体自身第一份有效 CNChangeElementTolerance，不按数值或施加者特判。
    pub(crate) fn remove_element_tolerance(&mut self)->bool {
        if self.element_tolerances.is_empty(){false}else{self.element_tolerances.remove(0);true}
    }
    /// 元素抗性使用独立的 5AD820 消费者，不能再被 Client 的 CNChangeStatus 投影重复相加。
    pub(crate) fn element_tolerances(&self)->impl Iterator<Item=&ChangeStatus> {self.element_tolerances.iter()}
    /// 6C1DE0 的属性子对象与绘制共享激活位；替换投影本身不得提前挂属性。
    pub(crate) fn set_draw_changes(&mut self, class:u32, rows:Vec<(Key,crate::action::DrawGate,Vec<ChangeStatus>)>) {
        self.draw_changes.retain(|r|r.0!=class);
        self.draw_changes.extend(rows.into_iter().map(|(source,gate,changes)|(class,source,gate,changes)));
    }
    /// 477160 的 CNChangeStatus 由附加实例持有，多份相同能力不按 ACT 的数值去重。
    pub(crate) fn set_native_change(&mut self, source: Key, changes: Vec<ChangeStatus>) {
        self.set_classified_change(source, 0, changes);
    }

    /// 5D8AC7 指定的 +5C 在来源移除前保持有效，不能仅按受体或属性编号覆盖。
    pub(crate) fn set_classified_change(&mut self, source: Key, category: i32, changes: Vec<ChangeStatus>) {
        let matches = |entry: &NativeModifier| entry.source == source && entry.category == category;
        if changes.is_empty() {
            self.native_changes.retain(|entry| !matches(entry));
        } else if let Some(entry) = self.native_changes.iter_mut().find(|entry| matches(entry)) {
            entry.changes = changes;
        } else {
            self.native_changes.push(NativeModifier {
                order: crate::character::appendage_order(),
                source,
                category,
                changes,
            });
        }
    }

    /// 5B6054 零期限能力保留到撤销，正期限在对应时刻失效。
    pub(crate) fn pulling(&self)->bool{!self.pulls.is_empty()}
    /// 到期属性与仍有效的牵引分别清理。
    pub(crate) fn expire_modifiers(&mut self, now: i32) {
        self.elemental_weak.expire(now);
        self.modifiers.retain(|m| !m.info.expired(now));
    }

    /// AF0B54 同来源的其他属性和不同来源的同值属性都应保留。
    pub(crate) fn remove_changes(&mut self, source: Key, changes: &[ChangeStatus]) {
        self.modifiers
            .retain(|m| m.getSource() != Some(source) || !changes.contains(&m.change));
    }

    /// AEF504..AEF5E4 同一能力、操作和数值替换旧记录。牵引只替换同一来源。
    /// A498 由当前受体接收来源，挂接时重置实例计时。ACT 删除指令按原来源另行匹配。
    #[allow(non_snake_case)]
    pub fn Append(&mut self, source: Candidate, effect: Appendage, now: i32) {
        match effect {
            Appendage::HellOfHeal { percent, duration } => {
                self.heal_checks.push(HellOfHeal { percent, info: AppendageInfo::new(now, duration), previous: 0 });
            }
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
                        order: crate::character::appendage_order(),
                        source: Some(source.key),
                        change,
                        info: AppendageInfo::new(now, duration),
                    });
                }
            }
            // AF0C32 先核对 +34 的来源，再逐个比较能力、百分号和数值。声明的时间不参与匹配。
            Appendage::Delete { changes, .. } => {
                crate::global::status::RemoveChangeStatus(self, source.key, &changes);
            }
            Appendage::Pull { duration, speed } => {
                self.pulls.retain(|p| p.source != source.key);
                self.pulls.push(Pull {
                    source: source.key,
                    anchor: source.position,
                    speed,
                    info: AppendageInfo::new(now, duration),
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
    /// 5B8FF0 在 578EA0 判定到期之前按本帧增加量请求 HP，基准保存扣减前的值。
    pub(crate) fn advance_hell_of_heal(&mut self, now: i32, health: i32) -> i32 {
        let mut hp = health;
        self.heal_checks.retain_mut(|effect| {
            if hp <= 0 { return false; }
            let last = std::mem::replace(&mut effect.previous, hp);
            if last != 0 && hp > last {
                hp = hp.wrapping_sub((hp - last).wrapping_mul(effect.percent) / 100);
            }
            !effect.info.expired(now)
        });
        hp
    }

    /// 怪物没有牵引和能力变化时也须保留受体的恢复检查。
    pub(crate) fn checks_healing(&self) -> bool {
        !self.heal_checks.is_empty()
    }

    /// 5BF1A0 安装时从 PVF 读取原动画。独立时钟随本条附加对象回收。
    pub fn advance_visuals(&mut self, pvf: &dnf_pvf::Archive, now: i32) -> Result<()> {
        use crate::{
            animation::AnimationClip,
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
                    animation: CreateAnimation(clip.into(), record.start)?,
                    owner: None,
                    height_rate: None,
                    attachment_layer: None,
                    back: false,
                });
            }
            if let Some(layer) = &mut record.layer {
                ProcAnimation(&mut layer.animation, now)?;
            }
        }
        Ok(())
    }

    /// 5BF240 的声音清理依据附加对象的寿命，动画播完也仍可能持有声音。
    pub(crate) fn has_mind_control(&self) -> bool {
        !self.mind.is_empty()
    }

    /// 47F16B..47F1D0 移除类别 AC 的附加对象，结束与换房共用声组清理。
    pub(crate) fn end_mind_control(&mut self) -> bool {
        let active = self.has_mind_control();
        self.mind.clear();
        active
    }

    /// 5BF140 只在前层绘制，受体屏幕坐标已减去当前 Z。
    pub fn layers(&self) -> impl Iterator<Item = &crate::character::active_status::StatusLayer> {
        self.mind
            .iter()
            .filter_map(|m| m.layer.as_ref())
            .filter(|l| !IsEnd(&l.animation))
    }

    /// 5B6EC1 查找有效 CNDisease，扩散实例只得到剩余时间和伤害，不再持有传播列表。
    pub fn infect(&mut self, s: Spread, now: i32) {
        if self.diseases.is_empty() && s.duration > 0 {
            self.diseases
                .push(Disease::new(s.source, now, s.duration, s.damage, None));
        }
    }
    /// 477160 的常驻附加与 ACT 变化共用角色挂接序号，已挂接来源原地更新时保持原位置。
    pub(crate) fn ordered_changes(&self) -> impl Iterator<Item = (u64, &[ChangeStatus])> {
        crate::character::merge_status_changes(
            self.modifiers
                .iter()
                .map(|m| (m.order, std::slice::from_ref(&m.change))),
            self.native_changes
                .iter()
                .map(|m| (m.order, m.changes.as_slice())),
        )
    }

    /// 6C1DE0 的绘制投影由绘制门决定是否生效，每帧刷新不构成一次新挂接。
    pub(crate) fn visible_changes(&self) -> impl Iterator<Item = &ChangeStatus> {
        self.draw_changes
            .iter()
            .filter(|entry| entry.2.active())
            .flat_map(|entry| &entry.3)
    }

    /// 与装备光环一起投影，每次都从稳定的基础属性重算。
    pub fn changes(&self) -> impl Iterator<Item = &ChangeStatus> {
        self.ordered_changes()
            .flat_map(|(_, rows)| rows)
            .chain(self.visible_changes())
    }
    /// 5B6054 检查期限。普通 ACT 附加属性没有额外的 +5C 分类。
    pub fn timed_changes(&self) -> impl Iterator<Item = &ChangeStatus> {
        self.modifiers.iter().filter(|m| m.info.getValidTime() != 0).map(|m| &m.change)
    }
    /// 按附加对象实际使用的期限向状态栏提供剩余毫秒，不修改对象及计时起点。
    pub fn timed_statuses(&self, now: i32) -> impl Iterator<Item = (&ChangeStatus, i32)> {
        self.modifiers.iter().filter_map(move |m| Some((&m.change, m.info.remaining(now)?)))
    }

    /// 5B6054..5B6061 非零期限或非零分类都能登记。常驻项随实际来源退出，不产生倒计时。
    pub fn status_changes(&self, now: i32) -> impl Iterator<Item = (&ChangeStatus, Option<i32>)> {
        self.timed_statuses(now).map(|(row, time)| (row, Some(time)))
            .chain(self.native_changes.iter().filter(|entry| entry.category != 0)
                .flat_map(|entry| entry.changes.iter().map(|row| (row, None))))
    }
    /// 过门只保留自身计时的能力变化，旧地图的牵引、传染和控制关系解除。
    pub(crate) fn change_room(&mut self, now: i32) {
        self.revenge = Default::default();
        self.elemental_weak=Default::default();
        self.native_changes.clear();
        self.draw_changes.clear();
        self.modifiers.retain_mut(|m| m.change_room(now));
        self.pulls.clear();
        self.mind.clear();
        self.diseases.clear();
        self.heal_checks.clear();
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
        self.revenge.expire(now);
        self.expire_modifiers(now);
        self.pulls.retain_mut(|pull| pull.advance(me, actors, now, &mut out, &mut passable));
        self.diseases
            .retain_mut(|d| d.advance(me, actors, now, &mut out));
        out
    }
}
impl Pull {
    /// 5BBED0 来源先消失时立即撤销。AF359F 达到期限仍可结算最后一次三十毫秒的位移。
    fn advance(
        &mut self, me: Candidate, actors: &[Candidate], now: i32, out: &mut Update,
        passable: &mut impl FnMut([i32; 3]) -> bool,
    ) -> bool {
        if !actors.iter().any(|a| a.key == self.source && a.alive) {
            return false;
        }
        let dt = now.wrapping_sub(self.last);
        if dt >= 30 {
            self.last = now;
            let from = out.position.unwrap_or(me.position);
            if let Some(to) = self.destination(from, dt, passable) {
                out.position = Some(to);
            }
        }
        !self.info.expired(now)
    }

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
                    && me.getDistance(a, false) <= host.radius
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
            let cumulative = GetUniformVelocity(0., total as f32, elapsed, self.duration);
            let amount = cumulative.wrapping_sub(self.applied);
            out.disease_numbers.push(amount);
            out.damage=out.damage.wrapping_add(amount);
            self.applied = cumulative;
            self.next = now.wrapping_add(500);
        }
        elapsed <= self.duration
    }
}
