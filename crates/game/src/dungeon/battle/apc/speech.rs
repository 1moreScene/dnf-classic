//! 4D0840 和 4D0A20 共用坐标种子、候选顺序及角色气泡。每个角色只保留最后一次命中的发言。
use crate::character::state::CharacterState;
use crate::global::object::GetState;
use super::*;
use crate::random::SeededRandom;
use dnf_pvf::{
    character::TextValue,
    monster::ai::character::{Character, Selector, Situation},
};

#[derive(Default)]
pub(super) struct SpeechState {
    pub(super) target: Option<[u16; 2]>,
    state: CharacterState,
    attack: Option<usize>,
    pending: Option<TextValue>,
}

/// 89F83D / 89F8FD 按键名称取首个同名登记，数字索引直接使用。
fn matches_key(c: &Character, selector: &Selector, index: usize) -> bool {
    match selector {
        Selector::Number(n) => usize::try_from(*n) == Ok(index),
        Selector::Name(name) => c.keys.iter().position(|k| k.name == *name) == Some(index),
    }
}

impl SpeechState {
    /// 4D0AE3 和 4D090B 均以 X + Y + 对象号初始化局部种子，不推进思考随机序列。
    fn trigger(
        &mut self,
        c: &Character,
        p: &PlayerCharacter,
        condition: impl Fn(&Situation) -> bool,
    ) {
        let Some(group) = c.profile.speech.last() else {
            return;
        };
        let Some([_, id]) = p.runtime.network_identity else {
            return;
        };
        let [x, y, _] = p.runtime.position();
        let seed = x.wrapping_add(y).wrapping_add(i32::from(id)) as u32;
        let roll = SeededRandom { seed }.next_value() % 100;
        let mut sum = 0u32;
        for line in group.iter().filter(|line| condition(&line.situation)) {
            let Some(chance) = line.probability else {
                continue;
            };
            sum = sum.wrapping_add(chance as u32);
            if roll < sum {
                self.pending = Some(line.text.clone());
                break;
            }
        }
    }
    /// 544D12 和 544D90 只在有无目标跨界时发言，目标间直接切换不触发。
    pub(super) fn target(&mut self, c: &Character, p: &PlayerCharacter, id: Option<[u16; 2]>) {
        if id.is_some() != self.target.is_some() {
            self.trigger(c, p, |s| {
                if id.is_some() {
                    *s == Situation::Appear
                } else {
                    *s == Situation::Disappear
                }
            });
        }
        self.target = id;
    }
    /// 4D0ED0 立即查询 +95C，另在 +BA8 保存供攻击入口使用的键号。
    pub(super) fn key(&mut self, c: &Character, p: &PlayerCharacter, key: usize) {
        self.attack = Some(key);
        self.trigger(
            c,
            p,
            |s| matches!(s,Situation::Key(k) if matches_key(c,k,key)),
        );
    }
    /// 4D1770、4D12DF 读取后清空挂起键号，避免同一次攻击出招和技能通知重复发言。
    pub(super) fn attack(&mut self, c: &Character, p: &PlayerCharacter) {
        if let Some(key) = self.attack.take() {
            self.trigger(
                c,
                p,
                |s| matches!(s,Situation::Attack(k) if matches_key(c,k,key)),
            );
        }
    }
    /// 4D1762 分派新状态；4D188D 的站立事件只从状态一返回时触发。
    pub(super) fn update(&mut self, c: &Character, p: &PlayerCharacter) {
        let state = GetState(&p.runtime.action);
        let previous = std::mem::replace(&mut self.state, state);
        if state == previous {
            return;
        }
        match state {
            CharacterState::Standing if previous == CharacterState::SittingMotion => self.trigger(c, p, |s| *s == Situation::Stand),
            CharacterState::Knockback => self.trigger(c, p, |s| *s == Situation::Damage),
            CharacterState::Dead => self.trigger(c, p, |s| *s == Situation::Die),
            CharacterState::NormalAttack => self.attack(c, p),
            _ => {}
        }
    }
}
impl Apc {
    /// 4CE14D → 539A70 只交给本角色的气泡，不提交聊天频道。
    pub fn take_speech(&mut self) -> Option<TextValue> {
        self.speech.pending.take()
    }
}
