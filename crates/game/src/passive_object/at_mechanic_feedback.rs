//! +198 与地图 +114 的 +48 相同时才影响本机视角。网络对象的伤害控制权不等于镜头归属。
use crate::global::effects::flashScreen;
use super::{ObjectWorld, PassiveObject};
use crate::{action::Command, character::action_effects::FlashScreen, jobs::player::PlayerEffects};

pub(super) enum Feedback {
    Arrival,
    Launch,
    Missile,
    Laser,
}

impl PassiveObject {
    /// 66C828、66C851 由出场结束的帧标志发出单次请求。
    pub(super) fn g0_appearance(&mut self) {
        self.additional.g0_feedback = Some(Feedback::Arrival);
    }
    /// 66C0D4 在成对发射后执行一次，不以子弹数量累加。
    pub(super) fn g0_laser_launch(&mut self) {
        self.additional.g0_feedback = Some(Feedback::Launch);
    }
    /// 669C95 导弹命中或落地的状态 3 震屏。
    pub(super) fn g0_missile_shake(&mut self) {
        self.additional.g0_feedback = Some(Feedback::Missile);
    }
    /// 66C3A7、66C3C7 激光的爆炸阶段分别请求震屏和白闪。
    pub(super) fn g0_laser_impact(&mut self) {
        self.additional.g0_feedback = Some(Feedback::Laser);
    }
}

impl ObjectWorld {
    /// 600F60 第二实参为零，不裁掉屏外爆炸。每个对象只交付一次，控制的 APC 和接收席也要消费掉标志。
    pub(crate) fn g0_feedback(&mut self, effects: &mut PlayerEffects, now: i32, local_owner: bool) {
        for o in &mut self.instances {
            let Some(kind) = o.additional.g0_feedback.take() else {
                continue;
            };
            if !local_owner || !o.native_controls() {
                continue;
            }
            let point = o.position();
            let shake = match kind {
                Feedback::Missile => Some([3, 50]),
                Feedback::Laser => Some([15, 100]),
                _ => None,
            };
            if let Some(shake) = shake {
                self.outputs
                    .push((o.id, point, o.motion.right, Command::Shake(shake)));
            }
            let (duration, alpha) = match kind {
                Feedback::Arrival => {
                    effects.zoom(now, 1.1, 50, 0, [-1; 3], [true, true, false]);
                    (280, 150)
                }
                Feedback::Launch | Feedback::Laser => (80, 40),
                Feedback::Missile => continue,
            };
            flashScreen(
                effects,
                false,
                FlashScreen {
                    origin: point,
                    start: now,
                    spans: [0, 0, duration],
                    rgba: [255, 255, 255, alpha],
                    effect: 2,
                    layer: dnf_pvf::town::Layer::Cover,
                },
            );
        }
    }
}
