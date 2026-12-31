//! 4C3370/4C35D0 的公共命令图形；51F090 注册与521B70跟随复用独立动画消费者。
use crate::passive_object::{EffectClip,GraphicObject,GraphicReference,ObjectWorld};
use anyhow::Result;
use dnf_pvf::Archive;

pub(crate) struct CommandFeedback {command:EffectClip,received:EffectClip,exclamation:EffectClip}

impl CommandFeedback {
    /// 资源名称来自 D25D68/D25E20，不能以怪物图片或姿势替代命令反馈。
    pub(crate) fn load(pvf:&Archive)->Result<Self> {
        Ok(Self {command:EffectClip::load(pvf,"common/commoneffect/animation/command.ani")?,
            received:EffectClip::load(pvf,"common/commoneffect/animation/commandreceive.ani")?,
            exclamation:EffectClip::load(pvf,"common/commoneffect/animation/exclamation.ani")?})
    }

    /// +8C 写三轴：Y减原浮空高度，Z加缓存身高；+4C→521B70只捕获一次差值，方向保留物理构造默认1。
    pub(crate) fn play(&self,received:bool,world:&mut ObjectWorld,identity:[u16;2],position:[i32;3],
        height:i32,floating:i32,offset:[i32;2],now:i32)->Result<()> {
        let clip=if received {&self.received}else{&self.command};
        Self::play_clip(clip,world,identity,position,height,floating,offset,now)
    }
    /// 4C34A0仅将资源常量换成D25DC0，原登记、位置、跟随与命令图形完全共用。
    pub(crate) fn exclamation(&self,world:&mut ObjectWorld,identity:[u16;2],position:[i32;3],height:i32,floating:i32,now:i32)->Result<()> {
        Self::play_clip(&self.exclamation,world,identity,position,height,floating,[0;2],now)
    }
    /// 三种原反馈保持同一个世界节点和521B70跟随消费者。
    fn play_clip(clip:&EffectClip,world:&mut ObjectWorld,identity:[u16;2],position:[i32;3],height:i32,floating:i32,offset:[i32;2],now:i32)->Result<()> {
        let mut effect=clip.AddDrawOnlyAniFromParent(now,position,[offset[0],offset[1].wrapping_sub(floating),height],true)?;
        // 51F090 的引用对象是来源本体，第六参数零将新图形插到来源之后。
        crate::global::animation::AddObjectTarget(&mut effect, Some(GraphicReference {
            object: GraphicObject::Network(identity),
            before: false,
        }));
        world.effects.push(effect);
        Ok(())
    }
}

#[cfg(test)]
#[path = "object_feedback_test.rs"]
mod tests;
