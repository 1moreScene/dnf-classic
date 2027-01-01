//! 49FB30 绑定主人，49FBF0 分派摊位或跟随，收摊后复用同一对象。
use super::*;
use dnf_game::{
    animation::CNRDAnimation,
    global::animation::{CreateAnimation, IsEnd, ProcAnimation, Rewind},
    physics::{MotionAxis, round_coordinate},
};
use dnf_protocol::player::PublicProfile;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Motion {
    Stay,
    Eat,
    Bite,
    Walk,
    Run,
}

impl Motion {
    /// 49F741..49F862 按数组下标持有五个 ANI，Run 与 Walk 共用图集，时序分别取 PVF。
    fn path(self) -> &'static str {
        match self {
            Self::Stay => "character/common/privatestore/donkey/donkey_stay.ani",
            Self::Eat => "character/common/privatestore/donkey/donkey_eat.ani",
            Self::Bite => "character/common/privatestore/donkey/donkey_bite.ani",
            Self::Walk => "character/common/privatestore/donkey/donkey_walk.ani",
            Self::Run => "character/common/privatestore/donkey/donkey_run.ani",
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Donkey {
    axes: [MotionAxis; 2],
    left: bool,
    run: bool,
    action: Motion,
    clock: CNRDAnimation,
    last: u64,
    stopped: u64,
    eating: bool,
    bites: u32,
    next_message: u64,
    showing_until: u64,
}

impl Donkey {
    /// 49FB30..49FB66 从主人脚点初始化。49F600 用 y-1 定位，避免与主人落在同一排序点。
    fn new(assets: &mut Assets, [x, y]: [i32; 2], now: u64) -> Result<Self> {
        Ok(Self {
            axes: [x, y - 1].map(|v| MotionAxis {
                position: v as f32,
                velocity: 0.,
                acceleration: 0,
                acceleration_remaining_ms: 0,
            }),
            left: false,
            run: false,
            action: Motion::Stay,
            clock: CreateAnimation(assets.game_animation(Motion::Stay.path())?, now as i32)?,
            last: now,
            stopped: now,
            eating: false,
            bites: 0,
            next_message: 0,
            showing_until: 0,
        })
    }
    /// 与城镇物理轴一致的整数脚点。
    pub(super) fn position(&self) -> [i32; 2] {
        self.axes.map(|a| round_coordinate(a.position))
    }
    /// 49F1C0..49F52D 先比较两轴距离，越过目标的轴停在目标，横距大于 180 持续跑到停步。
    fn follow(&mut self, owner: [i32; 2], now: u64) -> Result<bool> {
        let before = self.position();
        let dt = now.saturating_sub(self.last).min(i32::MAX as u64) as i32;
        for (i, axis) in self.axes.iter_mut().enumerate() {
            axis.advance(dt, None)?;
            let old = before[i] - owner[i];
            let new = round_coordinate(axis.position) - owner[i];
            if old.signum() != new.signum() && old != 0 {
                axis.position = owner[i] as f32;
            }
        }
        let [x, y] = self.position();
        let [dx, dy] = [owner[0] - x, owner[1] - y];
        let stop = dx.abs() < 60 && dy.abs() < 60;
        self.run = !stop && (self.run || dx.abs() > 180);
        let vx = if self.run {
            268
        } else if dy == 0 {
            134
        } else {
            112
        };
        let vy = if dx == 0 { 90 } else { 73 };
        self.axes[0].velocity = if stop { 0. } else { (dx.signum() * vx) as f32 };
        self.axes[1].velocity = if stop { 0. } else { (dy.signum() * vy) as f32 };
        if !stop && dx != 0 {
            self.left = dx < 0;
        }
        Ok(!stop)
    }
    /// 49F8AA..49FA67 静止六秒后在待机末帧进食。49F140 的提示仅属于已获权限的本机角色。
    fn advance(
        &mut self,
        assets: &mut Assets,
        owner: [i32; 2],
        local: bool,
        now: u64,
    ) -> Result<bool> {
        let before = (
            self.position(),
            self.action,
            self.clock.frame,
            self.left,
            self.showing_until > self.last,
        );
        let moving = self.follow(owner, now)?;
        self.last = now;
        let frames = ProcAnimation(&mut self.clock, now as i32)?;
        let end = self.clock.clip.frames.len() - 1;
        let mut next = self.action;
        if moving {
            self.showing_until = 0;
            self.eating = false;
            next = if self.run { Motion::Run } else { Motion::Walk };
        } else {
            match self.action {
                Motion::Walk | Motion::Run => {
                    next = Motion::Stay;
                    self.stopped = now;
                }
                Motion::Stay
                    if self.eating && (self.clock.frame == Some(end) || frames.contains(&end)) =>
                {
                    next = Motion::Eat
                }
                Motion::Stay if now.saturating_sub(self.stopped) > 6000 => self.eating = true,
                Motion::Eat if IsEnd(&self.clock) => {
                    next = Motion::Bite;
                    self.bites = assets.particle_random.next_value() % 4 + 1;
                }
                Motion::Bite if IsEnd(&self.clock) => {
                    if self.bites > 0 {
                        self.bites -= 1;
                        Rewind(&mut self.clock, now as i32)?;
                    } else {
                        next = Motion::Stay;
                        self.eating = false;
                        self.stopped = now;
                    }
                }
                _ => {}
            }
            if local && now > self.next_message {
                self.showing_until = now + 4000;
                self.next_message =
                    now + u64::from(8 + assets.particle_random.next_value() % 4) * 1000;
            }
        }
        if self.action != next {
            self.action = next;
            self.clock = CreateAnimation(assets.game_animation(next.path())?, now as i32)?;
        }
        Ok(before
            != (
                self.position(),
                self.action,
                self.clock.frame,
                self.left,
                self.showing_until > now,
            ))
    }
    /// 驴子的动画随普通层按脚点纵坐标排序，气泡和鼠标命中另在界面层处理。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        [x, y]: [i32; 2],
        id: u16,
    ) -> Result<()> {
        let ani = scene.add_control(
            Control::new(
                format!("private:donkey:ani:{id}"),
                [x, y],
                Parameters::Animation {
                    path: self.action.path().into(),
                },
            )?,
            assets,
        )?;
        scene.sync_game_animation(ani, &self.clock, self.left, 1.)
    }
    /// 本机仅允许点击 49F011..49F031 的脚点矩形，其他玩家的跟随驴不能触发本人的摆摊。
    pub(super) fn controls(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        [x, y]: [i32; 2],
    ) -> Result<()> {
        let rect = [x - 50, y - 50, 100, 60];
        let key = layout::text(scene, assets, font, "private:donkey", "", rect, [255; 4])?;
        scene.activation_rects.insert(key.index(), rect);
        if self.showing_until > self.last {
            let message = assets.strings.getStr(1337)?.to_owned();
            crate::game_ui::balloon::MessageBalloon::draw_text(
                scene,
                assets,
                font,
                "private:bubble",
                &message,
                [x, y - 50],
            )?;
        }
        Ok(())
    }
}

impl GameUi {
    /// 每名公开街道上的有权角色保有一个驴子；开店时冻结跟随，收摊从店面坐标继续移动。
    pub(crate) fn tick_private_donkeys(
        &mut self,
        assets: &mut Assets,
        town: &TownScene,
        profiles: &BTreeMap<u16, PublicProfile>,
        now: u64,
    ) -> Result<bool> {
        use dnf_pvf::equipment::{AUCTION_COUPON, PRIVATE_STORE};
        let id = town.entry.actor_id;
        let local = [PRIVATE_STORE, AUCTION_COUPON]
            .iter()
            .any(|&k| self.data.premium_seconds(k) > 0);
        let s = &mut self.private_store;
        let mut changed = false;
        let count = s.followers.len();
        s.followers.retain(|&actor, _| {
            !town.private
                && if actor == id {
                    local
                } else {
                    town.players.contains_key(&actor)
                        && profiles
                            .get(&actor)
                            .is_some_and(|p| p.private_store_enabled)
                }
        });
        if !town.private {
            let remote = town
                .players
                .iter()
                .filter(|(actor, _)| profiles.get(actor).is_some_and(|p| p.private_store_enabled))
                .map(|(&actor, p)| (actor, p.player.position()));
            for (actor, position) in remote.chain(local.then(|| (id, town.player.position()))) {
                let d = match s.followers.entry(actor) {
                    std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::btree_map::Entry::Vacant(e) => {
                        e.insert(Donkey::new(assets, position, now)?)
                    }
                };
                if let Some(stall) = s.stalls.get(&actor) {
                    for (axis, value) in d.axes.iter_mut().zip(stall.position) {
                        axis.position = f32::from(value);
                        axis.velocity = 0.;
                    }
                    d.last = now;
                    d.stopped = now;
                    d.eating = false;
                    d.showing_until = 0;
                } else {
                    changed |= d.advance(assets, position, actor == id, now)?;
                }
            }
        }
        Ok(changed || count != s.followers.len())
    }
}
