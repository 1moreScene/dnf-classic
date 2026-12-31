//! 606B90 的 CNCosmoFiendFireBall。起手、飞行声和接触阶段各自独立。
use crate::global::animation::GetAnimationFrameIndex;
use super::*;

#[derive(Default)]
pub(super) struct Fireball {
    started: bool,
    flying: bool,
    phase: u8,
}

impl PassiveObject {
    /// 6C2300 在基类更新前开启十六组。+FC 只换主体，循环声直到自身注销才释放。
    pub(super) fn advance_fireball(&mut self) -> Result<()> {
        let factory::Class::CNCosmoFiendFireBall(clip) = &self.definition.class else {
            return Ok(());
        };
        let switch = !self.fireball.flying
            && self
                .animation
                .as_ref()
                .and_then(|a| GetAnimationFrameIndex(a))
                .is_some_and(|f| f > 0);
        let body = switch.then(|| (clip.path.clone(), clip.clip.clone()));
        if !self.fireball.started {
            self.play_motion_sound(16, "FIRE_FLY");
            self.fireball.started = true;
        }
        if let Some((path, clip)) = body {
            self.fireball.flying = true;
            let group = self.motion_sound_group.take();
            let result = self.install_motion(path, Some(clip), self.last);
            self.motion_sound_group = group;
            result?;
        }
        Ok(())
    }

    /// 6C34E0 → 6C3420 只改本弹。已注销物件若没有同类在场则保留阶段二。
    pub(super) fn fireball_contact(&mut self, target: Key, stuck: bool, now: i32) {
        if !matches!(
            self.definition.class,
            factory::Class::CNCosmoFiendFireBall(_)
        ) || stuck
            || self.fireball.phase != 0
        {
            return;
        }
        self.class_sound("FIRE_DESTROY");
        if !matches!(target, Key::Character(_) | Key::Monster(_)) {
            return;
        }
        self.fireball.phase = if !self.dead
            || self.scene.iter().any(
                |c| matches!(c.kind,crate::action::Kind::Passive(i) if i==self.definition.index),
            ) {
            1
        } else {
            2
        };
        self.native_target_commands.push(NativeTargetCommand {
            target,
            action: NativeTargetAction::FireballCounter { started: now },
        });
    }
}
