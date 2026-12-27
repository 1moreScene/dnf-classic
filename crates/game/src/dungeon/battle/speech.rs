//! 9059E6、5130CB 和 5041D0。模板持有原词条，实例只保存本帧的发言请求。
use super::*;
use dnf_pvf::{character::TextValue, monster::additional::Field};

#[derive(Default)]
pub(super) struct Lines(BTreeMap<i32, Vec<TextValue>>);

impl Lines {
    /// 没有出现与消失台词的模板无需另行扫描角色。
    pub(super) fn tracks_visibility(&self) -> bool {
        self.0.contains_key(&25) || self.0.contains_key(&26)
    }

    /// 905A4A 至 905B39 只有攻击场合用第三列选择组，同一组中的台词按声明次序追加。
    pub(super) fn load(mob: &Doc) -> Result<Self> {
        let mut lines = Self::default();
        if mob.get("[speech on situation]").is_none() {
            return Ok(lines);
        }
        for row in mob.additional() {
            let (_, Field::Speech(entries)) = row? else {
                continue;
            };
            lines.0.clear();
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
                lines.0.entry(group).or_default().push(line);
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
        self.request_speech_with_chance(group,index,random_gate.then_some(15));
    }

    /// 862B63 与 864EB3 在请求固定台词前各有独立概率，不能再叠加 15%。
    pub(super) fn request_speech_with_chance(&mut self, group:i32,index:Option<usize>,chance:Option<u32>) {
        if self.hp <= 0 && group != 22 {
            return;
        }
        let Some(lines) = self.data.speech.0.get(&group) else {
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
        if self.data.speech.0.is_empty() {
            return;
        }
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
                    if chance.is_some_and(|limit|roll()%100>=limit) {
                        continue;
                    }
                    self.data.speech.0[&group].get(index).cloned()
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
