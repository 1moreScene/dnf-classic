//! 声音和业务通知分别消费。输入边沿、ANI 帧、场景重建均不访问设备。
use dnf_game::global::object::GetXPos;
use super::{Command, Group, Volume};
use crate::scene::{ControlId, Scene};
use anyhow::Result;
use dnf_game::character::runtime_resources::ActionOutput;
use std::collections::BTreeMap;

// 城镇虚拟角色、战斗角色步行与奔跑分别使用 0、1、16 组。
const TOWN_GROUP: i32 = 0;
const WALK_GROUP: i32 = 1;
const RUN_GROUP: i32 = 16;

#[derive(Default, serde::Serialize)]
pub struct SceneAudio {
    pub stage: Vec<String>,
    /// 不同 MAP 可以使用完全相同的随机音乐集合，重绘同图则保留播放位置。
    #[serde(skip)]
    pub(crate) map: super::AudioMap,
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
    #[serde(skip)]
    room_loops: BTreeMap<i32, &'static str>,
    #[serde(skip)]
    pub(super) spirit_count: usize,
    #[serde(skip)]
    pub(super) spirit_rate: Option<f32>,
    #[serde(skip)]
    town_steps: BTreeMap<u32, (&'static str, i32)>,
    #[serde(skip)]
    fighters: std::collections::BTreeSet<u32>,
}

impl SceneAudio {
    /// CNRDBgmPlayer七号覆盖MAP十号；重建时按当前活动来源选择，不把上个地图的登记带入。
    pub(crate) fn select_bgm(&mut self,kind:i32,tag:Option<&str>) {
        let Some(tag)=tag else{return};
        let mut player=super::CNRDBgmPlayer::default();player.register(10,self.stage.clone());player.change(kind,Some(vec![tag.to_owned()]));
        if let Some((_,tags))=player.selected(){self.stage=tags.to_vec();}
    }
    /// 只取走本帧未交付的命令；不消费业务控件事件或常驻场景。
    pub fn drain(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.commands)
    }

    /// 离屏回放只读战斗角色脚步命令，不提前消费设备队列。
    pub(crate) fn inspect_steps(&self) -> Vec<&Command> {
        self.commands.iter().filter(|command| matches!(command,
            Command::Play { group: Group::Object(_, WALK_GROUP | RUN_GROUP), .. }
            | Command::Stop(Group::Object(_, WALK_GROUP | RUN_GROUP))
        )).collect()
    }

    /// 页面切换时保留尚未交付的点击和帧通知，旧的场景声明不带入新页。
    pub(crate) fn inherit(&mut self, old: &mut Self) {
        self.interface_loops = std::mem::take(&mut old.interface_loops);
        if self.map != old.map {
            // 重建发生在设备提交之前，不让旧地图最后一帧的脚步、物件循环在新图重新启动。
            old.commands.retain(|command| !matches!(command, Command::MusicRate(_))
                && !matches!(command, Command::Play { group, .. } | Command::PlayDelayed { group, .. } if !group.is_interface()));
        } else {
            self.room_loops = std::mem::take(&mut old.room_loops);
            self.spirit_count = old.spirit_count;
            self.spirit_rate = old.spirit_rate;
            for (&owner, &(tag, _)) in &old.town_steps {
                if !self.town_steps.get(&owner).is_some_and(|step| step.0 == tag) {
                    self.commands.push(Command::Stop(Group::Object(owner, TOWN_GROUP)));
                }
            }
            // 同图退席、转为观察者或 APC 消失时，不会再有下一帧动作切换来停组。
            for owner in old.fighters.difference(&self.fighters).copied().collect::<Vec<_>>() {
                self.stop_actor_loops(owner);
            }
        }
        for (&owner, &(tag, x)) in &self.town_steps {
            if self.map != old.map || !old.town_steps.get(&owner).is_some_and(|step| step.0 == tag) {
                self.commands.push(Command::Play {
                    tag: tag.into(),
                    group: Group::Object(owner, TOWN_GROUP),
                    x: (x != self.listener).then_some(x),
                });
            }
        }
        if !old.commands.is_empty() {
            old.commands.append(&mut self.commands);
            self.commands = old.drain();
        }
    }

    /// 4B3037、4B3368 仅在虚拟角色切换移动动画时启停第零组，重绘和转向不重播。
    pub(crate) fn town_step(&mut self, id: u16, tag: &'static str, x: i32) {
        self.town_steps.insert(id.into(), (tag, x));
    }

    /// 登记会在同一张地图上独立创建、移除的战斗角色。
    pub(crate) fn fighter(&mut self, owner: u32) {
        self.fighters.insert(owner);
    }

    /// 4498C0 / 449910 的无对象组。只在声明改变时启停，控件重建不会重启循环。
    pub(crate) fn interface_loop(&mut self, id: i32, tag: Option<&'static str>) -> bool {
        self.set_loop(Group::Object(0xffff, id), id, tag)
    }

    /// 同一房间的多个来源共用一组，逐帧声明时仅在首个创建、最后一个移除时通知设备。
    pub(crate) fn room_loop(&mut self, id: i32, tag: Option<&'static str>) -> bool {
        self.set_loop(Group::Room(id), id, tag)
    }

    /// 无对象声音均使用 4498C0 / 449910，房间和界面的重建寿命不同。
    fn set_loop(&mut self, group: Group, id: i32, tag: Option<&'static str>) -> bool {
        let loops = if matches!(group, Group::Room(_)) {
            &mut self.room_loops
        } else {
            &mut self.interface_loops
        };
        if loops.get(&id).copied() == tag {
            return false;
        }
        if loops.remove(&id).is_some() {
            self.commands.push(Command::Stop(group));
        }
        if let Some(tag) = tag {
            loops.insert(id, tag);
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
    #[cfg(any(test, not(feature = "packaged"), feature = "probe"))]
    pub(crate) fn stop_objects(&mut self) {
        self.room_loops.clear();
        self.spirit_count = 0;
        self.commands.push(Command::StopObjects);
    }

    /// 道场和战场在同一地图内移除怪物，旧对象的延迟、循环与首见声不能留到下一批。
    pub(crate) fn stop_monster(&mut self, identity: [u16; 2]) {
        self.commands.push(Command::StopMonster(identity));
    }

    /// 退席时停止移动、螺旋彗星落等角色声组，未到期的延迟播放也属于原对象。
    pub(crate) fn stop_actor_loops(&mut self, owner: u32) {
        self.commands.push(Command::StopPassive(owner));
        for group in [WALK_GROUP, RUN_GROUP, 7, 8, 14, 15, 18, 19, 24, 0x19].into_iter().chain(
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

    /// 物件的组号限定在来源和实例两级身份内，多枚投射物同帧换动作互不停止。
    pub(crate) fn passive_sound(&mut self, owner:u32, object:u32, x:i32, id:i32, tag:Option<String>) {
        let group=Group::Passive(owner,object,id);
        self.commands.push(match tag {
            Some(tag)=>Command::Play{tag,group,x:Some(x)},
            None=>Command::Stop(group),
        });
    }

    /// 消费已完成物理与粒子更新的角色输出。声音组按对象分开，避免第二个角色停止第一个角色的脚步。
    pub(crate) fn actor(
        &mut self,
        owner: u32,
        actor: &mut dnf_game::jobs::player::PlayerCharacter,
    ) {
        self.actor_outputs(
            owner,
            GetXPos(&actor.runtime),
            actor.runtime.resources.outputs.drain(..),
        );
        for (object, position, _, command) in actor.objects.outputs.drain(..) {
            if let dnf_game::action::Command::MotionSound(id, tag) = command {
                self.passive_sound(owner,object,position[0],id,tag);
            } else if matches!(command, dnf_game::action::Command::StopSound) {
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

    /// APC 使用角色域和对象号组成的身份，不能与同号玩家共用声音组。
    pub(crate) fn apc_owner([domain, id]: [u16; 2]) -> u32 {
        (u32::from(domain) << 16) | u32::from(id)
    }

    /// 消费角色通知的原顺序，确保同一帧内先停旧组再启新组。
    fn actor_outputs(&mut self, owner: u32, x: i32, outputs: impl Iterator<Item = ActionOutput>) {
        for output in outputs {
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
    }

    /// 831F92 和 832A55 用对象自己的 16 组播放，按双字身份区分各台载具。
    pub(crate) fn vehicle(&mut self,identity:[u16;2],x:i32,sound:Option<&str>){
        self.object_sound_group(identity,x,16,sound);
    }

    /// 4498C0 让领主初见声不随横坐标衰减。死亡或注销时只停止该实例的初见声和待播项。
    pub(crate) fn boss_appear(&mut self, identity: [u16; 2], tag: Option<&str>) {
        let group = Group::BossAppear(identity);
        self.commands.push(match tag {
            Some(tag) => Command::Play { tag: tag.into(), group, x: None },
            None => Command::Stop(group),
        });
    }

    /// +118/+158 的对象声音组使用完整世界身份；怪物、载具与角色消费相同的设备命令。
    pub(crate) fn object_sound_group(&mut self,identity:[u16;2],x:i32,number:i32,sound:Option<&str>){
        let group=Group::Object((u32::from(identity[0])<<16)|u32::from(identity[1]),number);
        self.commands.push(match sound{
            Some(tag)=>Command::Play{tag:tag.into(),group,x:Some(x)},
            None=>Command::Stop(group)
        });
    }

    /// 4BDD19 保存发声者当前坐标和原组号，死亡时可用同一身份取消未到期的声音。
    pub(crate) fn delayed_object_sound(&mut self, identity: [u16; 2], x: i32, number: i32, tag: &str, delay_ms: i32) {
        self.commands.push(Command::PlayDelayed {
            tag: tag.into(),
            group: Group::Object(Self::apc_owner(identity), number),
            x: Some(x),
            delay_ms,
        });
    }

    /// 639220 的水声按 MAP 行停止，怪物生成的子物件还须保留来源的完整双字身份。
    pub(crate) fn map_object(&mut self, owner: Option<[u16; 2]>, object: u32, x: i32, command: dnf_game::action::Command) {
        let group = match owner {
            Some(id) => Group::Passive(Self::apc_owner(id), object, 0x1e83),
            None => Group::Object(object, 0x1e83),
        };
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
