//! 4C85B0 的装备卸下和 470DA0 的实例缩放；模板保持不可变，碰撞和绘制读取同一动作。
use super::*;

pub(super) struct EquipmentMotion {
    pub(super) layers: Vec<String>,
    pub(super) variations: Vec<Option<[u32;2]>>,
    slots: Vec<Option<usize>>,
}

impl Monster {
    /// 4F7670→4C6F50 将临时装备登记到与角色共用的双动作列表，刷新当前主体的层和攻击框。
    pub(super) fn activate_temporary_equipment(&mut self,pvf:&Archive,path:&str,job:u8)->Result<()> {
        let key=self.temporary_equipment.cache(pvf,path,job)?;
        self.temporary_equipment.activate(&key,true)?;
        self.refresh_instance_clip();
        Ok(())
    }

    /// 4C85B0 按原装备槽移除。已有控制节点保留身份，绘制消费者按同一槽开关隐藏。
    pub(super) fn remove_equipment(&mut self, slots: &[usize]) {
        self.removed_equipment.extend(slots);
        self.refresh_instance_clip();
    }
    /// 5B78C0 仅染色仍在穿戴的武器层，附加寿命独立于已安装的攻击资料。
    pub fn weapon_overlay(&self, index: usize) -> Option<(i16, [u8; 4])> {
        let slots = self.equipment_motion.as_ref().map_or_else(
            || self.attack_body().equipment_slots.as_slice(), |m| m.slots.as_slice());
        if slots.get(index) != Some(&Some(9)) || !self.layer_enabled(index) {
            return None;
        }
        self.enchantments.iter().rev().find_map(|e| e.color(self.last.unwrap_or(self.created)))
    }

    /// 身体没有装备槽，不能随着帽子、护腕或鞋被卸下而隐藏。
    pub fn layer_enabled(&self, index: usize) -> bool {
        self.equipment_motion.as_ref().map_or_else(
            ||self.attack_body().equipment_slots.as_slice(), |motion|motion.slots.as_slice())
            .get(index)
            .is_none_or(|slot| slot.is_none_or(|v| !self.removed_equipment.contains(&v)))
    }
    /// 每次都从原主体框与仍穿戴的装备框重建，避免累计缩放或从重复的框值推测来源。
    pub(super) fn refresh_instance_clip(&mut self) {
        let scale = self.instance_scale();
        let motion=self.attack_body();
        let (tag,index)=&motion.declaration;
        let temporary=self.temporary_equipment.layers_at(tag,*index).collect::<Vec<_>>();
        if self.knight.is_none() && scale == 1. && self.removed_equipment.is_empty() && temporary.is_empty()
            && self.equipment_motion.is_none() {
            self.equipment_motion=None;
            return;
        }
        let mut clip = (*motion.body_clip).clone();
        for (slot, frames) in &motion.equipment_boxes {
            if self.removed_equipment.contains(slot) {
                continue;
            }
            for (body, extra) in clip.frames.iter_mut().zip(frames) {
                body.attack_boxes.extend(extra.iter().copied());
            }
        }
        let mut layers=motion.layers.iter().zip(&motion.variations).zip(&motion.equipment_slots)
            .zip(&motion.layer_priorities).map(|(((path,variation),slot),priority)|
                (*priority,path.clone(),*variation,*slot)).collect::<Vec<_>>();
        for (priority,_part,variation,path,extra) in temporary {
            layers.push((priority,path.to_owned(),Some(variation),None));
            if matches!(tag.as_str(),"[attack motion]"|"[etc motion]") {
                // 4DBD90 复制延迟的共有帧也是攻击层与主体相交的有效帧，不扩展主体总帧数。
                for (body,extra) in clip.frames.iter_mut().zip(&extra.frames) {
                    body.attack_boxes.extend(extra.attack_boxes.iter().copied());
                }
            }
        }
        layers.sort_by_key(|row|row.0);
        self.equipment_motion=Some(EquipmentMotion {
            layers:layers.iter().map(|row|row.1.clone()).collect(),
            variations:layers.iter().map(|row|row.2).collect(),
            slots:layers.iter().map(|row|row.3).collect(),
        });
        clip.scale_boxes(scale);
        self.animation.replace_instance_clip(Arc::new(clip));
        self.animation.image_position_offset = self.knight_image_position();
    }
}
