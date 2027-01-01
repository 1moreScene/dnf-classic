//! CNZepplin 的原位悬浮、下压和回升。坐标始终属于怪物本体，攻击和绘制读取同一个位置。
use super::*;
use crate::particle_scene::{GraphicSource, ParticleScene};
use crate::physics::MotionAxis;
use dnf_protocol::peer::SetStatePacket;

mod hover;
mod unload;

pub(super) struct Template {
    pub(super) cannon: bool,
    pub(super) press: AttackInfo,
    unload_ms: i32,
    end_of_casting: crate::passive_object::EffectClip,
    debris: [Arc<GraphicSource>; 2],
}

#[derive(Default)]
pub(super) struct Flight {
    pub(super) vertical: Option<MotionAxis>,
    unload: unload::Unload,
    returning: bool,
    crashed: bool,
    charging: bool,
    moving_sound: bool,
    elapsed: i32,
    frame_ms: i32,
    pub(super) pending_return: bool,
    pub(super) pending_unload: bool,
}

impl Template {
    /// 7BA240、7BA1A0 最终采用不同的 +60C 和 +6EC，共用 +238 的 ETC 4、5 和首条附加攻击资料。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        level: i32,
        mob: &Doc,
        path: &str,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
        custom: &mut BTreeMap<usize, Motion>,
    ) -> Result<Option<Box<Self>>> {
        let (cannon, fly, drop) = match native_rtti::ai_mode_callback(id) {
            0x8368C0 => (
                false,
                "Particle/ZepplinDestroyFly.ptl",
                "Particle/ZepplinDestroyDrop.ptl",
            ),
            0x836460 => (
                true,
                "Particle/ZepplinEXDestroyFly.ptl",
                "Particle/ZepplinEXDestroyDrop.ptl",
            ),
            _ => return Ok(None),
        };
        for slot in [4, 5] {
            custom.insert(
                slot - 4,
                motion("[etc motion]", slot)?.context("missing Zepplin press motion")?,
            );
        }
        let file = mob
            .resource(path, "[etc attack info]", 0)?
            .context("missing Zepplin press ATK")?;
        let debris =
            |name| crate::global::particle::CreateParticleCreater(pvf, &relative(path, name)?);
        Ok(Some(Box::new(Self {
            cannon,
            press: AttackInfo::from_monster_script(&pvf.read(&file)?, level)?,
            unload_ms: mob.field("[int data]")?.integer(0)?,
            end_of_casting: crate::passive_object::EffectClip::load(
                pvf,
                crate::character::casting::END_OF_CASTING,
            )?,
            debris: [debris(fly)?, debris(drop)?],
        })))
    }
}

impl Monster {
    /// 安装悬浮轴与机炮附层，保留创建入口提供的三轴坐标。
    pub(super) fn init_zepplin(&mut self, now: i32) -> Result<()> {
        self.enter_zepplin_hover()?;
        self.enter_zepplin_cannon(now)
    }

    /// 837698、837641 给两种机体各自设定下压终点，未改变 MOB 的原悬浮高度。
    pub(super) fn zepplin_press_height(&self) -> i32 {
        if self.data.zepplin.as_ref().unwrap().cannon {
            30
        } else {
            1
        }
    }

    /// 837316 的状态 18 既是下落段，也是触底后留在低空的攻击段。
    pub(super) fn zepplin_pressing(&self) -> bool {
        self.zepplin.is_some() && self.state == State::Custom(1)
    }

    /// 836F18 仅 EX 多尼尔在下压后段沿自身朝向移动。
    pub(super) fn zepplin_charging(&self) -> bool {
        self.zepplin.as_ref().is_some_and(|s| s.charging)
    }

    /// 836480 禁止 EX 多尼尔在回升期间接受新的方向，普通型仍走 501C80。
    pub(super) fn zepplin_blocks_walk(&self) -> bool {
        self.zepplin.as_ref().is_some_and(|s| s.returning)
            && self.data.zepplin.as_ref().unwrap().cannon
    }

    /// 837090 → 837162 暂停普通攻击。835F90 在下压正常结束和中断时都撤销冲击附层并延迟通知 13。
    pub(super) fn enter_zepplin(&mut self, previous: State, now: i32) -> Result<()> {
        let state = self.state;
        if matches!(previous, State::Moving | State::Waiting)
            && matches!(state, State::Moving | State::Waiting)
        {
            return Ok(());
        }
        let s = self.zepplin.as_mut().unwrap();
        if previous == State::Custom(1) {
            s.returning = true;
            s.charging = false;
            self.notification_events.schedule(now, 1000, 13);
            self.native.sounds.push("AIRSHIP_UP");
        }
        if state == State::Custom(0) {
            for timer in &mut self.attack_timers {
                timer.set_enabled(false);
            }
        }
        if state == State::Custom(1) {
            s.crashed = false;
            s.returning = false;
            s.elapsed = 0;
            self.native.sounds.push("AIRSHIP_DOWN");
        }
        self.enter_zepplin_hover()
    }

    /// 8368CC、83646C 先检查投放，再执行各自 +6F0。两次取余都由控制席的模式时钟驱动。
    pub(super) fn zepplin_mode(
        &mut self,
        player: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        let target = self
            .live_target(player, party, apcs)
            .map(|(_, position)| position);
        self.try_zepplin_unload(player, party, target.is_some(), now)?;
        let Some([x, y, _]) = target else {
            return Ok(());
        };
        let [here, lane, _] = self.position();
        let (range, chance) = if self.data.zepplin.as_ref().unwrap().cannon {
            (200, 50)
        } else {
            (90, 15)
        };
        if matches!(self.state, State::Waiting | State::Moving)
            && crate::physics::round_coordinate(self.position[2]) >= self.zepplin_floating_height()
            && lane.abs_diff(y) < 30
            && here.abs_diff(x) < range
            && player.runtime.damage.random_value() % 300 < chance
        {
            self.right = here < x;
            self.switch(State::Custom(0), now)?;
        }
        Ok(())
    }

    /// 8366D0、836DF0 在首次触底时把两层挂在当前机体上。只有原 Press.ani 带攻击框。
    fn zepplin_impact(&mut self, now: i32) -> Result<()> {
        let height = self.zepplin_press_height();
        if crate::physics::round_coordinate(self.position[2]) > height
            || self.zepplin.as_ref().unwrap().crashed
        {
            return Ok(());
        }
        let s = self.zepplin.as_mut().unwrap();
        s.crashed = true;
        s.vertical = None;
        self.position[2] = height as f32;
        self.native_layer(6, -500, [0; 2], now)?;
        self.native_layer(7, 500, [0; 2], now)?;
        self.objects.outputs.push((
            0,
            self.position(),
            self.right,
            crate::action::Command::Shake([2, 300]),
        ));
        Ok(())
    }

    /// 836C6B 先检查准备动作结束位。状态 18 的时限从换动作起算，不从落地重新计时。
    pub(super) fn advance_zepplin(
        &mut self,
        controller: bool,
        map: &CNRDMap,
        now: i32,
        dt: i32,
    ) -> Result<()> {
        self.zepplin.as_mut().unwrap().frame_ms = dt;
        match self.state {
            State::Custom(0) if controller && IsEnd(&self.animation) => {
                self.switch(State::Custom(1), now)?
            }
            State::Custom(1) => {
                self.zepplin_impact(now)?;
                let cannon = self.data.zepplin.as_ref().unwrap().cannon;
                let s = self.zepplin.as_mut().unwrap();
                s.elapsed = s
                    .elapsed
                    .saturating_add(dt.min(now.wrapping_sub(self.attack_motion.started).max(0)));
                let expired = s.elapsed > if cannon { 2500 } else { 1500 };
                let start = cannon && s.elapsed > 1500 && !expired && s.crashed && !s.charging;
                let mut blocked = false;
                if s.charging && self.attack_motion.axes.is_some() {
                    let elapsed = if controller {
                        dt
                    } else {
                        self.sync.motion_elapsed(now, dt)
                    };
                    self.fly(map, elapsed)?;
                    blocked = self
                        .attack_motion
                        .axes
                        .as_ref()
                        .is_some_and(|a| a[0].velocity == 0.);
                } else if start {
                    s.charging = true;
                    self.start_horizontal_slide(self.right, self.movement_rate(), 0)?;
                }
                // 836000 的移动碰撞和定时到期走同一状态 19，接收席不另行申请。
                if controller && (blocked || expired) {
                    self.switch(State::Waiting, now)?;
                    self.zepplin.as_mut().unwrap().pending_return = true;
                }
            }
            State::Waiting | State::Moving => {
                let height = self.zepplin_floating_height();
                let s = self.zepplin.as_mut().unwrap();
                if s.returning && crate::physics::round_coordinate(self.position[2]) >= height {
                    self.position[2] = height as f32;
                    s.vertical = None;
                    s.returning = false;
                }
                let [x, y] = crate::character::ground_motion::ground_velocity_directions(
                    self.walking_velocity,
                );
                if x != MovementDirection::Stopped {
                    self.right = x == MovementDirection::Right;
                }
                let moving = [x, y] != [MovementDirection::Stopped; 2];
                if moving != s.moving_sound {
                    self.native
                        .sound_groups
                        .push((16, moving.then_some("AIRSHIP_01_LOOP")));
                    s.moving_sound = moving;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// 836AD0 在 50D200 完成移动后以当前位置投放。读条只累计本帧未受暂停影响的时间。
    pub(super) fn finish_zepplin(
        &mut self,
        player: &mut PlayerCharacter,
        controller: bool,
        now: i32,
    ) -> Result<()> {
        let dt = std::mem::take(&mut self.zepplin.as_mut().unwrap().frame_ms);
        if self.advance_zepplin_unload(player, controller, now, dt)? && self.apply_zepplin_unload()
        {
            self.zepplin.as_mut().unwrap().pending_unload = true;
        }
        Ok(())
    }

    /// 837280 只把 17、18 当成持续状态。19 立即回零，20 通知投放而不打断现有动作。
    pub(super) fn receive_zepplin_state(&mut self, p: &SetStatePacket, now: i32) -> Result<bool> {
        if self.hp <= 0 || !p.arguments.is_empty() {
            return Ok(false);
        }
        if self.sync.resuming
            && matches!(
                (self.state, p.state),
                (State::Custom(0), 17) | (State::Custom(1), 18)
            )
        {
            self.sync.resuming = false;
            return Ok(true);
        }
        let next = match p.state {
            17 if matches!(self.state, State::Waiting | State::Moving) => State::Custom(0),
            18 if self.state == State::Custom(0)
                || self.sync.resuming
                || matches!(self.state, State::Waiting | State::Moving) =>
            {
                State::Custom(1)
            }
            19 if self.zepplin_pressing() => State::Waiting,
            20 => return Ok(self.apply_zepplin_unload()),
            _ => return Ok(false),
        };
        self.sync.resuming = false;
        self.switch_from(next, now, None, true)?;
        Ok(true)
    }

    /// 8376E0 只在本体的 +168 生成两份 PTL。发射点比注销时的 Z 高 50。
    pub(super) fn remove_zepplin(&mut self, scene: &mut ParticleScene, now: i32) {
        let [x, y, z] = self.position();
        for source in &self.data.zepplin.as_ref().unwrap().debris {
            scene.emit_graphics(source.clone(), [x, y, z + 50], now);
        }
        self.native.sounds.push("AIRSHIP_BREAK");
        self.native.sound_groups.push((16, None));
    }
}
