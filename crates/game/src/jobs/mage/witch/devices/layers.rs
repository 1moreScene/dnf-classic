//! 74B88D、74C670、74CF52 与 74A63B 逐实例建立主体附层，切换时只卸本组。
use crate::jobs::constants::mage as skill_id;
use crate::global::animation::{CreateAnimation, ProcAnimation, Rewind};
use super::*;
use crate::{
    animation::AnimationClip,
    jobs::player::EffectAnimation,
};
use std::{ops::Range, sync::Arc};

#[derive(Default)]
pub(super) struct Layers {
    slots: BTreeMap<(i32, i32), Range<usize>>,
    current: Option<Range<usize>>,
}

impl Layers {
    /// 角色装备层仍由 CHR 主体决定，附层不另建一份碰撞。
    fn add(
        a: &Archive,
        e: &mut PlayerEffects,
        name: &str,
        layer: i32,
        offset: [i32; 2],
        flip: bool,
        now: i32,
    ) -> Result<()> {
        let path = format!("character/mage/effect/animation/{name}.ani");
        let clip = AnimationClip::from_animation(&dnf_pvf::ani::Animation::parse_for_playback(
            &a.read(&path)?,
        )?)?;
        let mut animation = CreateAnimation(Arc::new(clip), now)?;
        if flip {
            animation.set_flip_type(3);
        }
        e.animations.push(EffectAnimation {
            variation: None,
            ground: false,
            alpha: None,
            layer,
            path,
            animation,
            attached: false,
            offset,
            scale: 1.,
        });
        Ok(())
    }

    /// 74BBC4、74CB29 仅第一张闪光写 4BA080(3)。加热炉偏移取 DDBF88。
    pub(super) fn load(
        &mut self,
        a: &Archive,
        e: &mut PlayerEffects,
        id: i32,
        now: i32,
    ) -> Result<()> {
        if id == skill_id::MEGA_DRILL && !self.slots.contains_key(&(skill_id::MEGA_DRILL, 3)) {
            let first = e.animations.len();
            for (i, offset) in [[60, -37], [100, -35]].into_iter().enumerate() {
                for (name, layer) in [("front", 13), ("back", -4)] {
                    Self::add(
                        a,
                        e,
                        &format!("megadrill/attract{}{name}", i + 1),
                        layer,
                        offset,
                        false,
                        now,
                    )?;
                }
            }
            self.slots.insert((skill_id::MEGA_DRILL, 3), first..e.animations.len());
        }
        for group in 0..if id == skill_id::FUSION_CRAFT { 4 } else { 3 } {
            if self.slots.contains_key(&(id, group)) {
                continue;
            }
            let first = e.animations.len();
            match id {
                skill_id::ANTI_GRAVITY_STARTER | skill_id::HEATING_FURNACE => {
                    let folder = if id == skill_id::ANTI_GRAVITY_STARTER {
                        "transformflapper"
                    } else {
                        "heatingfurnace"
                    };
                    let flash: &[&str] = match group {
                        0 => &["flashfail"],
                        1 => &["flashsuccess1", "flashsuccess2"],
                        _ => &["flashgreat1", "flashgreat2"],
                    };
                    let layers: &[&str] = match (id, group) {
                        (skill_id::HEATING_FURNACE, 0) => &["fail_n", "fail_d", "fail1", "fail2"],
                        (skill_id::HEATING_FURNACE, 2) => &["great_n", "great_d", "great_n+", "great1", "great2"],
                        (_, 0) => &["fail_n", "fail_d"],
                        (_, 1) => &["success_n", "success_d"],
                        _ => &["great_n", "great_d"],
                    };
                    for (i, n) in flash.iter().enumerate() {
                        let offset = if id == skill_id::ANTI_GRAVITY_STARTER {
                            [65, -70]
                        } else {
                            [105 + i as i32 * 5, -80]
                        };
                        Self::add(
                            a,
                            e,
                            &format!("familiar/{n}"),
                            i as i32 + 1,
                            offset,
                            i == 0,
                            now,
                        )?;
                    }
                    for (i, n) in layers.iter().enumerate() {
                        Self::add(
                            a,
                            e,
                            &format!("{folder}/{n}"),
                            (flash.len() + i + 1) as i32,
                            if id == skill_id::ANTI_GRAVITY_STARTER { [65, -70] } else { [70, 0] },
                            false,
                            now,
                        )?;
                    }
                }
                skill_id::MEGA_DRILL if group > 0 => {
                    let layers: &[(&str, i32, i32)] = if group == 2 {
                        &[
                            ("body", -1, 0),
                            ("bodycover", 1, 0),
                            ("pistongreat", 2, 0),
                            ("glowgreat", 3, 0),
                            ("drillgreat1", 4, 0),
                            ("drillgreat2", 5, 0),
                            ("drillgreat3", 6, 0),
                            ("lightgreat2", 10, -16),
                            ("lightgreat1", 11, -35),
                        ]
                    } else {
                        &[
                            ("body", -1, 0),
                            ("bodycover", 1, 0),
                            ("pistonsuccess", 2, 0),
                            ("glowsuccess", 3, 0),
                            ("drillsuccess", 4, 0),
                        ]
                    };
                    for &(n, layer, x) in layers {
                        Self::add(a, e, &format!("megadrill/{n}"), layer, [x, 0], false, now)?;
                    }
                }
                skill_id::FUSION_CRAFT => {
                    let layers: &[i32] = match group {
                        0 | 2 => &[1, 2],
                        _ => &[-1, 1, 2],
                    };
                    for (i, &layer) in layers.iter().enumerate() {
                        Self::add(
                            a,
                            e,
                            &format!("fusioncraft/make{}-{}", group + 1, i + 1),
                            layer,
                            [0; 2],
                            false,
                            now,
                        )?;
                    }
                }
                _ => {}
            }
            self.slots.insert((id, group), first..e.animations.len());
        }
        Ok(())
    }

    /// 72E916 清理前一动作可空的三个指针，重入同一段也从新时钟开始。
    pub(super) fn switch(
        &mut self,
        e: &mut PlayerEffects,
        id: i32,
        group: i32,
        now: i32,
    ) -> Result<()> {
        self.clear(e);
        if id == skill_id::MEGA_DRILL {
            self.drill(e, now, false, 100.)?;
        }
        if let Some(slots) = self.slots.get(&(id, group)) {
            for x in &mut e.animations[slots.clone()] {
                Rewind(&mut x.animation, now)?;
                ProcAnimation(&mut x.animation, now)?;
                x.attached = true;
            }
            self.current = Some(slots.clone());
        }
        Ok(())
    }

    /// 74A9D1…74ABC8 创建的四张钻头与四张风，只有从关闭到开启时重启动画。
    pub(super) fn drill(
        &self,
        e: &mut PlayerEffects,
        now: i32,
        wind: bool,
        speed: f32,
    ) -> Result<()> {
        for group in [1, 2, 3] {
            let Some(slots) = self.slots.get(&(skill_id::MEGA_DRILL, group)) else {
                continue;
            };
            for x in &mut e.animations[slots.clone()] {
                if group == 3 {
                    if wind && !x.attached {
                        Rewind(&mut x.animation, now)?;
                        ProcAnimation(&mut x.animation, now)?;
                    }
                    x.attached = wind;
                } else if !(4..=6).contains(&x.layer) {
                    continue;
                }
                x.animation.setSpeedRate(speed, now)?;
            }
        }
        Ok(())
    }

    /// 切图、中断或正常收招撤下装置层，不影响同一角色其他增益。
    pub(super) fn clear(&mut self, e: &mut PlayerEffects) {
        if let Some(slots) = self.current.take() {
            for x in &mut e.animations[slots] {
                x.attached = false;
            }
        }
        if let Some(slots) = self.slots.get(&(skill_id::MEGA_DRILL, 3)) {
            for x in &mut e.animations[slots.clone()] {
                x.attached = false;
            }
        }
    }
}
