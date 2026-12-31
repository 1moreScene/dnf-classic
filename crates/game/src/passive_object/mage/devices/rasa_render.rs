//! 5D7620、5D7720、5D7510。受体附加状态仅管理六张 ANI，接触仍由同一份周期计时器决定。
use crate::global::animation::{AnimationProc, IsEnd, Rewind};
use crate::global::motion::GetUniformVelocity;
use super::*;
use std::sync::LazyLock;

/// D48E00 的两个参数都是从一开始的序号。只保留一份路径表，不在每次重播时拼接。
pub(super) fn load(a: &Archive, index: u32) -> Result<Vec<EffectClip>> {
    if index != FLUORE_RASA {
        return Ok(Vec::new());
    }
    static PATHS: LazyLock<Vec<String>> = LazyLock::new(|| {
        (1..=3)
            .flat_map(|size| {
                (1..=6).map(move |i| {
                    format!("passiveobject/character/mage/animation/fluorerasa/hold{size}-{i}.ani")
                })
            })
            .collect()
    });
    PATHS.iter().map(|path| EffectClip::load(a, path)).collect()
}

/// 5D76ED 的 AD8030(0) 返回首帧。+2C 同时决定 B2FA70 的起点及每次重播的提前量。
pub(super) fn delay(clips: &[EffectClip]) -> i32 {
    clips[0].clip.frames[0].delay_ms
}

/// scene_effects 中每个绑定占前后两个节点。起点区分同一受体解除后再次附着。
#[derive(Default)]
pub(super) struct Layers(Vec<(Identity, i32)>);

/// 5D7668、5D7681 使用首次附着时的主体高度，之后身高变化只移动锚点。
fn begin(
    clips: &[EffectClip],
    id: Identity,
    height: i32,
    at: [i32; 3],
    start: i32,
) -> Result<[WorldAnimation; 2]> {
    let size = usize::from(height > 100) + usize::from(height > 200);
    let clips = &clips[size * 6..][..6];
    // 5D756C 按前后批次从第 0、3 张开始。AD9230 末参固定 0，与施法者及受体朝向无关。
    let group = |i: usize| -> Result<WorldAnimation> {
        let reference = GraphicReference {
            object: GraphicObject::Network(id),
            before: i == 0,
        };
        let mut node = clips[i].referenced(start, at, true, Some(reference))?;
        for j in 1..=2 {
            let clip = &clips[i + j];
            node.attached.push(AttachedAnimation {
                path: clip.path.to_owned(),
                clock: clip.start(start)?,
                offset: [0; 2],
                scale: 1.,
                ground: false,
                layer: j as i32,
            });
        }
        Ok(node)
    };
    Ok([group(0)?, group(3)?])
}

/// 5D7833 先看上一次 ADABE0 留下的结束位，5D7884 在同一时刻重启全部六张。
fn update(
    nodes: &mut [WorldAnimation],
    at: [i32; 3],
    now: i32,
    replay: Option<i32>,
    alpha: Option<u8>,
) -> Result<()> {
    let restart = IsEnd(&nodes[0].animation)
        && replay.is_some_and(|deadline| now.wrapping_sub(deadline) >= 0);
    for node in nodes {
        node.position = at;
        // 此处不能用 WorldAnimation::advance 结束即移除附层。六个槽均保持末帧直到重播或注销。
        for clock in std::iter::once(&mut node.animation)
            .chain(node.attached.iter_mut().map(|a| &mut a.clock))
        {
            if restart {
                Rewind(clock, now)?;
            }
            AnimationProc(clock, now)?;
            // 649900 将比例乘到已经插值的透明度，不能以统一的 alpha 覆盖第 3 和 6 张的透明帧。
            clock.alpha_rate = alpha;
        }
    }
    Ok(())
}

impl PassiveObject {
    /// 5D7510 将受体的投影 Y 减去当前 +F0 的一半，图形仍在受体 Y 对应的地图层前后。
    pub(super) fn advance_rasa_layers(&mut self, s: &mut Device, now: i32) -> Result<()> {
        let factory::Class::Device(def) = &self.definition.class else {
            return Ok(());
        };
        let elapsed = now.wrapping_sub(s.start);
        let bindings = &mut s.rasa_layers.0;
        let fx = &mut self.scene_effects;
        if self.dead || !matches!(s.phase, FUSION_OPERATING | FUSION_ENDING) || (s.phase == FUSION_ENDING && elapsed >= 100) {
            bindings.clear();
            fx.clear();
            return Ok(());
        }
        let location = |id: Identity| -> Option<([i32; 3], i32)> {
            let target = self
                .scene
                .iter()
                .find(|o| o.network == Some(id) && o.alive)?;
            let height = self
                .hold_targets
                .iter()
                .find(|t| t.key == target.key)?
                .height;
            let mut at = target.position;
            at[2] = at[2].wrapping_add(height / 2);
            Some((at, height))
        };
        // 5D778B 记下退场时刻后仍查本次重播。后续 5D78A0 只检查期限，接触表已清空也继续绘制。
        let alpha =
            (s.phase == FUSION_ENDING && elapsed > 0).then(|| GetUniformVelocity(255., 0., elapsed, 100) as u8);
        for i in (0..bindings.len()).rev() {
            let (id, start) = bindings[i];
            let point = location(id).filter(|_| {
                s.phase == FUSION_ENDING || s.rasa_bound.get(&id) == Some(&start) && s.rasa.contains_key(&id)
            });
            let Some((at, _)) = point else {
                bindings.remove(i);
                fx.drain(2 * i..2 * i + 2);
                continue;
            };
            let replay = if s.phase == FUSION_OPERATING || elapsed == 0 {
                s.rasa
                    .get(&id)
                    .and_then(|timer| timer.getLastEventTime())
                    .map(|last| {
                        last.wrapping_add(s.interval[0])
                            .wrapping_sub(delay(&def.rasa_clips))
                    })
            } else {
                None
            };
            update(&mut fx[2 * i..2 * i + 2], at, now, replay, alpha)?;
        }
        if s.phase == FUSION_OPERATING {
            for (&id, &start) in &s.rasa_bound {
                if !s.rasa.contains_key(&id) || bindings.contains(&(id, start)) {
                    continue;
                }
                let Some((at, height)) = location(id) else {
                    continue;
                };
                let mut nodes = begin(&def.rasa_clips, id, height, at, start)?;
                update(&mut nodes, at, now, None, None)?;
                bindings.push((id, start));
                fx.extend(nodes);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
include!("rasa_render_test.rs");
