//! 声音和业务通知分别消费。输入边沿、ANI 帧、场景重建均不访问设备。
use super::{Command, Group, Volume};
use crate::scene::{ControlId, Scene};
use anyhow::Result;
use std::collections::BTreeMap;

// 公共站立和奔跑入口分别用组 1 和 16 管理循环，离场时不会再经过动作切换。
const WALK_GROUP: i32 = 1;
const RUN_GROUP: i32 = 16;

#[derive(Default, serde::Serialize)]
pub struct SceneAudio {
    pub stage: Vec<String>,
    pub listener: i32,
    pub(super) commands: Vec<Command>,
    #[serde(skip)]
    buttons: BTreeMap<usize, &'static str>,
    #[serde(skip)]
    hover: BTreeMap<usize, &'static str>,
    #[serde(skip)]
    last_hover: Option<usize>,
    #[serde(skip)]
    interface_loops: BTreeMap<i32, &'static str>,
}

impl SceneAudio {
    /// 只取走本帧未交付的命令；不消费业务控件事件或常驻场景。
    pub fn drain(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.commands)
    }

    /// 页面切换时保留尚未交付的点击和帧通知，旧的场景声明不带入新页。
    pub(crate) fn inherit(&mut self, old: &mut Self) {
        self.interface_loops = std::mem::take(&mut old.interface_loops);
        if !old.commands.is_empty() {
            old.commands.append(&mut self.commands);
            self.commands = old.drain();
        }
    }

    /// 4498C0 / 449910 的无对象组。只在声明改变时启停，控件重建不会重启循环。
    pub(crate) fn interface_loop(&mut self, id: i32, tag: Option<&'static str>) -> bool {
        if self.interface_loops.get(&id).copied() == tag {
            return false;
        }
        let group = Group::Object(0xffff, id);
        if self.interface_loops.remove(&id).is_some() {
            self.commands.push(Command::Stop(group));
        }
        if let Some(tag) = tag {
            self.interface_loops.insert(id, tag);
            self.commands.push(Command::Play {
                tag: tag.into(),
                group,
                x: None,
            });
        }
        true
    }

    /// 设置两路客户端音量，不通过游戏网络发送。
    pub fn set_volume(&mut self, volume: Volume) {
        self.commands.push(Command::Volume(volume));
    }

    /// 同一张地图重建全部角色时停止旧对象的声音，保留界面和地图。
    pub(crate) fn stop_objects(&mut self) {
        self.commands.push(Command::StopObjects);
    }

    /// 同一地图只移除一名队员时，停止该角色正在播放或等待中的两组脚步声。
    pub(crate) fn stop_actor_loops(&mut self, owner: u32) {
        for group in [WALK_GROUP, RUN_GROUP].into_iter().chain(
            dnf_game::character::active_status::ActiveStatus::ALL
                .into_iter()
                .filter_map(|s| s.sound_group().map(|(_, g)| g)),
        ) {
            self.commands
                .push(Command::Stop(Group::Object(owner, group)));
        }
    }

    /// 只在管理器实际打开或关闭窗口之后播放一次。
    pub(crate) fn windows_changed(&mut self, before: usize, after: usize) {
        match after.cmp(&before) {
            std::cmp::Ordering::Greater => self.play("WINDOW_SHOW"),
            std::cmp::Ordering::Less => self.play("WINDOW_CLOSE"),
            std::cmp::Ordering::Equal => {}
        }
    }

    /// 消费已完成物理与粒子更新的角色输出。声音组按对象分开，避免第二个角色停止第一个角色的脚步。
    pub(crate) fn actor(
        &mut self,
        owner: u32,
        actor: &mut dnf_game::jobs::player::PlayerCharacter,
    ) {
        use dnf_game::character::runtime_resources::ActionOutput;
        let x = actor.runtime.position()[0];
        for output in actor.runtime.resources.outputs.drain(..) {
            let (tag, group) = match output {
                ActionOutput::WalkingLoop(tag) => (tag, WALK_GROUP),
                ActionOutput::RunningLoop(tag) => (tag, RUN_GROUP),
                ActionOutput::SoundResource(tag) => (tag, -1),
                ActionOutput::StatusLoop(tag, group) => (tag, group),
                ActionOutput::GlobalSound(tag) => {
                    self.play(&tag);
                    continue;
                }
                ActionOutput::StopSoundGroup(group) => {
                    self.commands
                        .push(Command::Stop(Group::Object(owner, group)));
                    continue;
                }
                _ => continue,
            };
            if !tag.is_empty() {
                self.commands.push(Command::Play {
                    tag,
                    group: Group::Object(owner, group),
                    x: (x != self.listener).then_some(x),
                });
            }
        }
        for (object, position, _, command) in actor.objects.outputs.drain(..) {
            if matches!(command, dnf_game::action::Command::StopSound) {
                self.commands.push(Command::Stop(Group::Object(object, -1)));
            } else if let dnf_game::action::Command::Sound(tag) = command {
                self.commands.push(Command::Play {
                    tag,
                    group: Group::Object(object, -1),
                    x: Some(position[0]),
                });
            }
        }
    }

    /// 831F92 和 832A55 用对象自己的 16 组播放，按双字身份区分各台载具。
    pub(crate) fn vehicle(&mut self,identity:[u16;2],x:i32,sound:Option<&str>){
        let group=Group::Object((u32::from(identity[0])<<16)|u32::from(identity[1]),16);
        self.commands.push(match sound{
            Some(tag)=>Command::Play{tag:tag.into(),group,x:Some(x)},
            None=>Command::Stop(group)
        });
    }

    /// 639220 的水声必须随同一 MAP 行的停止命令结束，不能进入界面音效组。
    pub(crate) fn map_object(&mut self, object: u32, x: i32, command: dnf_game::action::Command) {
        let group = Group::Object(object, 0x1e83);
        match command {
            dnf_game::action::Command::Sound(tag) => self.commands.push(Command::Play {
                tag,
                group,
                x: Some(x),
            }),
            dnf_game::action::Command::StopSound => self.commands.push(Command::Stop(group)),
            _ => {}
        }
    }

    /// 对应无世界坐标的 4498C0 入口，空标签不产生声音。
    pub fn play(&mut self, tag: &str) {
        if !tag.is_empty() {
            self.commands.push(Command::Play {
                tag: tag.to_owned(),
                group: Group::Interface,
                x: None,
            });
        }
    }

    /// 普通控件成功激活后的声音可由所属页面替换或交给后续业务结果。
    pub(crate) fn activate(&mut self, id: ControlId) {
        self.play(
            self.buttons
                .get(&id.index())
                .copied()
                .unwrap_or("CLICK_BUTTON2"),
        );
    }

    /// 同一命中连续移动只触发一次；离开或失焦允许下一次进入。
    pub(crate) fn hover(&mut self, id: Option<usize>) {
        if self.last_hover != id
            && let Some(tag) = id.and_then(|i| self.hover.get(&i).copied())
        {
            self.play(tag);
        }
        self.last_hover = id;
    }

    /// 隐藏、禁用和销毁命中控件时清除移入记录，其他控件的悬停不受影响。
    pub(crate) fn cancel_hover(&mut self, index: usize) {
        if self.last_hover == Some(index) {
            self.last_hover = None;
        }
    }
}

impl Scene {
    /// 把声音绑定到控件实例，避免按名称、图像路径或坐标猜测业务。
    pub fn set_button_audio(
        &mut self,
        id: ControlId,
        click: &'static str,
        hover: Option<&'static str>,
    ) -> Result<()> {
        self.state(id)?;
        self.audio.buttons.insert(id.index(), click);
        self.audio.hover.remove(&id.index());
        if let Some(tag) = hover {
            self.audio.hover.insert(id.index(), tag);
        }
        Ok(())
    }
}
