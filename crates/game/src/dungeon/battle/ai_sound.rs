//! 7C22C0 的构造声音与 CNAIMonster 的 MOB 声音使用同一对象身份和状态入口。
mod constructor;

use super::*;
use crate::global::object::IsBoss;
use crate::random::{INITIAL_GLOBAL_RANDOM_SEED, SeededRandom, next_time_random};
use std::borrow::Cow;

/// 原对象 +1F3C、+1F7C、+1FF4、+20E4、+2698 与 +29F8。create 是构造时直接调用 +118。
struct Slots {
    entry: Option<&'static str>,
    damage: Option<&'static str>,
    die: Option<&'static str>,
    attack: Option<&'static str>,
    appear: Option<&'static str>,
    ambient: Option<&'static str>,
    create: Option<&'static str>,
    wake: Option<&'static str>,
    pursuit: Option<&'static str>,
}

const EMPTY: Slots = Slots {
    entry: None,
    damage: None,
    die: None,
    attack: None,
    appear: None,
    ambient: None,
    create: None,
    wake: None,
    pursuit: None,
};

/// 80D0DA 读取 +30CC，80B76F 读取 +30E8。守卫在父类之后覆写这两个槽。
pub(super) fn soldier_sounds(id: u16) -> (Option<&'static str>, Option<&'static str>) {
    let slots = constructor::for_id(id);
    (slots.wake, slots.pursuit)
}

/// 5132D6 先读 MOB，派生构造器再写 +1F7C。7A6E20 只取最终值。
pub(super) fn damage_sound(doc: &Doc, id: u16) -> Option<Cow<'static, str>> {
    constructor::for_id(id)
        .damage
        .map(Cow::Borrowed)
        .or_else(|| {
            doc.last("[damage sound]")?
                .values
                .first()
                .filter(|s| !s.is_empty())
                .cloned()
                .map(Cow::Owned)
        })
}

#[derive(Clone, Copy)]
enum Sound {
    Ambient,
    Appear,
    Attack,
    Die,
}

pub(super) struct Sounds([Option<String>; 4]);

impl Sounds {
    /// 903F80…9040AC 逐次覆盖四个标签，513219…51334D 只安装非空名称。
    pub(super) fn load(doc: &Doc, id: u16) -> Option<Box<Self>> {
        if !native_rtti::ai_monster(id.into()) {
            return None;
        }
        let tags = [
            "[ambient sound]",
            "[appear sound]",
            "[attack sound]",
            "[die sound]",
        ]
        .map(|name| {
            doc.last(name)?
                .values
                .first()
                .filter(|s| !s.is_empty())
                .cloned()
        });
        tags.iter()
            .any(Option::is_some)
            .then(|| Box::new(Self(tags)))
    }

    /// 读取同一个模板中的声音，保留空槽位置。
    fn tag(&self, kind: Sound) -> Option<&str> {
        self.0[kind as usize].as_deref()
    }
}

/// 507E70 的计时器独立于 CNAIMonster 的组 16 环境循环。
struct Ambient {
    name: &'static str,
    next: i32,
    random: SeededRandom,
}

impl Ambient {
    /// 7DD5C9、7FC74B、80052F、803206 均传入 5000 和 10000。声音随机序列不推进战斗抽取。
    fn new(name: &'static str, now: i32, identity: [u16; 2]) -> Self {
        let object = u32::from(identity[0]) << 16 | u32::from(identity[1]);
        let mut timer = Self {
            name,
            next: now,
            random: SeededRandom {
                seed: INITIAL_GLOBAL_RANDOM_SEED.wrapping_add(object),
            },
        };
        timer.restart(now);
        timer
    }

    /// 507EB4 与 504331 都对半开区间取余，超过多个周期仍只从当前时刻重启一次。
    fn restart(&mut self, now: i32) {
        let roll = next_time_random(None, &mut self.random, &mut || now as u32);
        self.next = now.wrapping_add(5000 + (roll % (10000 - 5000)) as i32);
    }
}

/// 50B54C 首次见敌只消费一次。无坐标的领主语音保留来源，便于在死亡时撤销后续循环。
#[derive(Default, PartialEq)]
enum FirstTarget {
    #[default]
    Waiting,
    BossPending,
    BossPlaying,
    Finished,
}

#[derive(Default)]
pub(super) struct Playback {
    started: bool,
    first_target: FirstTarget,
    ambient: bool,
    entry: Option<&'static str>,
    entry_submitted: bool,
    timer: Option<Box<Ambient>>,
    pending: Vec<Sound>,
    queued: Vec<String>,
    submitted: Vec<String>,
}

impl Monster {
    /// 7EE537、872C38、8756C4 在构造时直接调用 +118。等待首次取得目标的 +2698 另存。
    pub(super) fn install_constructor_sounds(&mut self, now: i32) {
        let slots = constructor::for_id(self.info.monster_index);
        self.ai_sound.entry = slots.entry;
        self.native.first_target_sound = slots.appear;
        if let Some(tag) = slots.create {
            self.native.sound_groups.push((-1, Some(tag)));
        }
        if let Some(tag) = slots.ambient {
            self.ai_sound.timer = Some(Box::new(Ambient::new(tag, now, self.identity())));
        }
    }

    /// 4BDD19 只在初次安装对象时提交第 0 组。BEA165 将末参作为首次发声延迟。
    pub fn take_entry_sound(&mut self) -> Option<(i32, &'static str, i32)> {
        if self.acknowledged || self.hp <= 0 {
            return None;
        }
        let tag = self.ai_sound.entry.take()?;
        self.ai_sound.entry_submitted = true;
        Some((0, tag, 5000))
    }

    /// 50E4E5 只在状态 0 检查 5042C0，原版站立与步行共用此状态。
    pub(super) fn advance_ambient_sound(&mut self, now: i32) {
        if matches!(self.state, State::Waiting | State::Moving)
            && !self.acknowledged
            && self.hp > 0
            && let Some(timer) = &mut self.ai_sound.timer
            && now.wrapping_sub(timer.next) >= 0
        {
            self.native.sound_groups.push((-1, Some(timer.name)));
            timer.restart(now);
        }
    }

    /// 7AD9B1 首次更新播放组 16。50B54C 与 7ADA55 都等首次取得目标，类型 3 和 8 走全局。
    pub(super) fn advance_ai_sound(&mut self) {
        if self.acknowledged || self.hp <= 0 || self.death.is_some() {
            return;
        }
        let has_target = self.action_target().is_some();
        let tags = self.data.ai_sound.as_deref();
        let sound = &mut self.ai_sound;
        if !sound.started {
            sound.started = true;
            if tags.and_then(|t| t.tag(Sound::Ambient)).is_some() {
                sound.pending.push(Sound::Ambient);
                sound.ambient = true;
            }
        }
        if sound.first_target == FirstTarget::Waiting && has_target {
            sound.first_target = FirstTarget::Finished;
            if IsBoss(self.info.monster_type) {
                sound.first_target = FirstTarget::BossPending;
            } else if let Some(tag) = self.native.first_target_sound.take() {
                self.native.sound_groups.push((-1, Some(tag)));
            } else if tags.and_then(|t| t.tag(Sound::Appear)).is_some() {
                sound.pending.push(Sound::Appear);
            }
        }
    }

    /// 50B581 的 4498C0 不带坐标。保留领主身份只用于清理该实例，死亡音效仍由 +1FF4 单独播放。
    fn take_boss_appear_audio(&mut self) -> Option<([u16; 2], Option<&str>)> {
        match self.ai_sound.first_target {
            FirstTarget::Waiting | FirstTarget::Finished => return None,
            FirstTarget::BossPlaying | FirstTarget::BossPending
                if self.acknowledged || self.hp <= 0 || self.death.is_some() =>
            {
                let stop = self.ai_sound.first_target == FirstTarget::BossPlaying;
                self.ai_sound.first_target = FirstTarget::Finished;
                return stop.then(|| (self.identity(), None));
            }
            FirstTarget::BossPlaying => return None,
            FirstTarget::BossPending => {}
        }
        self.ai_sound.first_target = FirstTarget::Finished;
        let tag = self.native.first_target_sound.take().or_else(|| {
            self.data.ai_sound.as_deref()?.tag(Sound::Appear)
        })?;
        self.ai_sound.first_target = FirstTarget::BossPlaying;
        Some((self.identity(), Some(tag)))
    }

    /// 4CB7EE、4CAE0F 在安装状态时执行，命中、动作结束和后到的频道确认都不重播。
    pub(super) fn ai_state_sound(&mut self) {
        let slots = constructor::for_id(self.info.monster_index);
        let (kind, native) = match self.state {
            State::Attack(_) => (Sound::Attack, slots.attack),
            State::Down if self.death.is_some() => (Sound::Die, slots.die),
            _ => return,
        };
        if let Some(tag) = native {
            self.native.sound_groups.push((-1, Some(tag)));
        } else if self
            .data
            .ai_sound
            .as_deref()
            .and_then(|t| t.tag(kind))
            .is_some()
        {
            self.ai_sound.pending.push(kind);
        }
        if matches!(kind, Sound::Die) {
            self.cancel_entry_sound();
        }
        // 87511E…8751A7 按原攻击号区分挥击与撕咬。接收 05 也走这一入口。
        if let State::Attack(i) = self.state
            && native_rtti::ai_mode_callback(self.info.monster_index) == 0x8752E0
        {
            match self.data.skills[i].index {
                0 => self.native.sound_groups.push((-1, Some("R_KATANAA"))),
                1 => self
                    .native
                    .sound_groups
                    .extend([(-1, Some("R_DOG_ATK_V")), (-1, Some("DOG_BITE"))]),
                _ => {}
            }
        }
    }

    /// 4CAE37 在死亡声之后停止自身组 0，未到期的进场声音同时撤销。
    fn cancel_entry_sound(&mut self) {
        self.ai_sound.entry = None;
        if std::mem::take(&mut self.ai_sound.entry_submitted) {
            self.native.sound_groups.push((0, None));
        }
    }

    /// 875828…875859 的 +268 在调用 507FA0 前检查状态 8、+20DC 原槽零和非 STUCK。
    pub(super) fn body_contact_sound(&mut self, stuck: bool) {
        if !stuck
            && let State::Attack(i) = self.state
            && self.data.skills[i].index == 0
            && native_rtti::ai_mode_callback(self.info.monster_index) == 0x8752E0
        {
            self.native.sound_groups.push((-1, Some("DOG_HIT")));
        }
    }

    /// 7AB440 在自身注销时停止组 16，其他对象的同组声音不受影响。
    pub(super) fn stop_ai_sound(&mut self) {
        if self.acknowledged {
            self.cancel_entry_sound();
            if std::mem::take(&mut self.ai_sound.ambient) {
                self.native.sound_groups.push((16, None));
                self.ai_sound
                    .pending
                    .retain(|s| !matches!(s, Sound::Ambient));
            }
        }
    }
}

impl Playback {
    /// 记录当前实体帧通知，交付前换动作也保留进入该帧时绑定的原声音。
    pub(super) fn play(&mut self, tag: &str) {
        if !tag.is_empty() {
            self.queued.push(tag.to_owned());
        }
    }

    /// 模板与已交付帧声音都保留到本次借用结束，下一次领取不会重放。
    pub(super) fn drain<'a>(
        &'a mut self,
        tags: Option<&'a Sounds>,
    ) -> impl Iterator<Item = (i32, &'a str)> {
        self.submitted.clear();
        std::mem::swap(&mut self.queued, &mut self.submitted);
        self.pending
            .drain(..)
            .filter_map(move |kind| {
                let group = if matches!(kind, Sound::Ambient) {
                    16
                } else {
                    -1
                };
                Some((group, tags?.tag(kind)?))
            })
            .chain(self.submitted.iter().map(|tag| (-1, tag.as_str())))
    }
}

type ObjectAudio<S> = ([u16; 2], i32, i32, Option<S>);

/// 注销先于本帧混音时才另存字符串，避免丢失最后一帧的 ANI、ACT、MOB 和停止组。
#[derive(Default)]
pub(super) struct Retired {
    pending: Vec<ObjectAudio<String>>,
    submitted: Vec<ObjectAudio<String>>,
    boss_stops: Vec<[u16; 2]>,
}

impl Retired {
    /// 在释放模板和实例前取走声音，同时保存原身份和注销时的位置。
    pub(super) fn capture(&mut self, monster: &mut Monster) {
        if monster.ai_sound.first_target == FirstTarget::BossPlaying {
            self.boss_stops.push(monster.identity());
            monster.ai_sound.first_target = FirstTarget::Finished;
        }
        monster.emit_object_audio(|(id, x, group, tag)| {
            self.pending.push((id, x, group, tag.map(str::to_owned)))
        });
    }
}

impl Monster {
    /// 活动对象和已注销对象共用领取顺序，MOB 的伤害次数与模板名分开存放。
    fn emit_object_audio<'a>(&'a mut self, mut emit: impl FnMut(ObjectAudio<&'a str>)) {
        let id = self.identity();
        let x = self.position()[0];
        for (group, tag) in self.object_audio() {
            emit((id, x, group, tag));
        }
        if let Some(Cow::Owned(tag)) = &self.data.reaction.damage_sound {
            for _ in 0..std::mem::take(&mut self.reaction.pending_sounds) {
                emit((id, x, -1, Some(tag)));
            }
        }
        for (group, tag) in self.ai_sound.drain(self.data.ai_sound.as_deref()) {
            emit((id, x, group, Some(tag)));
        }
    }
}

impl Battle {
    /// 同号对象重新创建时先停旧实例，再提交新实例的首次见敌声。
    pub fn take_boss_appear_audio(&mut self) -> impl Iterator<Item = ([u16; 2], Option<&str>)> {
        self.retired_audio.boss_stops.drain(..).map(|id| (id, None))
            .chain(self.monsters.iter_mut().filter_map(Monster::take_boss_appear_audio))
    }

    /// 同帧内先交付已注销实例，再交付在场实例。返回的名称借用到下一次战斗更新。
    pub fn take_object_audio(&mut self) -> Vec<([u16; 2], i32, i32, Option<&str>)> {
        let retired = &mut self.retired_audio;
        retired.submitted.clear();
        std::mem::swap(&mut retired.pending, &mut retired.submitted);
        let mut output: Vec<_> = retired
            .submitted
            .iter()
            .map(|(id, x, group, tag)| (*id, *x, *group, tag.as_deref()))
            .collect();
        for monster in &mut self.monsters {
            monster.emit_object_audio(|event| output.push(event));
        }
        output
    }
}
