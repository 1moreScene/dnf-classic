//! 9059E6、5130CB 和 5041D0。模板持有原词条，实例只保存本帧的发言请求。
use super::*;

mod native;
#[cfg(test)]
mod native_test;
use dnf_pvf::{character::TextValue, monster::additional::Field};

#[derive(Default)]
pub(super) struct Lines {
    groups: BTreeMap<i32, Vec<TextValue>>,
    hit_chance: Option<u32>,
}

impl Lines {
    /// 没有出现与消失台词的模板无需另行扫描角色。
    pub(super) fn tracks_visibility(&self) -> bool {
        self.groups.contains_key(&25) || self.groups.contains_key(&26)
    }

    /// 905A4A 至 905B39 只有攻击场合用第三列选择组，同一组中的台词按声明次序追加。
    pub(super) fn load(id: u16, mob: &Doc) -> Result<Self> {
        let mut lines = Self::default();
        if mob.get("[speech on situation]").is_none() {
            return Ok(lines);
        }
        // 824629 在命中入口读吞灵者 D1，概率与组 24 词条的第三列无关。
        if native_rtti::soul_eter(id) {
            lines.hit_chance = Some(mob.field("[int data]")?.integer(1)?.max(0) as u32);
        }
        for row in mob.additional() {
            let (_, Field::Speech(entries)) = row? else {
                continue;
            };
            lines.groups.clear();
            for (situation, text, value) in entries {
                let group = match situation {
                    "[on attack]" => value,
                    "[on damage]" => 21,
                    "[on die]" => 22,
                    "[on revenge]" => 23,
                    "[on etc]" => 24,
                    "[on appear]" => 25,
                    "[on disappear]" => 26,
                    "[on go to help]" => 27,
                    "[on stand]" => 28,
                    _ => 0,
                };
                let line = if text.starts_with('<') {
                    TextValue::reference(text)?
                } else {
                    TextValue::Literal { text: text.into() }
                };
                lines.groups.entry(group).or_default().push(line);
            }
        }
        Ok(lines)
    }
}

pub(super) enum Request {
    Situation {
        group: i32,
        index: usize,
        chance: Option<u32>,
    },
    /// 手动随机选句与 501530 的 15% 是两次独立抽取，顺序见 7DC4B4、7E2851。
    Choice {
        first: usize,
        count: usize,
        gate: Option<u32>,
        reverse: bool,
        random_gate: bool,
    },
    Frame(Arc<crate::action::FrameWeights>, usize),
    Action(String),
    Restart,
}

/// AE4BB3 和 AE4CF5 的帧发言标志随 ACT 实例重置。保留同一更新中旧动作和新动作的先后关系。
#[derive(Default)]
pub(super) struct Queue {
    pending: Vec<Request>,
    played: Vec<usize>,
    last: Option<TextValue>,
    /// 派生类每个实例独立保存首次命令、出现和帧消费标记。ACT 重启不会清除。
    native: native::Instance,
}

impl Queue {
    /// 没有未取发言时立即清空已播放帧，避免空动作排入请求。
    pub(super) fn restart(&mut self) {
        if self.pending.is_empty() {
            self.played.clear();
        } else if !matches!(self.pending.last(), Some(Request::Restart)) {
            self.pending.push(Request::Restart);
        }
    }

    /// 帧和行为发言均按进入动作的先后顺序交给同一气泡。
    pub(super) fn push(&mut self, request: Request) {
        self.pending.push(request);
    }
}

/// 501510 接受原文字或脚本引用。发言对象保留脚本表号，由客户端装载当前语言。
fn action_text(text: &str) -> Option<TextValue> {
    if text.starts_with('<') && text.contains("::") {
        TextValue::reference(text).ok()
    } else {
        Some(TextValue::Literal { text: text.into() })
    }
}

impl Monster {
    /// 5041D0 固定下标越界时不发言，-1 用 X、Y 和对象号的和构造局部种子。
    pub(super) fn request_speech(&mut self, group: i32, index: Option<usize>, random_gate: bool) {
        self.request_speech_with_chance(group, index, random_gate.then_some(15));
    }

    /// 862B63 与 864EB3 在请求固定台词前各有独立概率，不能再叠加 15%。
    pub(super) fn request_speech_with_chance(
        &mut self,
        group: i32,
        index: Option<usize>,
        chance: Option<u32>,
    ) {
        if self.hp <= 0 && group != 22 {
            return;
        }
        let Some(lines) = self.data.speech.groups.get(&group) else {
            return;
        };
        let index = index.unwrap_or_else(|| {
            let [x, y, _] = self.position();
            let seed = x
                .wrapping_add(y)
                .wrapping_add(i32::from(self.identity()[1])) as u32;
            crate::random::SeededRandom { seed }.next_value() as usize % lines.len()
        });
        if index < lines.len() {
            self.speech.push(Request::Situation {
                group,
                index,
                chance,
            });
        }
    }

    /// 先做派生回调的概率检查，再在原下标范围内选择，最后单独执行可选的 501530。
    pub(super) fn request_etc_choice(
        &mut self,
        first: usize,
        count: usize,
        gate: Option<u32>,
        random_gate: bool,
    ) {
        self.queue_etc_choice(first, count, gate, false, random_gate);
    }

    /// 7E2880、7E2962 和 7DC4C8 的二选一在奇数时取第一句，与数组正向索引次序相反。
    pub(super) fn request_etc_pair(&mut self, first: usize, gate: Option<u32>, random_gate: bool) {
        self.queue_etc_choice(first, 2, gate, true, random_gate);
    }

    /// 与固定下标同用本帧请求队列，避免台词随机数侵入战斗和 AI 的抽取。
    fn queue_etc_choice(
        &mut self,
        first: usize,
        count: usize,
        gate: Option<u32>,
        reverse: bool,
        random_gate: bool,
    ) {
        if self.hp > 0
            && count != 0
            && self
                .data
                .speech
                .groups
                .get(&24)
                .is_some_and(|v| first < v.len())
        {
            self.speech.push(Request::Choice {
                first,
                count,
                gate,
                reverse,
                random_gate,
            });
        }
    }

    /// 50E027 通过 50C3F0 统计视野内 111h 敌人，+51C 排除伪装，+400 排除死亡。
    pub(super) fn observe_characters(
        &mut self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
    ) {
        if self.hp <= 0 || self.acknowledged {
            return;
        }
        let seen = self.has_nearby_enemies(player, party, apcs, 0x111, None, 1);
        self.observe_speech_visibility(seen);
    }

    /// 50E03D、50E076 检查 +28EC。抽取失败也记录本次跨越，切换目标不会重发。
    pub(super) fn observe_speech_visibility(&mut self, seen: bool) {
        if seen != self.speech_visible {
            self.speech_visible = seen;
            self.request_speech(if seen { 25 } else { 26 }, None, true);
        }
    }

    /// 50F375、50F3A3、50F587 仅对受击、攻击和死亡抽取 15%，派生类的直接请求另行提交。
    pub(super) fn state_speech(&mut self, previous: State) {
        // 42001、43002 没有台词，仍保留 84C5E3 的同伴通知。
        let dying = self.state == State::Down && self.death.is_some();
        if !dying && self.data.speech.groups.is_empty() {
            return;
        }
        if dying {
            match self.info.monster_index {
                50034 => self.request_speech(24, Some(1), true), // 7E766C
                id if native_rtti::zombie(id) => self.request_speech(24, Some(2), true), // 839607
                _ => {}
            }
        }
        // 7E5F7F 和 83A589 等先发言再进 50EF20，其余绝大多数派生回调随后提交。
        if matches!(self.info.monster_index, 407 | 408)
            && !(matches!(previous, State::Moving | State::Waiting)
                && matches!(self.state, State::Moving | State::Waiting))
        {
            self.request_etc_pair(0, None, true);
        }
        if self.sorceress.is_some() && previous == State::Custom(0) {
            self.leave_sorceress_speech();
        }
        self.common_state_speech(previous);
        self.derived_state_speech(previous);
        if dying {
            self.kinol_death_alert();
        }
    }

    /// 50EF20 公共入口不覆盖同次派生发言的触发条件。
    fn common_state_speech(&mut self, previous: State) {
        let group = match self.state {
            State::Attack(i) if !self.burrowing() => self.data.skills[i].index as i32,
            State::Sitting if previous == State::Damage => 28,
            State::Knockback(_) => 21,
            State::Down => 22,
            _ => return,
        };
        self.request_speech(group, None, true);
    }

    /// 539ADB 在同帧用最后一次成功的台词替换正文，文本解析和气泡寿命交给客户端。
    pub fn take_speech(&mut self, mut roll: impl FnMut() -> u32) -> Option<&TextValue> {
        self.speech.last = None;
        for request in self.speech.pending.drain(..) {
            let line = match request {
                Request::Restart => {
                    self.speech.played.clear();
                    continue;
                }
                Request::Situation {
                    group,
                    index,
                    chance,
                } => {
                    if chance.is_some_and(|limit| roll() % 100 >= limit) {
                        continue;
                    }
                    self.data.speech.groups[&group].get(index).cloned()
                }
                Request::Choice {
                    first,
                    count,
                    gate,
                    reverse,
                    random_gate,
                } => {
                    if gate.is_some_and(|limit| roll() % 100 >= limit) {
                        continue;
                    }
                    let mut offset = if count == 1 {
                        0
                    } else {
                        roll() as usize % count
                    };
                    if reverse {
                        offset = count - 1 - offset;
                    }
                    if random_gate && roll() % 100 >= 15 {
                        continue;
                    }
                    self.data
                        .speech
                        .groups
                        .get(&24)?
                        .get(first + offset)
                        .cloned()
                }
                // AE4CEF 和 AF0D7C 都直接调用 +568，不再叠加 MOB 的 15%。
                Request::Frame(lines, frame) => {
                    if self.speech.played.contains(&frame) {
                        continue;
                    }
                    let Some(text) = lines.choose_with(frame as i32, &mut roll) else {
                        continue;
                    };
                    self.speech.played.push(frame);
                    action_text(text)
                }
                Request::Action(text) => action_text(&text),
            };
            if line.is_some() {
                self.speech.last = line;
            }
        }
        self.speech.last.as_ref()
    }
}
