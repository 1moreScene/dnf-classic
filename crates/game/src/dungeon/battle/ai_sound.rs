//! CNAIMonster 的 MOB 声音随战斗实例派发，ACT 的帧音效继续用动作自己的帧时钟。
use crate::global::object::IsBoss;
use super::*;
use crate::character::runtime_resources::ActionOutput;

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
        // 86C595、8614D1 在 MOB 之后写入 +1FF4 和 +20E4。4CB7EE 在读取攻击编号前播放。
        let native = match id {
            id if native_rtti::hakudo(id) => Some(("R_THIEF_KNIFE_HIT", "HAKUDO_DIE")),
            1013 | 55010 => Some(("R_AMAZONES_ATK", "AMAZONES_DIE")),
            id if attack_motion::ice_tiger::family(id) => Some(("R_ICETIGER_ATK", "ICETIGER_DIE")),
            _ => None,
        };
        if let Some((attack, die)) = native {
            return Some(Box::new(Self([
                None,
                None,
                Some(attack.to_owned()),
                Some(die.to_owned()),
            ])));
        }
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

#[derive(Default)]
pub(super) struct Playback {
    started: bool,
    found: bool,
    ambient: bool,
    pending: Vec<Sound>,
}

impl Monster {
    /// 7AD9B1 首次更新播放组 16。7ADA55 等首次取得实际目标后播放出现声并清空该槽。
    pub(super) fn advance_ai_sound(&mut self, player: &mut PlayerCharacter) {
        let Some(tags) = self.data.ai_sound.as_deref() else {
            return;
        };
        let sound = &mut self.ai_sound;
        if self.acknowledged || self.hp <= 0 {
            return;
        }
        if !sound.started {
            sound.started = true;
            if tags.tag(Sound::Ambient).is_some() {
                sound.pending.push(Sound::Ambient);
                sound.ambient = true;
            }
        }
        if !sound.found && self.control.target.is_some() {
            sound.found = true;
            if let Some(tag) = tags.tag(Sound::Appear) {
                if IsBoss(self.info.monster_type) {
                    player
                        .runtime
                        .resources
                        .outputs
                        .push(ActionOutput::GlobalSound(tag.to_owned()));
                } else {
                    sound.pending.push(Sound::Appear);
                }
            }
        }
    }

    /// 4CB7EE、4CAE0F 在安装状态时执行，命中、动作结束和后到的频道确认都不重播。
    pub(super) fn ai_state_sound(&mut self) {
        // 87517E…8751A7 在安装状态 8(1) 时按顺序播放两项，观察端走同一入口。
        if let State::Attack(i) = self.state
            && self.data.skills[i].index == 1
            && native_rtti::ai_mode_callback(self.info.monster_index) == 0x8752E0
        {
            self.native.sounds.extend(["R_DOG_ATK_V", "DOG_BITE"]);
        }
        let Some(tags) = self.data.ai_sound.as_deref() else {
            return;
        };
        let kind = match self.state {
            State::Attack(_) => Sound::Attack,
            State::Down if self.death.is_some() => Sound::Die,
            _ => return,
        };
        if tags.tag(kind).is_some() {
            self.ai_sound.pending.push(kind);
        }
    }

    /// 7AB440 在自身注销时停止组 16，其他对象的同组声音不受影响。
    pub(super) fn stop_ai_sound(&mut self) {
        if self.acknowledged && std::mem::take(&mut self.ai_sound.ambient) {
            self.native.sound_groups.push((16, None));
            self.ai_sound
                .pending
                .retain(|s| !matches!(s, Sound::Ambient));
        }
    }
}

impl Playback {
    /// 按原顺序交给对象音频队列，字符串由模板持有。
    pub(super) fn drain<'a>(
        &mut self,
        tags: Option<&'a Sounds>,
    ) -> impl Iterator<Item = (i32, &'a str)> {
        self.pending.drain(..).filter_map(move |kind| {
            let group = if matches!(kind, Sound::Ambient) {
                16
            } else {
                -1
            };
            Some((group, tags?.tag(kind)?))
        })
    }
}
