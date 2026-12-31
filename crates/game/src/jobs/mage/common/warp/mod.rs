//! 73FC70→734690 与74485B的替身草人：两次公共费用、逐点落点、保护事件及原生诱饵。
use crate::jobs::constants::mage as skill_id;
use crate::character::movement_control::RateSource;
use crate::global::motion::{
    GetOppositeDirection, GetUniformVelocity, IsMovablePosCollisionObject, SetZVelocity,
};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::global::status::IsValidActiveStatus;
use crate::{character::{StateRequestQueue,active_status::ActiveStatus,action_entry::{ActionEntryEnvironment,ActionEntryRequest,ActionMotion},
    actions::CommonActionControl,movement::MovementDirection,player_skill_environment::PlayerSkillEnvironment,runtime::{CharacterRuntime,DefenseEvent},
    skill_control::{PlayerSkillControl,PlayerSkillInput},skill_use::SkillUseOptions,state::{CharacterState,GravityMode,PauseKind}},
    jobs::basic,passive_object::{EffectClip,ObjectDefinition,ObjectSpawn,ObjectWorld,StationaryCreation},skill::SkillModifierChain,
    world::{CNRDMap,PassiveObjectCollision}};
use anyhow::{Context,Result,ensure};
use dnf_protocol::peer::{StationaryObjectPacket,passive_network};
use dnf_pvf::Archive;
use std::sync::Arc;

pub(in crate::jobs::mage) const DECOY: u16 = 23001;

/// 7347F8逐整数位置检查；纵轴与PTL共用原0102A120的百分之二十九投影比例。
pub(super) fn destination(
    from: [i32; 2],
    directions: [MovementDirection; 2],
    facing: MovementDirection,
    distance: i32,
    mut can_move: impl FnMut([i32; 2]) -> bool,
) -> [i32; 2] {
    let mut directions = directions;
    if directions == [MovementDirection::Stopped; 2] {
        directions[0] = GetOppositeDirection(facing);
    }
    let dx = match directions[0] {
        MovementDirection::Left => -distance,
        MovementDirection::Right => distance,
        _ => 0,
    };
    let vertical = distance.wrapping_mul(crate::particle::SCALE[1]) / 100;
    let dy = match directions[1] {
        MovementDirection::Up => -vertical,
        MovementDirection::Down => vertical,
        _ => 0,
    };
    let end = [from[0].wrapping_add(dx), from[1].wrapping_add(dy)];
    let count = if directions[0] == MovementDirection::Stopped {
        crate::global::math::Abs(dy)
    } else {
        crate::global::math::Abs(dx)
    };
    let mut last = from;
    for step in 0..=count {
        let point =
            std::array::from_fn(|i| GetUniformVelocity(from[i] as f32, end[i] as f32, step, count));
        if !can_move(point) {
            break;
        }
        last = point;
    }
    last
}

struct Resources {cloud:EffectClip,decoy:Arc<ObjectDefinition>}
#[derive(Default)]
pub(in crate::jobs) struct Warp {checked:Option<u64>,automatic:bool,resources:Option<Resources>,target:Option<[i32;2]>,expected:Option<(i32,bool)>,duration:Option<i32>}
impl Warp {
    /// 状态 21 留下的等待标记和落点只对应原场景的 15h 创建，不能在新房间重用。
    pub(in crate::jobs) fn leave_room(&mut self) {
        self.checked=None;
        self.automatic=false;
        self.target = None;
        self.expected = None;
        self.duration = None;
    }
    /// 原常量只由技能三装入，独立云与Decoy各自走公共对象/图形生命周期。
    pub fn load(&mut self,a:&Archive,r:&CharacterRuntime)->Result<()> {
        if GetSkillLevel(&r.skills, skill_id::WARP_ON_DAMAGE) > 0 {
            self.resources=Some(Resources{cloud:EffectClip::load(a,"character/mage/effect/animation/warpcloud.ani")?,decoy:ObjectDefinition::load(a,u32::from(DECOY))?.into()});
        }Ok(())
    }
    /// 73FBDD的四种异常门在匹配前更新原允许位；实际角色脚印和场景物件共用地图检查。
    pub fn prepare_input(
        &mut self,
        r: &mut CharacterRuntime,
        map: Option<&CNRDMap>,
        objects: &[PassiveObjectCollision],
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        let allowed = matches!(
            GetState(&r.action),
            CharacterState::Damage | CharacterState::Knockback
        ) && !r.hp.dead
            && ![
                ActiveStatus::Sleep,
                ActiveStatus::Hold,
                ActiveStatus::Freeze,
                ActiveStatus::Stun,
            ]
            .into_iter()
            .any(|s| IsValidActiveStatus(r, s));
        // 5A1D70 在受击状态入口抽取一次。734690 仍检查技能、费用和有效落点。
        if self.checked != Some(r.resources.equipment_state_entries) {
            self.checked = Some(r.resources.equipment_state_entries);
            self.automatic = allowed
                && IsMyControlObject(r)
                && r.has_weapon_effect(33636)
                && r.damage.random_value() % 100 < 3;
        }
        let distance=GetSkill(&r.skills, skill_id::WARP_ON_DAMAGE).filter(|s|s.level>0).map(|s|GetIntData(s, 1,Some(modifier)));
        self.target=distance.filter(|_|allowed).map(|distance| {
            let from=r.position();let foot=r.collision_footprint();
            destination([from[0],from[1]],r.resources.input_directions,GetDirection(&r.resources),distance,|[x,y]|
                map.is_none_or(|map|IsMovablePosCollisionObject(map, &crate::world::CollisionFootprint{position:[x,y,0],..foot},r.floating_height,objects)))
        });
        if let Some(s)=r.skills.skills.get_mut(&skill_id::WARP_ON_DAMAGE) {s.setCommandEnable(allowed,&mut r.checker)?;}
        Ok(())
    }
    /// 原外层与734690各调用一次+78C；两次真实4EE9E0在19本机队列回放前完成，第二次失败保留首次费用。
    pub fn process(&mut self,c:&CommonActionControl,input:&mut PlayerSkillControl<'_,PlayerSkillEnvironment>,queue:&mut StateRequestQueue)->Result<bool> {
        let Some([x,y])=self.target else{return Ok(false)};
        if !c.controlling || c.pause_kind==PauseKind::Full {return Ok(false)}
        let auto=std::mem::take(&mut self.automatic);
        if !auto && input.match_skill(skill_id::WARP_ON_DAMAGE)?.is_none() {return Ok(false)}
        let options=SkillUseOptions{show_alerts:!auto,consume_mp:true,consume_items:true};
        if (!auto && !input.use_skill(skill_id::WARP_ON_DAMAGE,options)?) || !input.use_skill(skill_id::WARP_ON_DAMAGE,options)? {return Ok(false)}
        let s=GetSkill(input.skills, skill_id::WARP_ON_DAMAGE).context("missing WarpOnDamage skill")?;
        let modifier=&mut input.environment.modifier;
        let args=vec![3,x,y,GetIntData(s, 0,Some(modifier)),GetLevelData(s, 0,s.level,Some(modifier)),s.level];
        Ok(AddSetStatePacketActiveObject(queue, CharacterState::for_job(super::MageState::WarpOnDamage),args,3,true))
    }
    /// 74485B先在旧位置创建云和Decoy，再落到地面，保护500ms与状态时长分别由原参数控制。
    pub fn enter(&mut self,r:&mut CharacterRuntime,entry:ActionEntryRequest,modifier:&mut SkillModifierChain,world:&mut ObjectWorld)->Result<bool> {
        if entry.state.job::<super::MageState>()!=Some(super::MageState::WarpOnDamage) {return Ok(false)}
        let [3,x,y,protection,duration,level]=entry.arguments.as_slice() else{anyhow::bail!("invalid WarpOnDamage arguments")};
        ensure!(*protection>=0 && *duration>=0 && *level>0,"invalid WarpOnDamage times");
        let resources=self.resources.as_ref().context("WarpOnDamage not loaded")?;
        let now=r.resources.now_ms;let position=r.position();let right=GetDirection(&r.resources)==MovementDirection::Right;
        world.effects.push(resources.cloud.CreateDrawOnlyObject(now,[position[0],position[1]+1,position[2]],right)?);
        let allowed=world.permits_creation(r.network_identity.map(crate::action::Key::Character),resources.decoy.index);
        self.expected=(!IsMyControlObject(r) && allowed).then_some((*level,right));
        if IsMyControlObject(r) && allowed {
            self.spawn(r,modifier,world,*level,[position[0],position[1],position[2]+50],right,None)?;
        }
        r.physics.axes[0].position = *x as f32;
        r.physics.axes[1].position = *y as f32;
        r.physics.axes[2].position = 0.;
        r.action.SetZAccel(
            GravityMode::WeightAdjusted,
            0,
            &mut r.physics,
            &mut r.resources,
        )?;
        SetZVelocity(&mut r.physics, 0.)?;
        world.effects.push(
            resources
                .cloud
                .AddDrawOnlyAniFromParent(now, r.position(), [0; 3], right)?,
        );
        r.start_defense_event(DefenseEvent::DisableDamageBox, *protection)?;
        r.character
            .begin_common_entry(GetState(&r.action), &mut r.resources);
        r.action.begin_common_entry(&mut r.resources);
        let body = r
            .resources
            .motions
            .body_motion(ActionMotion::Waiting, 0)
            .context("Warp waiting motion missing")?;
        r.resources.motions.setCurrentAnimation(Some(body))?;
        r.resources.install_attack_info(None)?;
        crate::character::action_entry::CommonActionState::zero_axes(
            &mut r.movement,
            &mut r.physics,
        )?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Fixed as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::finish_motion(r, entry.clone())?;
        r.resources.play("PHASE_SHIFT");
        r.resources.play("WZ_PHASE_SHIFT");
        self.duration = Some(*duration);
        Ok(true)
    }
    /// 使用原静止15，构造等级是状态21保存的技能等级，不以角色等级代替。
    fn spawn(&self,r:&CharacterRuntime,modifier:&mut SkillModifierChain,world:&mut ObjectWorld,level:i32,position:[i32;3],right:bool,peer:Option<[u16;2]>)->Result<()> {
        let definition=self.resources.as_ref().context("missing Decoy definition")?.decoy.clone();
        let id=world.stationary_with_binding(ObjectSpawn{definition,level,master:r.network_identity.map(crate::action::Key::Character)},position,right,r.resources.now_ms,peer.map(|[n,id]|(n,Some(id))))?;
        let o=world.instances.iter_mut().find(|o|o.id==id).context("missing Decoy instance")?;o.install_mage_parameters(r,modifier,&[])?;
        if peer.is_none() && let Some(owner)=r.network_identity {o.stationary_creation=Some(Box::new(StationaryCreation::Empty(StationaryObjectPacket{identity:[u16::MAX;2],
            owner:Some(owner),index:DECOY,parameter:level,position:position.map(|v|v as i16),direction:right.into(),data:[]},[u16::MAX,0])));}
        Ok(())
    }
    /// 94500B只能核销本次状态入口保存的原构造等级与朝向，早包和重复UID不产生第二个诱饵。
    pub fn receive<const N:usize>(&mut self,r:&CharacterRuntime,modifier:&mut SkillModifierChain,world:&mut ObjectWorld,p:&StationaryObjectPacket<N>,seat:u8)->Result<bool> {
        let Some((level,right))=self.expected else{return Ok(false)};
        if IsMyControlObject(r) || N!=0 || p.index!=DECOY || p.owner.is_none() || p.owner!=r.network_identity || p.parameter!=level || p.direction!=right.into()
            || p.owner==Some(p.identity) || !world.permits_creation(p.owner.map(crate::action::Key::Character),u32::from(p.index))
            || p.identity[0]!=passive_network(seat) || p.identity[1]==u16::MAX || p.position[2]<50 || world.instances.iter().any(|o|o.network_identity()==Some(p.identity)) {return Ok(false)}
        self.spawn(r,modifier,world,level,p.position.map(i32::from),right,Some(p.identity))?;self.expected=None;Ok(true)
    }
    /// 73FCA1使用独立状态时钟，控制端到时请求站立，不等待静止主体ANI播放结束。
    pub fn advance(&mut self,r:&mut CharacterRuntime) {
        if GetState(&r.action).job::<super::MageState>()==Some(super::MageState::WarpOnDamage) && IsMyControlObject(r)
            && self.duration.is_some_and(|duration|r.resources.GetStateTimer()>=duration) {
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing,vec![],0,true);
        }
    }
}
