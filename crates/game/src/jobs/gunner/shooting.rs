//! CNGunner 的普通、向下及跳跃射击使用相同的对象发射器。
use crate::global::animation::{
    CreateAnimation, GetAniFrameNumber, GetAnimationFrameIndex, GetCurrentAnimation, IsEnd,
    ProcAnimation,
};
use crate::global::attack::{
    GetCurrentAttackBonusRate, SetCurrentAttackBonusRate, SetCurrentAttackDirection, SetCurrentAttackeDamageAct,
    SetCurrentAttacknBackForce, SetCurrentAttacknUpForce, SetCustomDamageType,
};
use crate::global::motion::{GetOppositeDirection, GetVelocity, SetZVelocity};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{
    GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel,
};
use crate::global::state::AddSetStatePacketActiveObject;
use super::super::{basic::BasicJob, player::{FollowingEffect,PlayerEffects}};
use super::{HEAD_SHOT,LIFT_SHOT,ranger::{self,FAST_SHOOT,TURNING_SHOOT}};
use crate::animation::AnimationClip;
use crate::skill::SkillModifierChain;
use crate::{
    character::{
        actions::CommonCommandMatches,
        movement::MovementDirection,
        runtime::CharacterRuntime,
        state::{CharacterState, PauseKind},
    },
    particle::Emitter,
    passive_object::{CollisionAnimations, EffectClip, ObjectEmitter, ObjectWorld},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{Archive, particle::GunInfo, passive_object::declarations};
use crate::character::weapon::GunnerWeapon;
use std::sync::Arc;

/// 704E70、704F20、704F70 分别处理拔枪、收枪和握枪。踏射和普通射击共用。
pub(super) struct WeaponSounds {
    pub draw: &'static str,
    jump: &'static str,
    grab: &'static str,
    pub holster: &'static str,
}

/// 0 至 3 走枪械分支，手弩单独选择四组音效。
pub(super) fn sounds(kind: GunnerWeapon) -> WeaponSounds {
    if kind == GunnerWeapon::Bowgun {
        WeaponSounds { draw: "BOWGUN_DRAW1", jump: "BOWGUN_DRAW3", grab: "BOWGUN_GRAB", holster: "BOWGUN_IN" }
    } else {
        WeaponSounds { draw: "GUN_DRAW1", jump: "GUN_DRAW3", grab: "GUN_GRAB", holster: "GUN_IN" }
    }
}

/// 71BE5A、71CDBC 在达到拔枪帧时才经 +644 取枪型，普通射击与男踏射共用。
pub(super) fn draw_sound(resources: &crate::character::runtime_resources::CharacterResources) -> Option<&'static str> {
    resources.gunner_weapon.map(|kind| sounds(kind).draw)
}

mod advanced;
mod launcher_cannon;
mod spitfire_napalm;
use spitfire_napalm::Napalm;
pub(in crate::jobs) use launcher_cannon::ID as LAUNCHER_CANNON;
pub(in crate::jobs) use spitfire_napalm::NAPALM;

struct Shot {
    mode: usize,
    draw: i32,
    next: i32,
    end: i32,
    fired: bool,
    extra: bool,
    received: std::cell::Cell<u8>,
    skill: Option<i32>,
}
impl Shot {
    /// 708E9F 由同一 1A 处理地狱烈炎和加农炮。前摇已经包含在消息内。
    fn release(&mut self,time:i32,delay:i32,rate:i32){
        self.draw=time;
        self.next=time.wrapping_add(delay);
        self.end=self.next.wrapping_add(100000/rate);
    }
}
/// 71611D 和 717352 的两个私有阶段表，准备动作与发射动作使用不同的主体。
#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Drawing {
        skill: Option<i32>,
    },
    Sliding(super::slide::Slide),
    JumpDrawing,
    Firing(Shot),
    // 7169CF 换装填动画后仍属同一次普攻。保留本次发射参数到下一条角色状态。
    Reload(Shot),
    JumpEnd,
}
/// 70668E 指向的枪械资料和依赖枪型的显示资源。连射、蓄力、滑铲等动作归角色持有。
pub(in crate::jobs) struct GunResources {
    info: GunInfo,
    ammo: super::ammo::AmmoResources,
    flashes: Vec<(String, Arc<AnimationClip>)>,
    emitters: Vec<ObjectEmitter>,
}

impl GunResources {
    /// 705710 先取本枪型的默认值，三种射法的 PTL 和枪口必须与同一把枪对应。
    pub(in crate::jobs) fn load(a: &Archive, kind: GunnerWeapon) -> Result<Self> {
        let info = GunInfo::load(a, kind.index())?;
        let emitters = info.strings[..3]
            .iter()
            .map(|p| {
                let mut emitter = ObjectEmitter::load(a, p)?;
                // 7058DC 的第九列写入 +340C，67990F 将其复制给子弹的 +530。
                emitter.piercing_power = Some(info.integers[8]);
                Ok(emitter)
            })
            .collect::<Result<_>>()?;
        // 705E50 按实际枪械子类型拼接三种方向，左轮与自动手枪共用 Pistol。
        let suffix=match kind {GunnerWeapon::Revolver|GunnerWeapon::AutomaticPistol=>"pistol",
            GunnerWeapon::Rifle=>"musket",GunnerWeapon::HandCannon=>"handcannon",GunnerWeapon::Bowgun=>"bowgun"};
        let flashes = ["up", "down", "jump"]
            .into_iter()
            .map(|direction| {
                let path =
                    format!("character/gunner/effect/animation/shooteffect/{direction}{suffix}.ani");
                let ani = dnf_pvf::ani::Animation::parse(&a.read(&path)?)?;
                Ok((path, Arc::new(AnimationClip::from_animation(&ani)?)))
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            info,
            ammo: super::ammo::AmmoResources::load(a, kind)?,
            flashes,
            emitters,
        })
    }
}

pub struct Gunner {
    pub(in crate::jobs) melee: Option<super::Melee>,
    pub(in crate::jobs) tactical: Option<Box<super::spitfire::Tactical>>,
    pub(super) awakening: Option<Box<super::mechanic::awakening::Awakening>>,
    pub(in crate::jobs) cannon:launcher_cannon::Cannon,
    napalm: Option<Napalm>,
    pub(in crate::jobs) rapid: super::ranger_rapid::Resources,
    volley: advanced::Volley,
    pub(super) info: GunInfo,
    pub(super) ammo: super::ammo::AmmoResources,
    defaults: [i32; 10],
    collision: Arc<CollisionAnimations>,
    slide: super::slide::SlideResources,
    lift_flashes: [EffectClip; 2],
    revolver_flashes: [EffectClip;3],
    lift_bullet: EffectClip,
    head_flashes: [EffectClip; 2],
    pub(super) head_hits: Arc<[EffectClip; 2]>,
    desperado: super::ranger_awakening::DesperadoBullet,
    pub(in crate::jobs) sudden_death: Arc<EffectClip>,
    pub(super) flashes: Vec<(String, Arc<AnimationClip>)>,
    pub(super) emitters: Vec<ObjectEmitter>,
    pub(super) female: bool,
    delay_rate: f32,
    draw_rate: f32,
    current: Stage,
    count: i32,
    triple_clutch:bool,
    // 716174 的转身标志和 716312 的连射入口在普通攻击内重入时保留。
    turning:bool,
    fast:bool,
}
impl Gunner {
    /// 706660 只替换当前枪械资料。此后按事件时刻查枪型，既有动作时钟、发射许可和物件均不重建。
    pub(in crate::jobs) fn install_gun(&mut self, gun: GunResources) {
        self.defaults = gun.info.integers;
        self.info = gun.info;
        self.ammo = gun.ammo;
        self.flashes = gun.flashes;
        self.emitters = gun.emitters;
    }

    /// 706660 → 7057C5。只覆盖当前实例提供且不等于 -1 的列，同子类换装也从原 ETC 恢复。
    pub(in crate::jobs) fn install_equipment(&mut self, values: &[i32]) {
        let mut columns = self.defaults;
        for (column, &value) in columns.iter_mut().zip(values) {
            if value != -1 {
                *column = value;
            }
        }
        self.info.integers = columns;
        for emitter in &mut self.emitters {
            emitter.piercing_power = Some(columns[8]);
        }
    }

    /// 返回当前射击实际读取的十列，供装备装卸和动作回归核对。
    pub(in crate::jobs) fn columns(&self) -> &[i32; 10] {
        &self.info.integers
    }
    /// 原 705710 的三条发射路径与 702E90 的职业倍率。
    pub fn load(a: &Archive, job: BasicJob, kind: GunnerWeapon) -> Result<Self> {
        let GunResources { info, ammo, flashes, emitters } = GunResources::load(a, kind)?;
        let female = job == BasicJob::AtGunner;
        let (delay_rate, draw_rate) = if female {
            let fields = declarations(&a.read("data/skill/gunner.sd")?)?;
            let rate = |name: &str| -> Result<f32> {
                Ok(fields
                    .iter()
                    .filter(|d| d.tag == "[float]")
                    .flat_map(|d| d.values.as_chunks::<2>().0)
                    .find(|p| p[0] == name)
                    .context("missing gun delay rate")?[1]
                    .parse()?)
            };
            (
                rate("at gun shoot delay rate")?,
                rate("at gun draw speed rate")?,
            )
        } else {
            (1., 1.)
        };
        Ok(Self {
            cannon:launcher_cannon::Cannon::load(a)?,
            napalm: Some(Napalm::load(a, female)?),
            ammo,
            rapid: super::ranger_rapid::Resources::load(a,female)?,
            flashes,
            revolver_flashes: ranger::flashes(a)?,
            lift_flashes: [
                EffectClip::load(a, "character/gunner/effect/animation/liftshotup.ani")?,
                EffectClip::load(a, "character/gunner/effect/animation/liftshotdown.ani")?,
            ],
            head_flashes: [
                EffectClip::load(a,"character/gunner/effect/animation/headshotup.ani")?,
                EffectClip::load(a,"character/gunner/effect/animation/headshotdown.ani")?,
            ],
            desperado: super::ranger_awakening::DesperadoBullet::load(a)?,
            sudden_death: Arc::new(EffectClip::load(a, "character/gunner/effect/animation/hiteffect/suddendeath.ani")?),
            head_hits: Arc::new([
                EffectClip::load(a,"character/gunner/effect/animation/headshotmonsterdown.ani")?,
                EffectClip::load(a,"character/gunner/effect/animation/headshotmonsterup.ani")?,
            ]),
            lift_bullet: EffectClip::load(
                a,
                "character/gunner/effect/animation/bullet/liftshot.ani",
            )?,
            slide: super::slide::SlideResources::load(a, female)?,
            // 679313..6793DC 的普通弹对象回调，本地初装共用同一对资源。
            collision: Arc::new(CollisionAnimations {
                floor: EffectClip::load(
                    a,
                    "character/gunner/effect/animation/hiteffect/collisionfloor.ani",
                )?,
                wall: EffectClip::load(
                    a,
                    "character/gunner/effect/animation/hiteffect/collisionwall.ani",
                )?,
            }),
            defaults: info.integers,
            info,
            emitters,
            melee: None,
            tactical: None,
            awakening: None,
            female,
            delay_rate,
            draw_rate,
            current: Stage::Idle,
            volley: advanced::Volley::default(),
            count: 0,
            triple_clutch:false,
            turning:false,
            fast:false,
        })
    }
    /// 6FD950、6FD9B0 读取子弹坐标，6FD9E0、6FDA70 读取火光坐标。两者经 6FE330 修正。
    pub(super) fn offset(&self, mode: usize, last: bool, flash: bool, right: bool) -> [i32; 3] {
        // 71AF05…71AF3E、71C154…71C17B 在两种方向及跳射分别查 +644。
        // DD4B90、DD4BD8、DD4C20 与 DD4888、DD48D0、DD4918 每行三轴。弹体起点不查枪型。
        const FLASH: [[[[i32; 3]; 3]; 5]; 2] = [
            [
                [[86,0,117], [80,0,76], [53,0,64]],
                [[87,0,121], [80,0,79], [51,0,64]],
                [[108,0,122], [97,0,66], [66,0,50]],
                [[100,0,109], [92,0,70], [66,0,52]],
                [[75,0,114], [80,0,76], [53,0,60]],
            ],
            [
                [[84,0,102], [75,0,72], [59,0,56]],
                [[85,0,106], [77,0,68], [60,0,55]],
                [[106,0,107], [94,0,55], [78,0,41]],
                [[98,0,94], [89,0,59], [65,0,36]],
                [[73,0,99], [77,0,65], [62,0,49]],
            ],
        ];
        let (bullet, extra) = if self.female {
            (
                [[45, 0, 104], [41, 0, 79], [38, 0, 67]],
                [[46, -6], [46, -5], [0, 0]],
            )
        } else {
            (
                [[47, 0, 119], [44, 0, 90], [30, 0, 83]],
                [[38, -7], [34, -5], [7, 7]],
            )
        };
        let mut v = if flash {
            FLASH[usize::from(self.female)][self.ammo.kind.index()][mode]
        } else {
            bullet[mode]
        };
        if last {
            v[0] += extra[mode][0];
            v[2] += extra[mode][1];
        }
        if !flash && mode == 2 && !self.female {
            let shift = if last { 4 } else { -4 };
            v[1] += shift;
            v[2] += shift;
        }
        if !right {
            v[0] = -v[0];
        }
        v
    }
    /// 71BCBC、71C383 地面看动作序号，跳射看本次已发射的次数。收发与地图边缘检查使用同一规则。
    fn last_shot(count: i32, r: &CharacterRuntime, mode: usize) -> bool {
        if mode == 2 { count % 2 == 1 } else { r.action.getAttackIndex() == 1 }
    }

    /// 944F1F 接收的是实际枪弹原点。项目边界检查只反推可行的施放中心，不要求与观察席的 04 坐标相等。
    pub(in crate::jobs) fn permits_muzzle_origin(
        &self,
        r: &CharacterRuntime,
        map: &crate::world::CNRDMap,
        p: &dnf_protocol::peer::PassiveObjectPacket,
        walking: bool,
    ) -> bool {
        let mode = if walking {
            0
        } else {
            // 观察席先于 15 进入同一发的收招时，仍保留这一发的动作和发射器。
            let (Stage::Firing(shot) | Stage::Reload(shot)) = &self.current else {
                return false;
            };
            if !matches!(
                (GetState(&r.action), shot.mode),
                (CharacterState::NormalAttack, 0 | 1) | (CharacterState::JumpAttack, 2)
            ) || matches!(shot.skill, Some(launcher_cannon::ID | NAPALM))
            {
                return false;
            }
            shot.mode
        };
        let emitter = &self.emitters[mode];
        if emitter.template(p.index).is_none() {
            return false;
        }
        let right = p.motion.right;
        let possible = |delta: [i32; 3]| {
            let pos = p.motion.position;
            let [x, y, z] = emitter.particle.creation_pos;
            let dx = if right { x } else { -x };
            let Some(x) = pos[0].checked_sub(delta[0]).and_then(|n| n.checked_sub(dx)) else { return false };
            let Some(y) = pos[1].checked_sub(delta[1]).and_then(|n| n.checked_sub(y)) else { return false };
            i64::from(pos[2]) >= i64::from(delta[2]) + i64::from(z) && crate::global::motion::IsinMapArea(map, [x, y])
        };
        if walking {
            // 1A 与 15 独立到达。两只手的轴偏移必须成对匹配，不按本机换手帧推断发射时刻。
            super::ranger_rapid::permits_walk_offset(self, right, possible)
        } else {
            possible(self.offset(mode, Self::last_shot(self.count, r, mode), false, right))
        }
    }

    /// 原射击子状态使用 etc motion 下标，重置同一主体的时间轴。
    fn select(r: &mut CharacterRuntime, index: usize) -> Result<()> {
        super::super::basic::select_extra_motion(r,index)
    }
    /// 703070..7030D6 仅在拔枪阶段乘手炮精通。射击收招使用 702FB0，见 reload_rate。
    pub(super) fn draw_rate(&self, r: &CharacterRuntime) -> i32 {
        let speed = (f64::from(r.resources.attributes.attack_speed) * f64::from(0.001_f32)) as f32;
        let speed = if self.ammo.kind == GunnerWeapon::HandCannon {
            speed * r.resources.weapon_mastery.draw_rate.unwrap_or(1.)
        } else {
            speed
        };
        crate::numeric::truncate_i32(f64::from(self.info.integers[9]) * f64::from(speed * self.draw_rate)).max(1)
    }
    /// 702E90 仅发射后延迟扣除左轮精通，再取女枪手 SD 倍率，乘枪械当前列。
    pub(super) fn delay(&self,r:&CharacterRuntime,modifier:&mut SkillModifierChain,index:usize)->i32 {
        let mut factor=(1000. / f64::from(r.resources.attributes.attack_speed)) as f32;
        if index==1 {
            let bonus=ranger::revolver_column(self.ammo.kind,r,modifier,22,0);
            factor=(f64::from(factor)-f64::from(bonus)*f64::from(0.01_f32)) as f32;
        }
        crate::numeric::truncate_i32(f64::from(self.info.integers[3+index])*f64::from(factor*self.delay_rate))
    }
    /// 702FB0 在角色攻速上叠加快速填装第零列，然后乘枪械收招列。末发换弹时重新查询。
    pub(super) fn reload_rate(&self,r:&CharacterRuntime,modifier:&mut SkillModifierChain)->i32 {
        let base=(f64::from(r.resources.attributes.attack_speed)*f64::from(0.001_f32)) as f32;
        let bonus=ranger::revolver_column(self.ammo.kind,r,modifier,23,0);
        crate::numeric::truncate_i32(f64::from(self.info.integers[5])*
            (f64::from(base)+f64::from(bonus)*f64::from(0.01_f32))).max(1)
    }
    /// 71AF43、71C247、71DFE6 只为已学左轮精通的左轮枪挂独立火光，沿用枪口的世界偏移。
    pub(super) fn revolver_flash(
        &self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        mode: usize,
        offset: [i32; 3],
    ) -> Result<()> {
        if self.ammo.kind != GunnerWeapon::Revolver || GetSkillLevel(&r.skills, 22) <= 0 {
            return Ok(());
        }
        let flash=&self.revolver_flashes[mode];
        let mut animation=flash.start(r.resources.now_ms)?;
        // EffectClip::start 已进入首帧，沿用 ADE170 的运行时变速并保留当前时钟。
        animation.setSpeedRate(r.resources.animation_percent,r.resources.now_ms)?;
        ProcAnimation(&mut animation, r.resources.now_ms)?;
        fx.following.push(FollowingEffect {
            variation: [0; 2],
            path: flash.path.into(),
            animation,
            offset,
            mirrored: GetDirection(&r.resources) == MovementDirection::Left,
        });
        // 71B055 的音效只在地面射击调用；跳射及移动射击没有该调用。
        if mode != 2 && GetState(&r.action) == CharacterState::NormalAttack {
            r.resources.play("R_PANING");
        }
        Ok(())
    }
    /// 6FFAC0 普攻、快速拔枪接受回枪，其他以普攻实现的射击技能不能接枪。
    pub(in crate::jobs) fn can_catch_gunhawk(&self)->bool {
        match &self.current {
            Stage::Drawing {skill} | Stage::Firing(Shot {skill,..}) | Stage::Reload(Shot {skill,..}) =>
                matches!(*skill, None | Some(super::ranger::FAST_SHOOT)),
            _ => false,
        }
    }
    /// 原 +490 在准备和射击期接管空中完成，触地仍走公共落地分支。
    pub fn owns_jump_completion(&self) -> bool {
        matches!(
            &self.current,
            Stage::JumpDrawing | Stage::Firing(Shot { mode: 2, .. })
        )
    }
    /// +3414 对应的技能在拔枪和实际发射两个阶段都禁止普攻强制取消。
    pub fn shooting_skill(&self) -> bool {
        matches!(
            self.current,
            Stage::Drawing { skill: Some(_) }
                | Stage::Firing(Shot {
                    skill: Some(_),
                    ..
                })
        )
    }
    /// 70D1F9 在公共入口重写速度和主体前保存滑铲参数。
    pub fn prepare_slide(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        self.current = Stage::Sliding(super::slide::Slide::prepare(r)?);
        Ok(())
    }
    /// 71611D..7164E3 和 717352..71773C 根据旧阶段决定继续普通主体还是切换到 etc 动作。
    pub fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        args: &[i32],
        start_skill: Option<i32>,
        previous_state:CharacterState,
        modifier: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let old = std::mem::take(&mut self.current);
        // 70BBC6、7172F6 只在地面射击回站立、跳射回跳跃时按现用武器收枪，同状态续段不播。
        if matches!(
            (previous_state, GetState(&r.action)),
            (CharacterState::NormalAttack, CharacterState::Standing)
            | (CharacterState::JumpAttack, CharacterState::Jump))
        {
            r.resources.play(sounds(self.ammo.kind).holster);
        }
        if start_skill.is_some() || GetState(&r.action) != CharacterState::NormalAttack {
            self.cannon.leave(fx);
        }
        ensure!(
            start_skill != Some(launcher_cannon::ID) || self.ammo.kind == GunnerWeapon::HandCannon,
            "CannonBall requires HandCannon"
        );
        if let Some(n) = &mut self.napalm
            && (start_skill.is_some() || GetState(&r.action) != CharacterState::NormalAttack)
        {
            n.leave(r, fx)?;
        }
        let jump = GetState(&r.action) == CharacterState::JumpAttack;
        if start_skill.is_some()
            || previous_state != CharacterState::NormalAttack
            || GetState(&r.action) != CharacterState::NormalAttack
        {
            self.turning = start_skill == Some(TURNING_SHOOT);
            self.fast = start_skill == Some(FAST_SHOOT);
        }
        let start_skill = start_skill.map(ranger::use_index);
        if !jump
            && GetState(&r.action) == CharacterState::NormalAttack
            && (previous_state != CharacterState::NormalAttack || start_skill.is_some())
        {
            // 7162AB 只在首次进入本次射击时更新，后续拔枪、发射与换弹保留同一标记。
            self.triple_clutch=start_skill==Some(LIFT_SHOT) && previous_state.job::<super::GunnerState>()==Some(super::GunnerState::FastKnee);
        }
        if !jump && GetState(&r.action) != CharacterState::NormalAttack {
            self.count = 0;
            if GetState(&r.action) == CharacterState::DashAttack {
                let Stage::Sliding(slide) = old else {
                    anyhow::bail!("missing gunner dash attack entry")
                };
                slide.hold(r,modifier)?;
                self.current = Stage::Sliding(slide);
            }
            return Ok(());
        }
        let last = !jump && r.action.getAttackIndex() == 1;
        if jump {
            r.action.jump_attack_limit = super::ammo::jump_limit(r,self.ammo.kind,self.info.integers[1],modifier);
            // 原跳射次数只统计实际射击，准备和收招再次收到同一状态号都不算一发。
            r.action.jump_attack_count = self.count;
        }
        let draw = start_skill.is_some()
            || matches!(old, Stage::Idle)
            || (last && matches!(old, Stage::Firing(Shot { mode: 0 | 1, .. })));
        if draw {
            if !self.female && (matches!(old,Stage::Idle) || start_skill.is_some()) {
                let limit=if jump {r.action.jump_attack_limit} else {self.info.integers[0].wrapping_add(1)};
                if matches!(start_skill,None|Some(11)) {
                    self.volley.begin(r,modifier,limit)?;
                } else {
                    self.volley=advanced::Volley::default();
                }
            }

            let mut rate = self.draw_rate(r);
            if self.fast {
                // 716EB1…716ED5 快速拔枪直接增加整数速率，末发再次拔枪也读当前列。
                let s = GetSkill(&r.skills, FAST_SHOOT)
                    .filter(|s| s.level > 0)
                    .context("unlearned FastShoot")?;
                rate = rate.wrapping_add(GetLevelData(s, 0, s.level, Some(modifier)));
            }
            // 716F8C…716FEB 保留原 [0,0] 速度来源及等级一列倍率，交公共移动控制处理。
            let multiplier = if start_skill == Some(HEAD_SHOT) {
                let shot = GetSkill(&r.skills, HEAD_SHOT).context("missing head shot skill")?;
                1. + GetLevelData(shot, 1, shot.level, Some(modifier)) as f32 * 0.01
            } else {
                1.
            };
            r.movement.SetStaticSpeedInfo(
                [i32::from(jump), 0],
                [rate; 2],
                [multiplier; 2],
                &mut r.physics,
                &mut r.resources,
            )?;
            self.current = if jump {
                super::ammo::hover(r,fx,false)?;
                r.resources.play(sounds(self.ammo.kind).jump);
                Stage::JumpDrawing
            } else {
                // 71BE0E..71BE86 首发在准备期第一次更新，末发等到第 2 帧。
                r.resources
                    .sound_at_frame_with(if last { 2 } else { 0 }, draw_sound);
                Stage::Drawing {
                    skill: start_skill.filter(|id|*id!=FAST_SHOOT),
                }
            };
            if start_skill==Some(NAPALM){
                self.napalm.as_mut().context("missing NapalmBomb")?.begin(r,modifier)?;
            }
            if start_skill==Some(FAST_SHOOT) {
                self.count=0;
                r.resources.play(if self.female {"FG_SLIDING_02"} else {"GN_FASTESTGUN"});
                ranger::attach(fx,r,0,0)?;
            } else if let Some(skill)=start_skill {
                // 7161DD、716FF1、7171DB，末发拔枪从第 2 帧开始；技能语音与握枪声分别触发。
                self.count = 0;
                let first = if skill == LIFT_SHOT && self.triple_clutch {
                    GetAniFrameNumber(
                        GetCurrentAnimation(&r.resources.motions)
                            .context("missing shot body")?
                            .1,
                    ) as i32
                        - 3
                } else {
                    2
                };
                r.resources.motions.seek_frame(first, r.resources.now_ms)?;
                if self.turning {
                    ranger::turn(r,fx,self.female)?;
                } else if skill!=launcher_cannon::ID {r.resources.play(match (skill,self.female) {
                    (NAPALM,false)=>"GN_BURNING_SHOT",
                    (NAPALM,true)=>"FG_LIGHTSHOT",
                    (HEAD_SHOT,false)=>"R_GN_HEAD_SHOT",
                    (HEAD_SHOT,true)=>"R_FG_HSHOT",
                    (_,false)=>"R_GN_RISING_SHOT",
                    (_,true)=>"FG_RISINGSHOT",
                });}
                // 7161F5 只对地图本机主角调用 5609F0；APC 控制权不等于本机角色。
                if skill == HEAD_SHOT
                    && IsMyControlObject(r)
                    && modifier.ai.is_none()
                    && let Some(shake) = GetSkill(&r.skills, HEAD_SHOT).and_then(|s| s.shake_screen(-1))
                {
                    world.outputs.push((
                        0,
                        r.position(),
                        GetDirection(&r.resources) == MovementDirection::Right,
                        crate::action::Command::Shake(shake),
                    ));
                }
            }
            return Ok(());
        }
        let skill = if last {if let Stage::Drawing { skill }=old {skill}else{None}}else{None};
        if jump && self.count >= r.action.jump_attack_limit {
            return self.finish(r, jump,modifier);
        }
        let mode = if jump {
            2
        } else {
            usize::from(skill == Some(NAPALM) || args.get(1) == Some(&1))
        };
        // 71690F..71699D，首发与末发各有一次握枪声，空中另走 717352。
        if !jump && (last || self.count == 0) {
            r.resources.play(sounds(self.ammo.kind).grab);
        }
        self.count += 1;
        if jump {
            super::ammo::hover(r,fx,true)?;
            r.action.jump_attack_count = self.count;
        }
        r.movement
            .SetStaticSpeedInfo([0; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        Self::select(
            r,
            if jump {
                5
            } else {
                2 * usize::from(last) + mode
            },
        )?;
        let speed = r.resources.attributes.attack_speed;
        ensure!(speed > 0, "invalid gunner attack speed");
        if self.fast && (last || self.count==1) {
            ranger::attach(fx,r,if last {3+mode} else {1+mode},0)?;
        }
        // 717643 的跳射沿用跳跃状态计时，702E90 返回的延时加在当前已用时间上。
        let draw = r.resources.GetStateTimer()
            + self.delay(r,modifier,0);
        let next = draw + self.delay(r,modifier,1);
        let rate = self.reload_rate(r,modifier);
        let end = next
            + if skill==Some(LIFT_SHOT) {
                // 7165D5..716632，收招用本职业 SKL 静态列零和 702FB0 的速率。
                let shot = GetSkill(&r.skills, LIFT_SHOT).context("missing shot skill")?;
                GetIntData(shot, 0, Some(modifier)).wrapping_mul(1000) / rate
            } else if last {
                100000 / rate
            } else {
                (250000 / rate).max(125)
            };
        let mut shot = Shot {
            mode,
            draw,
            next,
            end,
            fired: false,
            extra: false,
            received: std::cell::Cell::new(0),
            skill,
        };
        if skill==Some(NAPALM){
            self.napalm.as_mut().context("missing NapalmBomb")?.ready(r,modifier,&mut shot)?;
        }
        if skill==Some(launcher_cannon::ID) {
            self.cannon.start(r,modifier,fx,draw,mode,self.female)?;
        }
        self.current=Stage::Firing(shot);
        Ok(())
    }
    /// 7169CF 与 717520 分别装入装填和空中结束主体。
    fn finish(&mut self, r: &mut CharacterRuntime, jump: bool,modifier:&mut SkillModifierChain) -> Result<()> {
        let rate = self.reload_rate(r,modifier);
        r.movement.SetStaticSpeedInfo(
            [0; 2],
            [1000, rate],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        if !jump && !matches!(self.current,Stage::Firing(Shot{skill:Some(HEAD_SHOT|NAPALM|launcher_cannon::ID),..})) {
            r.resources.play(if self.female {
                "R_FG_FINALSHOT"
            } else {
                "R_GN_FINAL_SHOT"
            });
        }
        self.current = if jump {
            Stage::JumpEnd
        } else {
            let Stage::Firing(shot) = std::mem::take(&mut self.current) else {
                anyhow::bail!("reload without a firing action")
            };
            Stage::Reload(shot)
        };
        Self::select(r, if jump { 8 } else { 4 })
    }
    /// 71BFF2..71C142 跳射后水平后移，并将垂直速度减半后加上默认武器的第二个轴参数。
    fn recoil(&self, r: &mut CharacterRuntime) -> Result<()> {
        use crate::character::{
            movement::MovementAxisParameters, movement_control::MovementAxisControl,
            state::GravityMode,
        };
        let facing = GetDirection(&r.resources);
        let input = r.resources.input_directions[0];
        let power = self.info.integers[2];
        let speed = if input == facing {
            0
        } else if input == GetOppositeDirection(facing) {
            power + 286 * r.resources.attributes.movement_speed / 1000
        } else {
            power
        };
        r.movement.SetStaticMoveInfo(
            0,
            MovementAxisControl {
                parameters: MovementAxisParameters {
                    straight_speed: speed,
                    diagonal_speed: speed,
                    acceleration: 0,
                },
                accept_direction_input: false,
                stop_at_zero_velocity: false,
            },
            &mut r.physics,
        )?;
        super::super::basic::directions(
            r,
            [GetOppositeDirection(facing), MovementDirection::Stopped],
        )?;
        r.action.SetZAccel(
            GravityMode::WeightAdjusted,
            0,
            &mut r.physics,
            &mut r.resources,
        )?;
        let velocity = GetVelocity(&r.physics, 2) * 0.5 + power as f32;
        SetZVelocity(&mut r.physics, velocity)?;
        Ok(())
    }
    /// 720FEB..721394 在准备末帧重新请求同状态，71AEAE、71BF6D 各自仅发射一次。
    pub fn update(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        frame: crate::particle_quality::EffectFrame,
    ) -> Result<()> {
        if crate::global::state::GetPauseType(&r.movement) != PauseKind::None {
            return Ok(());
        }
        let now = r.resources.now_ms;
        if self.advance_napalm(r,world,fx,modifier)? { return Ok(()); }
        let elapsed = r.resources.GetStateTimer();
        if matches!(self.current, Stage::Firing(Shot{skill:Some(launcher_cannon::ID),..})){
            return self.update_cannon(r,modifier,world,fx,elapsed,frame.grade);
        }
        let down = i32::from(r.resources.input_directions[1] == MovementDirection::Down);
        let Some((_, body)) = GetCurrentAnimation(&r.resources.motions) else {
            return Ok(());
        };
        let frame = GetAnimationFrameIndex(body);
        let last_frame = Some(GetAniFrameNumber(body) - 1);
        let finished = IsEnd(body);
        let controlling = IsMyControlObject(r);
        let landed = r.vertical_motion == crate::physics::AxisMotionState::Blocked;
        let s = match &mut self.current {
            Stage::Sliding(slide) => {
                return slide.update(&self.slide, r, world, fx, elapsed);
            }
            Stage::Drawing { skill } => {
                if *skill == Some(launcher_cannon::ID) && !self.cannon.armor {
                    SetCustomDamageType(&mut r.resources.motions, Some(1), now)?;
                    self.cannon.armor = true;
                }
                // 6FE704 让地狱烈炎总是走下射，即使没有向下输入。
                let down=if *skill==Some(NAPALM){1}else{down};
                if frame == last_frame {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::NormalAttack,
                        vec![r.action.getAttackIndex(), down],
                        0,
                        controlling,
                    );
                }
                return Ok(());
            }
            Stage::JumpDrawing => {
                if finished && !landed {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::JumpAttack,
                        vec![],
                        0,
                        controlling,
                    );
                }
                return Ok(());
            }
            Stage::Firing(s) => s,
            _ => return Ok(()),
        };
        let mode = s.mode;
        let skill = s.skill;
        let jump = mode == 2;
        if jump && landed {
            return Ok(());
        }
        let last = Self::last_shot(self.count, r, mode);
        if elapsed >= s.draw && !s.fired {
            let extra=s.extra;
            if jump {
                Self::select(r, if last { 6 } else { 7 })?;
                self.recoil(r)?;
            } else {
                r.resources.motions.seek_frame(1, now)?;
            }
            let right = GetDirection(&r.resources) == MovementDirection::Right;
            self.revolver_flash(r,fx,mode,self.offset(mode,last,true,right))?;
            // 71BB17..71BBD3、71C147..71C22E 先建立火光，随后由控制端发射独立对象。
            if let Some(skill)=skill {
                // 71B997/71BA2E..71BB12 额外枪口光和普通枪口光共用 6FD9E0 的坐标。
                let flash = if skill==HEAD_SHOT {&self.head_flashes[mode]}else{&self.lift_flashes[mode]};
                fx.following.push(FollowingEffect {
                    variation: [0; 2],
                    path: flash.path.into(),
                    animation: flash.start(now)?,
                    mirrored: !right,
                    offset: self.offset(mode, last, true, right),
                });
            }
            let (path, clip) = &self.flashes[mode];
            let mut animation = CreateAnimation(clip.clone(), now)?;
            animation.set_speed(r.resources.animation_percent)?;
            ProcAnimation(&mut animation, now)?;
            fx.following.push(FollowingEffect {
                // 705FC7..706002 传入 (0,728EE0())，无特殊弹药的返回值为 4。
                variation: [0, super::ammo::variation(r)],
                path: path.clone(),
                animation,
                mirrored: !right,
                offset: self.offset(mode, last, true, right),
            });
            // 71BD1A、71C510 的第二次发射重用本次射击动作，不再递增普通射击计数。
            let delay = if extra {
                None
            } else {
                self.volley
                    .delay(self.count, jump, self.ammo.kind, r, modifier)
            };
            if let Stage::Firing(s) = &mut self.current {
                if let Some(delay) = delay {
                    s.extra = true;
                    s.draw = s.draw.wrapping_add(delay);
                    s.next = s.next.max(s.draw);
                } else {
                    s.fired = true;
                }
            }
            // 71BCBC 的普通/末发选择与 71C383 跳射都不依赖本机是否创建子弹。
            r.resources
                .play(&self.info.strings[3 + usize::from(!jump && last)]);
            if !IsMyControlObject(r) {
                return Ok(());
            }
            let offset = self.offset(mode, last, false, right);
            let position = r.position();
            let origin = std::array::from_fn(|i| (position[i] + offset[i]) as f32);
            let start = world.instances.len();
            self.emitters[mode].emit(&mut Emitter::new(now), world, now, origin, right, || {
                r.damage.random_value()
            })?;
            // 67983B..679902、67716A..6771CF 直射与下射、跳射使用两套不同的命中 ANI。
            for object in &mut world.instances[start..] {
                self.install_shot(object, r, modifier, mode, skill, last)?;
                if let Some(owner) = r.network_identity {
                    self.emitters[mode].register_emission(object, owner)?;
                }
            }
        } else if jump && finished {
            Self::select(r, 5)?;
        }
        let Stage::Firing(s) = &self.current else {
            unreachable!()
        };
        if s.extra && !s.fired {return Ok(())}
        let attack = CommonCommandMatches::from_checker(&r.checker, &r.bindings).attack;
        if jump {
            // 72135D 再读取当前附加与枪械。滞空中效果到期时也能按真实上限收招。
            r.action.jump_attack_limit=super::ammo::jump_limit(r,self.ammo.kind,self.info.integers[1],modifier);
            if elapsed >= s.next && (self.count >= r.action.jump_attack_limit || attack) {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::JumpAttack,
                    vec![],
                    0,
                    controlling,
                );
            }
        } else if !last && elapsed >= s.next && attack {
            let final_index = i32::from(self.count >= self.info.integers[0] - 1);
            AddSetStatePacketActiveObject(
                &mut r.queue,
                CharacterState::NormalAttack,
                vec![final_index, down],
                0,
                controlling,
            );
        } else if elapsed >= s.end {
            if last && skill!=Some(LIFT_SHOT) {
                self.finish(r, false,modifier)?;
            } else {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    controlling,
                );
            }
        }
        Ok(())
    }
}

impl Gunner {
    /// 677546 从发射动作和角色技能安装相同的攻击、声音及命中效果。创建完成后不再借用角色当前动作。
    pub(super) fn install_shot(
        &self,
        object: &mut crate::passive_object::PassiveObject,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        mode: usize,
        skill: Option<i32>,
        last: bool,
    ) -> Result<()> {
        let jump = mode == 2;
        let now = r.resources.now_ms;
        // 677546..677552、677A6A..677AC7。普通弹只在地面普攻索引 1 时追加末发效果。
        if let Some(attack) = &mut object.attack {
            SetCurrentAttackDirection(attack, if mode == 0 { 1 } else { 2 });
            if skill==Some(HEAD_SHOT) {
                // 677567…67768C 叠加普通弹倍率、贯穿和暴击，不覆盖已有固定伤害。
                let skill = GetSkill(&r.skills, HEAD_SHOT).context("missing head shot skill")?;
                attack.stuck = -1000.;
                let mut percent = GetAttackBonusRate(skill, 0, Some(modifier));
                if self.turning
                    && let Some(turn) = GetSkill(&r.skills, TURNING_SHOOT).filter(|s| s.level > 0)
                {
                    percent =
                        percent.wrapping_mul(GetLevelData(turn, 0, turn.level, Some(modifier)))
                            / 100;
                }
                SetCurrentAttackBonusRate(attack, GetCurrentAttackBonusRate(attack).wrapping_add(percent - 100));
                attack.critical_hit +=
                    GetLevelData(skill, 2, skill.level, Some(modifier)) as f32 * 0.1;
                object.add_piercing_power(GetLevelData(skill, 3, skill.level, Some(modifier)));
            } else if skill == Some(9) {
                super::at_ranger_dance::install_bullet(attack, r, modifier, self.female)?;
            } else if skill==Some(6) {
                super::punisher::install_bullet(attack,r,modifier)?;
            } else if skill==Some(LIFT_SHOT) {
                // 677794..677898、677A8E。技能弹覆盖四项，跳过普通末发加成。
                let skill = GetSkill(&r.skills, LIFT_SHOT).context("missing shot skill")?;
                SetCurrentAttackeDamageAct(attack, 2);
                SetCurrentAttacknUpForce(
                    attack,
                    GetLevelData(skill, 0, skill.level, Some(modifier)),
                );
                SetCurrentAttacknBackForce(
                    attack,
                    GetLevelData(skill, 1, skill.level, Some(modifier)),
                );
                super::super::basic::set_skill_damage(
                    attack,
                    GetAttackBonusRate(skill, 2, Some(modifier)),
                    GetPower(skill, 3, Some(modifier)),
                )?;
                if self.triple_clutch {
                    super::common::apply_triple_clutch(&r.skills, modifier, attack, 1);
                }
            } else if !jump && last {
                SetCurrentAttackBonusRate(attack, GetCurrentAttackBonusRate(attack).wrapping_add(200));
                SetCurrentAttackeDamageAct(attack, 2);
            }
        }
        if !self.female {
            if skill == Some(64) { self.desperado.install(object, r, modifier)?; }
            super::ranger_awakening::install_sudden_death(object, r, modifier, skill, last && !jump, self.ammo.kind, &self.sudden_death)?;
        }
        // 67790B…677A15 先安装技能倍率，677C81 再叠加硬直弹，不能覆盖已生效的附加。
        if let Some(id @ (15|72))=skill {
            super::ranger_rapid::install(self, object,r,modifier,id)?;
        }
        // 677AD0..677B03 在所属角色的附加对象之前，对每颗本地或接收的枪弹安装装备能力。
        if let Some(attack) = &mut object.attack {
            crate::character::equipment_attack::install_equipment_attacks(attack, &r.resources.equipment_attacks);
        }
        // 677B18 取发射者的附加对象，独立于 677C81 的弹药技能。
        r.resources.install_weapon_attack_change(object.attack.as_mut(), now);
        self.ammo.install(object,r,skill,mode,modifier)?;
        if !self.female {
            self.ammo.advanced(object, r, modifier, skill, mode)?;
        }
        // 679915 → 678F30 在本次枪械贯穿上叠加穿甲与左轮精通，之后换装不重算。
        object.add_piercing_power(ranger::revolver_column(self.ammo.kind,r,modifier,22,1));
        // 67994F → 676170…6761BC 最后用实际射击技能覆盖 +530。两种范围弹与两种定向接触共用。
        if matches!(skill, Some(6 | 9 | 64 | 72)) {
            object.piercing_power = Some(1000);
        }
        if skill==Some(LIFT_SHOT) && self.ammo.kind != GunnerWeapon::HandCannon {
            // 678CF9…678D90 手炮跳过浮空弹附层。手弩的水平修正 -15，下射再修正 -8。
            let offset = if self.ammo.kind == GunnerWeapon::Bowgun {
                [-15, if mode == 1 {-8} else {0}]
            } else {[0;2]};
            object
                .attached
                .push(crate::passive_object::AttachedAnimation {
                    offset,
                    scale: 1.,
                    ground: false,
                    path: self.lift_bullet.path.into(),
                    clock: self.lift_bullet.start(now)?,
                    layer: 1,
                });
        }
        // 677CDC..677CF9 从 +33B4 复制到子弹的 +8A4。
        object.success_sound = Some(self.info.strings[if skill==Some(HEAD_SHOT) {6}else{5}].clone());
        object.gunner_headshot=(skill==Some(HEAD_SHOT)).then(||self.head_hits.clone());
        object.gunner_bullet = true;
        // 67921F…679313 只有前三种枪使用通用撞地、撞墙动画。弩箭由独立命中层接管。
        object.collision = matches!(self.ammo.kind,GunnerWeapon::Revolver|GunnerWeapon::AutomaticPistol|GunnerWeapon::Rifle)
            .then(||self.collision.clone());
        object.hit_effect = Some(if mode == 0 {
            "character/gunner/effect/animation/hiteffect/updefault.ani"
        } else {
            "character/gunner/effect/animation/hiteffect/downdefault.ani"
        });
        if object.desperado {
            object.success_sound = Some("SG_GUN_HIT".into());
            object.collision = None;
        }
        if let Some(id @ (15|72))=skill {
            super::ranger_rapid::attach(self,object,r,id)?;
        }

        Ok(())
    }
}
impl crate::passive_object::ObjectFactory for Gunner {
    /// 同时覆盖当前武器的地面、向下和跳跃发射模板。
    fn supports(&self, index: u16) -> bool {
        index==22238 || self.emitters.iter().any(|e| e.template(index).is_some())
    }
    /// 71BBD3 只有控制端主动抽样。远端从发射动作恢复类型，按 15 所带的实际轨迹生成一次。
    fn receive(
        &self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        p: dnf_protocol::peer::PassiveObjectPacket,
    ) -> Result<()> {
        ensure!(
            !IsMyControlObject(r) && r.network_identity == Some(p.owner),
            "invalid PTL owner"
        );
        // 远端动画时钟可先进入装填，15 的角度、模板和身份仍须按本次末发校验。
        let (Stage::Firing(shot) | Stage::Reload(shot)) = &self.current else {
            anyhow::bail!("no active firing state")
        };
        if p.index==22238 {
            ensure!(shot.skill==Some(launcher_cannon::ID),"unexpected CannonBall");
            return self.cannon.create(r,modifier,world,shot.mode,self.female,Some(p));
        }
        ensure!(shot.skill!=Some(launcher_cannon::ID),"unexpected ordinary bullet");
        let mode = shot.mode;
        let last = Self::last_shot(self.count, r, mode);
        // 708B02 的 1A 在发射前给出额外发数，15 不能靠换一个物件号无限追加弹体。
        let available = shot.extra || self.volley.includes(self.count);
        let received = shot.received.get();
        ensure!(
            received < 1 + u8::from(available)
                && !world
                    .instances
                    .iter()
                    .any(|o| o.peer_id == Some(p.identity)),
            "duplicate gunner bullet"
        );
        let object = self.emitters[mode].receive_emission(world, r.resources.now_ms, p)?;
        shot.received.set(received + 1);
        self.install_shot(object, r, modifier, mode, shot.skill, last)
    }
}

/// 原独立弹安装的十八组输入覆盖两性、三级原参数与既有倍率/贯穿/暴击，不归零初值。
#[cfg(test)]
#[test]
fn noirpera_apc_headshot_parameters()->Result<()> {
    use super::super::player::PlayerCharacter;
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let report:serde_json::Value=serde_json::from_slice(&std::fs::read(root.join("docs/pvf-script/evidence/gunner-shot.json"))?)?;
    for row in report["bullet_rotations"].as_array().unwrap() {
        let actual=crate::particle::screen_rotation([row["yaw"].as_i64().unwrap() as f32,row["pitch"].as_i64().unwrap() as f32]);
        assert!((actual-row["rotation"].as_f64().unwrap() as f32).abs()<0.000001,"{row:?}: {actual}");
    }
    for row in report["headshot_parameters"].as_array().unwrap() {
        let female=row["female"].as_bool().unwrap();let level=row["level"].as_u64().unwrap() as u8;
        let mut actor=PlayerCharacter::load_job(&pvf,if female {5}else{2},[300.,300.,0.],0,0,60,1)?;
        actor.install_skills(&pvf,&[[5,level]])?;
        let gun=Gunner::load(&pvf,if female {BasicJob::AtGunner}else{BasicJob::Gunner},GunnerWeapon::Revolver)?;
        actor.objects.create(Arc::new(crate::passive_object::ObjectDefinition::load(&pvf,22001)?),[350.,300.,100.],true,0)?;
        let object=&mut actor.objects.instances[0];
        let attack=object.attack.as_mut().context("missing bullet attack")?;
        attack.damage_bonus=row["initial_bonus"].as_i64().unwrap() as i32;
        attack.damage=row["initial_fixed"].as_f64().unwrap() as f32;
        attack.critical_hit=row["initial_critical"].as_f64().unwrap() as f32;
        object.piercing_power=Some(row["initial_piercing"].as_i64().unwrap() as i32);
        gun.install_shot(object,&mut actor.runtime,&mut actor.skill_environment.modifier,0,Some(HEAD_SHOT),true)?;
        let attack=object.attack.as_ref().unwrap();
        assert_eq!(attack.damage_bonus,row["damage_bonus"].as_i64().unwrap() as i32);
        assert_eq!(attack.damage,row["fixed"].as_f64().unwrap() as f32);
        assert_eq!(attack.critical_hit,row["critical"].as_f64().unwrap() as f32);
        assert_eq!(attack.stuck,row["stuck"].as_f64().unwrap() as f32);
        assert_eq!(object.piercing_power,Some(row["piercing"].as_i64().unwrap() as i32));
        assert_eq!(object.success_sound.as_deref(),Some("R_GUN_HEADHIT"));
        assert!(!object.attached.iter().any(|a|a.path.ends_with("/liftshot.ani")));
    }
    Ok(())
}

/// 逐项比对 6FD9E0、6FDA70 → 6FE330 输出。两种角色各五类枪、三种射法、两次发射及左右朝向。
#[test]
fn gunner_muzzle_positions() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(root.join("dnf-client/Script.pvf"), &dnf_pvf::KeyMaterial::default())?;
    let report: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/at-gunner-common.json"),
    )?)?;
    let mut count = 0;
    for actor in report["samples"].as_array().unwrap() {
        let job = if actor["job"] == 5 { BasicJob::AtGunner } else { BasicJob::Gunner };
        for (kind, modes) in actor["weapons"].as_array().unwrap().iter().enumerate() {
            let gun = Gunner::load(&pvf, job, GunnerWeapon::try_from(kind as i32).unwrap())?;
            for (mode, row) in modes.as_array().unwrap().iter().enumerate() {
                for (i, expected) in row["offsets"].as_array().unwrap().iter().enumerate() {
                    let offset = gun.offset(mode, i >= 2, true, i % 2 == 1);
                    assert_eq!(offset, serde_json::from_value::<[i32; 3]>(expected.clone())?,
                               "job={} kind={kind} mode={mode} i={i}", actor["job"]);
                    count += 1;
                }
            }
        }
    }
    assert_eq!(count, 120);
    Ok(())
}
