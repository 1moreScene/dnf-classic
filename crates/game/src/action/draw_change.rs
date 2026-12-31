//! 6C1DE0 的绘制提交门：ANI 可推进，CNChangeStatus 只在真正的前层绘制后安装一次。
use crate::global::animation::GetAnimationFrameIndex;
use super::{Candidate, Key};
use crate::passive_object::{EffectClip, WorldAnimation, GraphicReference, GraphicObject};
use anyhow::Result;
use dnf_pvf::equipment::ChangeStatus;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

/// 逻辑与绘制共享同一附加实例的激活位；重绘或第二次提交不会重复创建属性。
#[derive(Clone, Debug, Default)]
pub struct DrawGate(Arc<AtomicBool>);
impl DrawGate {
    /// 前层 ANI 真正进入画布后置位，回放已激活的图形不累加属性。
    pub fn commit(&self) { self.0.store(true, Ordering::Relaxed); }
    /// 属性消费者直接读取该实例，不依赖下一次地图更新重新投影。
    pub fn active(&self)->bool { self.0.load(Ordering::Relaxed) }
}

struct Record {
    class:u32, source:Key, target:Key, start:i32, duration:i32, changes:Vec<ChangeStatus>,
    gate:DrawGate, graphics:[WorldAnimation;3],
}
/// 附加对象仍由受体身份关联；三份 ANI 与属性子对象共享一条寿命。
#[derive(Default)]
pub(crate) struct DrawChanges { records:Vec<Record> }
impl DrawChanges {
    /// 同类附加先移除受体的旧实例，再保存来源、期限、独立动画和原属性构造参数。
    pub(crate) fn install(&mut self,class:u32,source:Key,target:Key,duration:i32,changes:Vec<ChangeStatus>,clips:&[EffectClip;3],now:i32)->Result<()> {
        self.records.retain(|r|r.class!=class || r.target!=target);
        let mut graphics=Vec::with_capacity(3);
        for clip in clips {let mut graphic=clip.CreateDrawOnlyObject(now,[0;3],true)?;
            let reference = match target {
                Key::Character(id) | Key::Monster(id) => Some(GraphicReference {
                    object: GraphicObject::Network(id),
                    before: false,
                }),
                _ => None,
            };
            crate::global::animation::AddObjectTarget(&mut graphic, reference);
            graphics.push(graphic);
        }
        self.records.push(Record{class,source,target,start:now,duration,changes,gate:DrawGate::default(),graphics:graphics.try_into().ok().unwrap()});
        Ok(())
    }
    /// 578EA0 使用绝对期限；离屏只略过绘制提交，三份 ANI 仍以原创建时刻取样。
    pub(crate) fn advance(&mut self,scene:&[Candidate],now:i32)->Result<()> {
        self.records.retain(|r|now.wrapping_sub(r.start)<r.duration && scene.iter().any(|c|c.key==r.target && c.alive));
        for record in &mut self.records {
            let target=scene.iter().find(|c|c.key==record.target).unwrap();
            for graphic in &mut record.graphics {graphic.position=[target.position[0],target.position[1],0];graphic.advance(now)?;}
            // 6C1DE0 先绘制起始 ANI，再检查原缓存帧 >1；原前后两步共享一份激活位。
            record.graphics[0].draw_gate = (GetAnimationFrameIndex(&record.graphics[0].animation)
                .is_some_and(|f| f > 1)
                && !record.gate.active())
            .then(|| record.gate.clone());
        }
        Ok(())
    }
    /// 6C1DA0 对同类来源注销回调整体清理，不按当前附加保存的单个来源过滤。
    pub(crate) fn remove_class(&mut self,class:u32) {self.records.retain(|r|r.class!=class);}
    /// 前层只提交起始或循环/电光两层，结束的起始 ANI 仍允许交付其最终帧门。
    pub(crate) fn graphics(&self)->impl Iterator<Item=&WorldAnimation> {
        self.records.iter().flat_map(|r|if r.gate.active(){&r.graphics[1..]}else{&r.graphics[..1]})
    }
    /// 受体每帧替换同一机制的投影；来源或期限清理会同时撤销已激活的子属性。
    pub(crate) fn projection(&self,class:u32,target:Key)->Vec<(Key,DrawGate,Vec<ChangeStatus>)> {
        self.records.iter().filter(|r|r.class==class && r.target==target).map(|r|(r.source,r.gate.clone(),r.changes.clone())).collect()
    }
}
