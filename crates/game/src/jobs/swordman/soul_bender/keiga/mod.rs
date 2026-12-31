//! 5C7B50 的四层护盾与 5C80C0 的两个独立跟随对象分别持有时钟。
use crate::jobs::constants::swordman as skill_id;
use crate::global::animation::{IsEnd, ProcAnimation};
use crate::global::object::GetDirection;
use super::*;
use crate::character::runtime_resources::ActionOutput;

#[derive(Default)]
pub(super) struct Keiga {
    disappear: Vec<EffectClip>,
    broken: Vec<EffectClip>,
}

impl Keiga {
    /// 5C8118..5C8166 区分次数耗尽和普通解除，不在战斗中拼路径或解析 ANI。
    pub(super) fn load(&mut self, a: &Archive) -> Result<()> {
        for path in [
            "character/swordman/effect/animation/keiga/disappear1.ani",
            "character/swordman/effect/animation/keiga/disappear2.ani",
            "character/swordman/effect/animation/keiga/disappear3.ani",
            "character/swordman/effect/animation/keiga/disappear4.ani",
        ] {
            self.disappear.push(EffectClip::load(a, path)?);
        }
        for path in [
            "character/swordman/effect/animation/keiga/break1.ani",
            "character/swordman/effect/animation/keiga/break2.ani",
            "character/swordman/effect/animation/keiga/break3.ani",
            "character/swordman/effect/animation/keiga/break4.ani",
        ] {
            self.broken.push(EffectClip::load(a, path)?);
        }
        Ok(())
    }
}

impl Techniques {
    /// 5C7BD0 只看 Appear1 的结束位，首次切到循环才播组 15。5C836E 在两种结束路径均停组。
    pub(crate) fn advance_keiga(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let Some(&(_, stage)) = self.ghost.attached.get(&skill_id::KEIGA) else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        let slots = &self.ghost.stages[&skill_id::KEIGA][stage];
        // 5C80C0 的四层消失属于 +20，不能在死亡但仍有效时提前销毁。
        if r.common_skills.active(skill_id::KEIGA) {
            if stage == LAYER_APPEAR {
                let first = &mut fx.animations[slots[0]].animation;
                ProcAnimation(first, now)?;
                if IsEnd(first) {
                    self.set_ghost_stage(fx, skill_id::KEIGA, LAYER_LOOP, now)?;
                    r.resources
                        .outputs
                        .push(ActionOutput::StatusLoop("KEIGA_SHIELD_LOOP".into(), 15));
                }
            }
            return Ok(());
        }
        for &i in slots {
            fx.animations[i].attached = false;
        }
        self.ghost.attached.remove(&skill_id::KEIGA);
        let broken = r.common_skills.broken_barrier.take() == Some(skill_id::KEIGA);
        let clips = if broken {
            &self.ghost.keiga.broken
        } else {
            &self.ghost.keiga.disappear
        };
        // 5C822E、5C82FD 把每组的主层与附层绑定在同一纵深和高度，复制创建时的方向。
        for (i, clip) in clips.iter().enumerate() {
            let d = if i < 2 { -1 } else { 1 };
            w.effects.push(clip.AddDrawOnlyAniFromParent(
                now,
                r.position(),
                [0, d, d],
                GetDirection(&r.resources) == Direction::Right,
            )?);
        }
        if broken {
            r.resources.play("TOMBSTONE_DROP");
        }
        r.resources.outputs.push(ActionOutput::StopSoundGroup(15));
        Ok(())
    }
}
