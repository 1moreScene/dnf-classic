//! 46C270 的目标集合及怪物状态。目标控制者负责原 0E 和 HP，其他端只回放。
use dnf_pvf::equipment::change_status as stat;
use crate::global::object::IsInCategory;
use super::*;
use crate::attack::AttackActiveStatus;
use crate::character::{
    active_status::{ActiveStatus, ActiveStatusSource, ActiveStatuses},
    attributes::AttributeValue,
};
use dnf_protocol::peer::ActiveStatusPacket;
use dnf_pvf::equipment::ChangeStatus;
use crate::character::equipment_effects::{AuraActor, EquipmentEffects};
use crate::jobs::common::{AreaChange, CommonSkills, ICON_SOUND, TimedIcon};

/// 578F40 为附加效果各自保存结束时间与 +52 可解除标志。
pub(super) struct TimedChange {
    pub(super) order: u64,
    source: Option<[u16;2]>,
    change: ChangeStatus,
    extra: Vec<ChangeStatus>,
    icon: Option<Box<TimedIcon>>,
    particle: Option<Box<(Arc<crate::particle_scene::GraphicSource>,Option<crate::particle::Emitter>)>>,
    appendage_kind: Option<i32>,
    pub(super) reduction: Option<i32>,
    /// 5DB910：好战性、视野、攻击概率倍率和属性在同一附加实例上生灭。
    pub(super) behavior: Option<(i32,i32,f32)>,
    end: i32,
    until_removed:bool,
    dispellable: bool,
}

impl TimedChange {
    /// 5B02F8 的时限 0 可由来源显式解除。普通定时效果仍在结束帧立即失效。
    fn active_at(&self,now:i32)->bool {self.until_removed || self.end.wrapping_sub(now)>0}
    /// 4F5920的一份CNChangeStatus可持有多项能力，共用期限、解除位和附加类别。
    fn values(&self)->impl Iterator<Item=&ChangeStatus> {std::iter::once(&self.change).chain(&self.extra)}
}

impl Battle {
    /// 5A6B18 的七项属性和 5A7390、5A7600 的同队弗利特。没有佩戴者时不扫描房间。
    pub fn equipped_monster_fields(&self,r:&crate::character::runtime::CharacterRuntime,owner:AuraActor,
        out:&mut Vec<([u16;2],ChangeStatus)>) {
        use crate::character::equipment_effects::object_in_range;
        let worn=&r.resources.worn_ids;
        let undead=worn[12]==14897;
        let movement=worn[17]==22110;
        let frequency=worn[18]==24119;
        if owner.excluded || !(undead||movement||frequency) {return;}
        for m in self.monsters.iter().filter(|m|m.hp>0 && m.active() && m.team()==owner.team) {
            let mut push=|kind,value|out.push((m.identity(),crate::global::status::CreateChangeStatus(
                kind,
                true,
                value,
            )));
            if undead && IsInCategory(&m.display().categories, 7) && object_in_range(owner.position,m.position(),500) {
                for kind in [
                    stat::STRENGTH,
                    stat::VITALITY,
                    stat::INTELLIGENCE,
                    stat::SPIRIT,
                    stat::ATTACK_SPEED,
                    stat::MOVE_SPEED,
                    stat::EXTRA_SPEED_RATE,
                ] {
                    push(kind, 10.);
                }
            }
            if m.info.monster_index==60030 && object_in_range(owner.position,m.position(),300) {
                if movement {push(stat::MOVE_SPEED,20.);}
                if frequency {push(stat::EXTRA_SPEED_RATE,20.);}
            }
        }
    }

    /// 4EA520 解出完整身份后才交给对应活动对象。定时效果在目标身上保存，离开半径也不消失。
    pub fn deliver_area_changes<'a>(&'a mut self, players:impl Iterator<Item=&'a mut PlayerCharacter>)->Result<()> {
        let mut updates = Vec::new();
        let apcs=self.apcs.iter_mut().filter(|a| !a.acknowledged && !a.unsummoning()).map(|a|&mut a.player);
        let mut characters=players.chain(apcs).collect::<Vec<_>>();
        // 调用时重查在场受体。仍要取走离场者身上的待发队列，避免轮换回场以后重放。
        let recipients: BTreeMap<_, _> = characters.iter().enumerate()
            .filter(|(_, p)| p.runtime.on_field())
            .filter_map(|(i, p)| Some((p.runtime.network_identity?, i)))
            .collect();
        for i in 0..characters.len() {
            while let Some(effect) = characters[i].runtime.common_skills.party_deliveries.pop_front() {
                if let Some(p) = recipients.get(&effect.target).map(|&i| &mut characters[i]) {
                    let now = p.runtime.resources.now_ms;
                    p.runtime.apply_party_effect(effect, now);
                }
            }
        }
        crate::jobs::priest::crusader::deliver(&mut characters)?;
        let seat = self.roster.members.iter().position(|a| *a == Some(self.roster.local)).map(|i| i as u8);
        super::summoner_support::deliver(&mut self.monsters,&mut characters,self.roster.local,seat,&mut self.summons.created)?;
        // 7086E0…708863 只允许本人的直属机器人执行指令。观察端等 05、15h，不重抽僚机散布。
        for i in 0..characters.len(){
            let targets=std::mem::take(&mut characters[i].runtime.common_skills.camouflage_targets);
            for (id,end) in targets{
                if let Some(p)=recipients.get(&id).map(|&i| &mut characters[i]).filter(|p| !p.runtime.hp.dead) {
                    p.runtime.common_skills.camouflage_until=Some(end);
                }
            }
            let r=&mut characters[i].runtime;
            if let Some(mut order)=r.common_skills.detonation.take(){
                let now=r.resources.now_ms;
                for &id in &order.list.targets{
                    let Some(m)=self.monsters.iter_mut().find(|m|m.identity()==id && m.source()==Some(order.list.identity)
                        && !m.acknowledged && m.hp>0) else{continue};
                    // 7CB4BE、7CF07E 和 7D1C03 的 4A8E70 查询机体。06 交接后施法者仍是直接来源。
                    let controls_robot=m.master()==Some(self.roster.local);
                    if m.rx78.is_some(){
                        m.command_ground_robot(order.point,order.speed,now,controls_robot)?;
                    }else if (60013..=60017).contains(&m.info.monster_index){
                        m.command_drop(order.point,order.speed,now,controls_robot)?;
                    }else if order.has_point() {
                        m.command_air_unit(order.point,&mut order.sparrows,now,||r.damage.random_value(),controls_robot)?;
                    }
                }
            }
        }
        // 6E2AD7 → 5CD2E0。所有目标增加攻击时的 STUCK，只有 IRDMonster 追加异常抗性变化。
        use crate::jobs::fighter::brawler::Taunt;
        for i in 0..characters.len() {
            let Some(effect)=characters[i].runtime.common_skills.taunt.take() else {continue};
            if effect.duration<=0 {continue;}
            for &id in &effect.targets {
                if let Some(m)=self.monsters.iter_mut().find(|m| m.identity()==id && m.active() && !m.acknowledged && m.hp>0) {
                    m.attach_stat_group(vec![effect.penalty.clone()],effect.duration,effect.start,true,Some((Taunt::CATEGORY,1)));
                    let slot = m.free_icon_slot();
                    let icon=TimedIcon::start(&characters[i].runtime.common_skills,Taunt::ICON,effect.start,m.hit_height(),slot)?;
                    let parent=m.changes.last_mut().context("missing CNProvocationed")?;
                    parent.icon=Some(Box::new(icon));
                    let order=parent.order;
                    m.provoke_until(&effect,order)?;
                    // 5CD597 将抗性附加交给 +7C，5CD251 父对象退出时同步销毁。子效果可先到期。
                    if effect.resistance_duration>0 {
                        m.attach_stat(&effect.resistance,effect.resistance_duration.min(effect.duration),effect.start,true);
                        m.changes.last_mut().context("missing resistance")?.order=order;
                    }
                    m.native.sounds.push(ICON_SOUND);
                } else if let Some(p)=recipients.get(&id).map(|&i| &mut characters[i]).filter(|p| !p.runtime.hp.dead) {
                    effect.apply_character(&mut p.runtime, &mut p.objects)?;
                }
            }
        }
        // 7397B0 按这次收到的目标表解除附加，目标可以是怪物、APC 或决斗对手。
        for i in 0..characters.len() {
            let Some(dispel)=characters[i].runtime.common_skills.dispel.take() else {continue};
            let now=characters[i].runtime.resources.now_ms;
            let mut count=0;
            for &id in &dispel.targets {
                if let Some(m)=self.monsters.iter_mut().find(|m|m.identity()==id && m.active() && !m.acknowledged && m.hp>0) {
                    m.attach_stat_group(dispel.slow.clone(),dispel.duration,now,false,None);
                    for _ in 0..dispel.limit {
                        if !m.remove_one_dispellable(){break}
                        count+=1;
                    }
                } else if let Some(p)=recipients.get(&id).map(|&i| &mut characters[i]).filter(|p| !p.runtime.hp.dead) {
                    let r=&mut p.runtime;
                    dispel.slow_character(r, now);
                    for _ in 0..dispel.limit {
                        if !r.common_skills.remove_one_dispellable(&mut r.resources.enchantments){break}
                        count+=1;
                    }
                    p.flush_dispel()?;
                }
            }
            dispel.finish(&mut characters[i].runtime,count);
        }
        for caster in &mut characters {
            let common=&mut caster.runtime.common_skills;
            for change in std::mem::take(&mut common.area_changes) {
                if let Some(m)=self.monsters.iter_mut().find(|m|m.identity()==change.target && m.active() && !m.acknowledged) {
                    m.apply_area_change(common, change)?;
                } else {
                    updates.push(change);
                }
            }
        }
        for change in updates {
            if let Some(receiver)=recipients.get(&change.target).map(|&i| &mut characters[i]) {
                change.apply(&mut receiver.runtime)?;
            }
        }
        Ok(())
    }
    /// 保留目标身份供出血死亡回调核对，避免同名或同坐标单位串用。
    pub fn bleeding_enemies(&self)->impl Iterator<Item=([u16;2],[i32;3])> + '_{
        self.monsters.iter().filter(|m|m.hostile && m.active() && !m.acknowledged && m.hp>0 &&
            m.statuses.as_ref().is_some_and(|s|s.has(ActiveStatus::Bleeding))).map(|m|{
                let mut pos=m.position();
                pos[2]+=m.hit_height()/2;
                (m.identity(),pos)
            })
    }

    /// 范围被动只遍历在场的活动对象，角色由调用方补入，双方共用异常状态槽。
    pub fn affected_positions(&self, kind: ActiveStatus) -> impl Iterator<Item = [i32; 3]> + '_ {
        self.monsters.iter().filter(move |m| m.active() && !m.acknowledged && m.hp > 0
            && m.statuses.as_ref().is_some_and(|s| s.has(kind))).map(Monster::position)
            .chain(self.apcs.iter().filter(move |a| !a.acknowledged && !a.unsummoning()
                && !a.player.runtime.hp.dead && a.player.runtime.resources.statuses.has(kind))
                .map(|a| a.player.runtime.position()))
    }

    /// 5783A8 对 IRDActiveObject 做动态转换。只取实际战斗实例，忽略召唤阵和已回收的对象。
    pub fn append_aura_actors(&self, actors: &mut Vec<AuraActor>) {
        actors.extend(self.monsters.iter().filter(|m| m.active() && !m.acknowledged).map(|m| AuraActor {
            identity: m.identity(), team: m.team(), position: m.position(), excluded: m.hp <= 0,
        }));
        actors.extend(self.apcs.iter().filter(|a| !a.acknowledged && !a.unsummoning()).map(|a| AuraActor {
            identity: a.identity(), team: a.team, position: a.player.runtime.position(),
            excluded: a.player.runtime.hp.dead,
        }));
    }

    /// 与牵引交付使用同一批在场的角色及 APC。空闲时不建立怪物、脚点和分类快照。
    pub fn needs_pull_targets<'a>(&'a self, players: impl Iterator<Item = &'a PlayerCharacter>) -> bool {
        !self.creature_pulls.is_empty() || players
            .chain(self.apcs.iter().filter(|a| !a.acknowledged && !a.unsummoning()).map(|a| &a.player))
            .any(|p| p.runtime.on_field() && p.needs_pull_targets())
    }

    /// 5AC550 按房间活动角色集合安装牵引。保留怪物自主动作，不执行抓取用的受控状态和转向。
    pub fn advance_pull_fields<'a>(&'a mut self, now: i32, actors: &[AuraActor],
        players: impl Iterator<Item=&'a mut PlayerCharacter>, map: &CNRDMap,
        objects: &[crate::world::PassiveObjectCollision]) {
        use crate::character::pull::{PullActor, translate};
        let mut participants: Vec<_> = players
            .chain(
                self.apcs
                    .iter_mut()
                    .filter(|a| !a.acknowledged && !a.unsummoning())
                    .map(|a| &mut a.player),
            )
            .filter(|p| p.runtime.on_field())
            .collect();
        let indexes: BTreeMap<_, _> = self
            .monsters
            .iter()
            .enumerate()
            .map(|(i, m)| (m.identity(), i))
            .collect();
        let targets: Vec<_> = actors
            .iter()
            .map(|&point| {
                let mob = indexes.get(&point.identity).map(|&i| &self.monsters[i]);
                PullActor {
                    point,
                    kind: mob.map_or(
                        crate::combat::target_kind::TargetKind::Normal,
                        Monster::target_kind,
                    ),
                    fixture: mob
                        .is_some_and(|m| crate::global::object::IsFixture(&m.display().categories)),
                }
            })
            .collect();
        let mut pulls = Vec::new();
        self.creature_pulls.advance(now,&targets,&mut pulls);
        for src in &mut participants { src.collect_pulls(now, &targets, &mut pulls); }
        for (id, shift) in pulls {
            if let Some(&i) = indexes.get(&id) {
                let mob = &mut self.monsters[i];
                let foot = mob.footprint();
                let next = translate(map, foot, mob.data.floating_height, shift, objects, &mob.passage);
                for (axis, &p) in next[..2].iter().enumerate() {
                    if p != foot.position[axis] { mob.position[axis] = p as f32; }
                }
            } else if let Some(actor) = participants.iter_mut().find(|p| p.runtime.network_identity == Some(id)) {
                let r = &mut actor.runtime;
                let foot = r.collision_footprint();
                let next = translate(map, foot, r.floating_height, shift, objects, &Default::default());
                for (axis, &p) in next[..2].iter().enumerate() {
                    if p != foot.position[axis] { r.physics.axes[axis].position = p as f32; }
                }
            }
        }
    }

    /// 578320 只为实际参与推进的来源请求活动对象。角色即使刚死亡也要清理先前的受体。
    pub fn needs_aura_targets<'a>(&'a self, players: impl Iterator<Item = &'a PlayerCharacter>) -> bool {
        self.has_monster_auras()
            || players.filter(|p| p.runtime.on_field()).any(PlayerCharacter::has_auras)
            || self.apcs.iter().any(|a| {
                !a.acknowledged && !a.unsummoning() && !a.player.runtime.hp.dead && a.player.has_auras()
            })
    }

    /// 怪物附加同样需要 578320 成员表，不能依赖房间内是否有角色正在使用光环。
    pub fn has_monster_auras(&self) -> bool {
        self.monsters.iter().any(|m| !m.acknowledged && m.hp > 0
            && (m.robotics.is_some() || m.native_appendages.is_some() || m.contract_support.is_some() || m.fighting_spirit.is_some() || m.has_bishop_aura() || m.kane_aura.is_some() || m.hakudo_dog() || m.has_leader_aura() || m.has_beast_aura()))
    }

    /// 复用范围成员表的最终选择，避免客户端再按施法距离或队伍猜测受益者。
    pub fn aura_status_changes(&self, actor: Option<[u16; 2]>, now: i32) -> impl Iterator<Item = (&ChangeStatus, i32)> {
        self.aura_changes.status_changes(actor, now)
    }

    /// 先扫描角色和 APC 各自拥有的范围物件，再按实际在场成员收集变化。
    pub fn object_aura_changes<'a>(&mut self, now:i32, actors:&[AuraActor],
        players:impl Iterator<Item=&'a mut PlayerCharacter>) -> Vec<([u16;2], ChangeStatus)> {
        let mut result = Vec::new();
        let skills = &mut self.aura_changes;
        skills.begin(actors);
        let mut collected_types=false;
        let mut participants=players.filter(|p| p.runtime.on_field()).map(|p|(p,0)).collect::<Vec<_>>();
        // 6A2800 限 211h 的 1、2、3，6AA850 对无模板号的 APC 仍按 6、7、8 分档。
        if participants.iter().any(|(p,_)| p.needs_field_target_kinds())
            || self.apcs.iter().any(|a| !a.acknowledged && !a.unsummoning() && !a.player.runtime.hp.dead && a.player.needs_field_target_kinds()) {
            skills.monster_types.extend(self.monsters.iter().filter(|m|m.active()&&!m.acknowledged)
                .map(|m|(m.identity(),(Some(m.info.monster_index.into()),m.info.monster_type))));
            skills.monster_types.extend(self.apcs.iter().filter(|a|!a.acknowledged&&!a.unsummoning())
                .map(|a|(a.identity(),(None,a.info.monster_type))));
        }
        let apcs = self.apcs.iter_mut().filter(|a|!a.acknowledged && !a.unsummoning() && !a.player.runtime.hp.dead)
            .map(|a| (&mut a.player, a.team));
        participants.extend(apcs);
        for (player, _) in &participants {
            if let Some(id) = player.runtime.network_identity {
                skills.character(id, &player.runtime);
            }
        }
        // 先取同帧机械改良来源，角色物件与召唤怪物分别选择生效来源。
        let robotics=participants.iter().filter_map(|(p,team)|{
            let bonus=p.robotics(now)?;
            let team=actors.iter().find(|a|Some(a.identity)==p.runtime.network_identity).map_or(*team,|a|a.team);
            Some((team,bonus,p.gunner_actions.ordnance.as_ref()?.mechanic.power.clone(),p.runtime.network_identity))
        }).collect::<Vec<_>>();
        // 6A4500 的候选表先取快照，再通知同队的每个场地对象。
        let mut nodes=participants.iter().filter(|(p,_)|p.priest_actions.exorcist.is_some()).flat_map(|(p,team)| {
            let team=actors.iter().find(|a|Some(a.identity)==p.runtime.network_identity).map_or(*team,|a|a.team);
            p.objects.baekho_nodes(team)
        }).collect::<Vec<_>>();
        crate::passive_object::exorcist_field::Node::order(&mut nodes);
        for (player, team) in participants.iter_mut() {
            let team=*team;
            let player=&mut **player;
            if !collected_types && player.needs_aura_target_kinds() {
                skills.targets.extend(self.monsters.iter().filter(|m|m.active() && !m.acknowledged)
                    .map(|m|(m.identity(),(m.target_kind(),IsInCategory(&m.display().categories, 18)))));
                collected_types=true;
            }
            let owner = actors.iter().find(|a| Some(a.identity) == player.runtime.network_identity);
            skills.source(&player.runtime, player.skill_environment.modifier.mode);
            if let Some(&point) = owner {
                player.advance_skill_auras(now, point, actors, skills);
                player.advance_summon_aura(now,point,self.monsters.iter().filter(|m|m.active() && !m.acknowledged)
                    .map(|m|AuraActor {identity:m.identity(),team:m.team(),position:m.position(),excluded:m.hp<=0}),skills);
            }
            let team = owner.map_or(team, |a| a.team);
            if player.priest_actions.exorcist.is_some(){player.objects.connect_baekho(team,&nodes);}
            player.apply_object_robotics(team, robotics.iter().map(|(team, values, ..)| (*team, *values)));
            let world = &mut player.objects;
            if let Some(id)=player.runtime.network_identity {
                world.rune_changes(id, &mut player.runtime.hp.value, || player.runtime.attributes.integer("[hp max]").ok(), &mut result);
            }
            world.scan_object_auras(now, team, actors, skills);
            world.collect_target_changes(actors, &mut result, skills);
            for field in world.driver_auras() {
                for &id in &field.members {
                    skills.register(id, &field.aura.change, None);
                    result.push((id, field.aura.change.clone()));
                }
            }
        }
        for monster in &mut self.monsters {
            if !robotics.is_empty() && monster.active() && !monster.acknowledged && monster.hp>0
                && crate::jobs::gunner::mechanic::is_robot(i32::from(monster.info.monster_index))
                // 578195、5D41D0 同来源保留。5D4430 比较第一项，相等不挤掉原施法者。
                && let Some((_,values @ [hp,strength,intelligence,speed],power,source))=robotics.iter()
                    .rev().filter(|(team,..)|*team==monster.team()).max_by_key(|(_,v,_,source)| {
                        (v[0],monster.robotics.as_ref().is_some_and(|r|r.source==*source))
                    }) {
                monster.set_robotics(*source,*values,power,now);
                // 729040 的移动以千分比计，最大生命以百分比计，力量和智力为加算。
                for (kind,value) in [(stat::HP_MAX,hp),(stat::STRENGTH,strength),(stat::INTELLIGENCE,intelligence),(stat::MOVE_SPEED,speed)] {
                    result.push((monster.identity(),crate::global::status::CreateChangeStatus(
                        kind,
                        kind==stat::HP_MAX,
                        *value as f32,
                    )));
                }
            } else {monster.robotics=None;}
            monster.advance_native_appendages(now, actors, &mut result);
            monster.collect_leader_aura(now, actors, &mut result);
            monster.collect_beast_aura(&mut result);
            if !monster.objects.instances.is_empty() {
                let maximum=monster.max_hp();
                monster.objects.rune_changes(monster.identity(), &mut monster.hp, || Some(maximum), &mut result);
            }
        }
        mechanic_awakening::collect(&mut self.monsters,actors,skills,now);
        skills.append_to(&mut result);
        let templates = participants.iter().find_map(|(p,_)|p.priest_actions.crusader_awakening.as_ref()?.templates.clone());
        for (player,_) in participants {
            player.sync_awakening_auras(skills, now, templates.as_ref());
            let active=player.runtime.network_identity.is_some_and(|id|skills.has_installed(id,0x31));
            player.runtime.sync_baekho(active,now);
        }
        self.collect_kane_auras(now, actors, &mut result);
        self.collect_contract_auras(now,actors,&mut result);
        result
    }

    /// 5B1820 按来源去重。与定时效果分开撤销，卸下最后一件光环装备也要清除旧值。
    pub fn sync_equipment_auras<'a>(&mut self, sources: impl Iterator<Item = &'a EquipmentEffects> + Clone,
        fields:&[([u16;2], ChangeStatus)]) -> Result<()> {
        if fields.is_empty() {
            self.aura_changes.clear_installed();
        }
        // 房间只建一次目标到属性的索引，避免每个怪物重复扫描所有阵的结果。
        let mut by_target = BTreeMap::<_, Vec<_>>::new();
        for (id, value) in fields {
            by_target.entry(*id).or_default().push(value);
        }
        let changes = |id| {
            let mut values = Vec::new();
            for source in sources.clone() {
                source.append_changes(id, &mut values);
            }
            if let Some(entries) = by_target.get(&id) {
                values.extend(entries.iter().copied().cloned());
            }
            values
        };
        for m in &mut self.monsters {
            let values = changes(m.identity());
            let added=m.robotics.as_mut().and_then(|v|std::mem::take(&mut v.added).then_some(v.value[0]));
            if values != m.aura_changes || added.is_some() {
                m.aura_changes = values;
                // DD671C +8 的 5D43FB 只截断超出上限的生命。+4 的 5D44CA 读取撤旧后的上限，
                // 5D45B7…5D4612 只补本次机械改良的增量，不把其他光环变更当成治疗或伤害。
                if m.hp>0 && let Some(hp)=added
                    && let Some(i)=m.aura_changes.iter().position(|v|v.kind==stat::HP_MAX && v.percent && v.value==hp as f32) {
                    m.aura_changes[i].value=0.;
                    let before=m.max_hp();
                    m.aura_changes[i].value=hp as f32;
                    m.hp=m.hp.min(before).saturating_add(m.max_hp()-before);
                }
                let cap=m.max_hp();
                m.hp = m.hp.min(cap);
                m.mp.value = m.mp.value.min(m.max_mp());
            }
        }
        for a in &mut self.apcs {
            a.sync_equipment_auras(changes(a.identity()))?;
        }
        Ok(())
    }

    /// 46C7BB..46CD75 按房间顺序检查异队活动对象。正半径不含边界，距离相等保留先到者。
    pub fn equipment_targets(
        &self,
        origin: [i32; 3],
        team: u16,
        kind: &str,
        radius: i32,
    ) -> Vec<([u16; 2], [i32; 3])> {
        let mut result = Vec::new();
        let mut best = None;
        for m in &self.monsters {
            if !m.active() || m.team() == team || m.hp <= 0 || m.acknowledged {
                continue;
            }
            let pos = m.position();
            let distance = crate::global::motion::GetDistanceObject(origin, pos, false);
            if distance >= radius && (radius > 0 || kind != "all enemy") {
                continue;
            }
            match kind {
                "all enemy" => {}
                "enemy near" | "enemy far" => {
                    if best.is_some_and(|prev| {
                        if kind == "enemy near" {
                            prev <= distance
                        } else {
                            prev >= distance
                        }
                    }) {
                        continue;
                    }
                    result.clear();
                    best = Some(distance);
                }
                // 46C993/46C9A0 和 46CAAB/46CAB8 都对已选对象取两次 +240，稳定读数不替换。
                "enemy hp min" | "enemy hp max" if result.is_empty() => {}
                _ => continue,
            }
            result.push((m.identity(), pos));
        }
        result
    }
    /// 943F99 普通异常核对受体控制权，攻击者控制的精英异常另核对来源和原表参数。
    pub fn receive_monster_status(
        &mut self,
        pvf: &Archive,
        sender: u16,
        p: &ActiveStatusPacket,
        source: ActiveStatusSource,
        now: i32,
    ) -> Result<bool> {
        if sender == self.local_actor() || p.source != source.identity || p.parent != source.parent {
            return Ok(false);
        }
        let Some(target) = self.monsters.iter().position(|m|m.identity() == p.target) else {
            return Ok(false);
        };
        let m = &self.monsters[target];
        if !m.active() || m.hp <= 0 || m.acknowledged { return Ok(false); }
        let kind = ActiveStatus::from_id(p.status.into())?;
        if m.master() != Some(sender) {
            // 50812C 是攻击者代为请求的 +428。复用受体已加载的表，只比较包内参数。
            let Some(index) = self.monsters.iter().position(|a| a.owns_status(sender, p)) else {
                return Ok(false);
            };
            let Ok([attacker, victim]) = self.monsters.get_disjoint_mut([index, target]) else {
                return Ok(false);
            };
            let level = victim.info.monster_level;
            let expected = attacker.champion_slot(kind, victim.statuses_mut(pvf)?, MONSTER, level.into());
            if *p != attacker.status_source().packet(p.target, &expected) {return Ok(false);}
        }
        let m = &mut self.monsters[target];
        let slot = AttackActiveStatus {
            status: p.status.into(),
            level: p.level.into(),
            duration: p.duration.into(),
            parameters: p.parameters.iter().copied().map(i32::from).collect(),
            ..Default::default()
        };
        if kind == ActiveStatus::Sleep && slot.level > 0 && m.data.down.is_none() {
            return Ok(false);
        }
        m.statuses_mut(pvf)?.set_monster(kind, &slot, source, now)
    }
}
impl Monster {
    /// CNChangeElementTolerance独立类别进入5AD820；普通CNChangeStatus和其它元素变化不能被退出回调删除。
    pub(super) fn change_element_tolerance(&mut self,change:Option<ChangeStatus>,sound:Option<&'static str>) {
        if let Some(change)=change {self.act_attributes.get_or_insert_with(Default::default).append_element_tolerance(change);}
        else if let Some(attributes)=&mut self.act_attributes {attributes.remove_element_tolerance();}
        if let Some(sound)=sound {self.native.sounds.push(sound);}
    }

    /// 4AE1F0 在类别零属性先做 f32 乘法；装备和附加随后向该倍率相加。
    pub(super) fn multiply_native_attribute(&mut self,kind:i32,factor:f32) {
        *self.native_multipliers.entry(kind).or_insert(1.) *= factor;
    }

    /// 404540 直接写入基础倍率，零值仍不能覆盖随后独立安装的装备增量。
    pub(super) fn set_native_attribute_multiplier(&mut self,kind:i32,value:f32) {
        if value==1. {self.native_multipliers.remove(&kind);}else{self.native_multipliers.insert(kind,value);}
    }
    /// 627B38 命中时直接施加，62792B 存活期间复查，离场时按藤蔓身份解除。
    pub fn apply_vine(&mut self, binding: crate::passive_object::VineBinding, template: &ActiveStatuses, now: i32) -> Result<()> {
        if binding.target == self.identity() && self.hp > 0 && !self.acknowledged {
            let states = self.monster_statuses(template);
            binding.apply_monster(states, now)?;
        }
        Ok(())
    }
    /// 46D068 查询 FECC90 的人型护甲分类。
    pub fn human_armor(&self) -> bool {
        self.data.armor_rates[0]
    }
    /// 7EF430 在状态 17 跳过 4C4000。首次在拘束中接收异常时也要经过同一虚接口门。
    pub(super) fn monster_statuses(&mut self, template: &ActiveStatuses) -> &mut ActiveStatuses {
        let blocked = self.blocks_status_install() || self.status_immune();
        let states = self.statuses.get_or_insert_with(|| Box::new(template.empty_like()));
        // 523F70、52447F 查询房间模式。怪物可能先通过 0E 分配槽，随后才由本机接管受击。
        states.mode = template.mode;
        states.reject_install = blocked;
        states
    }

    /// 与角色共用完整的状态表；未附加异常的实例不额外分配十八个槽。
    fn statuses_mut(&mut self, pvf: &Archive) -> Result<&mut ActiveStatuses> {
        if self.statuses.is_none() {
            self.statuses = Some(Box::new(ActiveStatuses::load(pvf)?));
        }
        let blocked = self.blocks_status_install() || self.status_immune();
        let states=self.statuses.as_deref_mut().unwrap();
        states.reject_install=blocked;
        Ok(states)
    }
    /// 46D0F2 交给目标 +428，在目标控制端按等级差校正一次，其他成员消费校正后的参数。
    pub fn equipment_status(
        &mut self,
        pvf: &Archive,
        local: u16,
        mut slot: AttackActiveStatus,
        source: ActiveStatusSource,
        now: i32,
        mode: i32,
    ) -> Result<Option<ActiveStatusPacket>> {
        if self.master() != Some(local) || !self.active() || self.hp <= 0 || self.acknowledged {
            return Ok(None);
        }
        let target = self.identity();
        let level = i32::from(self.info.monster_level);
        let kind = ActiveStatus::from_id(slot.status)?;
        if kind == ActiveStatus::Sleep && slot.level > 0 && self.data.down.is_none() {
            return Ok(None);
        }
        let states = self.statuses_mut(pvf)?;
        states.mode = mode;
        source.adjust_request(kind, &mut slot);
        if slot.level > 0 && slot.duration > 0 {
            kind.adjust(
                &states.table,
                states.level_delta(slot.level, source, level),
                &mut slot,
            );
        }
        if !states.set_monster(kind, &slot, source, now)? {
            return Ok(None);
        }
        Ok(Some(source.packet(target, &slot)))
    }
    /// 目标条件查询所有未过期的槽。
    pub(super) fn status_kinds(&self) -> Vec<ActiveStatus> {
        self.statuses
            .iter()
            .flat_map(|s| s.active())
            .map(|(kind, _)| kind)
            .collect()
    }
    /// 5B0470 只改写实例，不改变共享的 MOB 模板。
    pub fn equipment_stat(&mut self, change: &ChangeStatus, duration: i32, now: i32) {
        // 46D815 的第三个挂接参数为零，装备本身的减防不可驱散。
        self.attach_stat(change, duration, now, false);
    }
    /// 5790D0 按附加的实际占位寻找最低空位，中间的图标可以先于上层释放。
    fn free_icon_slot(&self) -> i32 {
        TimedIcon::free_slot(self.changes.iter().filter_map(|v| v.icon.as_deref()))
    }

    /// 578F40 对应 FD63D8 分类上限为一的附加状态。替换同类，保留其他技能和装备。
    fn apply_area_change(&mut self,source:&CommonSkills,effect:AreaChange)->Result<()> {
        if self.hp<=0 || effect.duration<=0 {return Ok(())}
        self.changes.retain(|v|v.appendage_kind!=Some(effect.kind));
        if let Some(reduction)=effect.reduction {
            self.attach_stat_group(vec![effect.change],effect.duration,effect.start,true,Some((effect.kind,1)));
            self.changes.last_mut().context("missing damage appendage")?.reduction=Some(reduction);
            return Ok(());
        }
        let slot = self.free_icon_slot();
        let icon=TimedIcon::new(source,&effect,self.hit_height(),slot)?;
        self.attach_stat(&effect.change,effect.duration,effect.start,true);
        let state=self.changes.last_mut().context("missing area appendage")?;
        state.icon=Some(Box::new(icon));
        state.appendage_kind=Some(effect.kind);
        self.native.sounds.push(ICON_SOUND);
        self.native.sounds.push(effect.sound);
        Ok(())
    }
    /// 怪物头顶只列出当前帧仍可见的图标和光效。
    pub fn buff_visuals(&self)->impl Iterator<Item=&crate::jobs::common::Visual> {
        self.changes.iter().filter_map(|c|c.icon.as_ref()).flat_map(|i|&i.visuals)
    }
    /// 57909B 保留来源传入的标志，不从属性符号或正负推断。
    pub fn attach_stat(
        &mut self,
        change: &ChangeStatus,
        duration: i32,
        now: i32,
        dispellable: bool,
    ) {
        self.attach_stat_group(vec![change.clone()],duration,now,dispellable,None);
    }
    /// 68C830的四次+98写入同一CNChangeStatus，不能拆成四份可独立解除的附加。
    pub(crate) fn attach_stat_group(&mut self,mut changes:Vec<ChangeStatus>,duration:i32,now:i32,dispellable:bool,category:Option<(i32,usize)>) {
        if duration>0 {self.install_stat_group(&mut changes,duration,now,dispellable,category);}
    }

    /// 4770B0 的零时限属性与受体同生灭，复用 5B02F8 的显式卸下标志。
    pub(super) fn attach_lifetime_stat(&mut self, change: ChangeStatus) {
        self.install_stat_group(&mut vec![change], 0, self.created, false, None);
    }

    /// 7F48B2、7F4E32 仅移除直接来源为自己的 CNChangeStatus，外来的光环和增益保留。
    pub(super) fn replace_self_change(&mut self,mut changes:Vec<ChangeStatus>,duration:i32,now:i32) {
        let source=self.identity();
        if let Some(i)=self.changes.iter().position(|v|v.source==Some(source)){self.changes.remove(i);}
        let n=self.changes.len();
        self.install_stat_group(&mut changes,duration,now,true,None);
        if let Some(v)=self.changes.get_mut(n){v.source=Some(source);}
    }

    /// 477160 为一组多项能力保留同一个顺序与时限，主动撤下和计时结束各自独立。
    fn install_stat_group(&mut self,changes:&mut Vec<ChangeStatus>,duration:i32,now:i32,dispellable:bool,category:Option<(i32,usize)>) {
        changes.retain(|c|c.kind!=stat::INVALID);
        if self.hp > 0 && !changes.is_empty() {
            if let Some((kind,limit))=category {
                let mut same=self.changes.iter().filter(|v|v.appendage_kind==Some(kind));
                if limit!=0 && let Some(first)=same.next() && same.count()+1>=limit {
                    // 57902C 淘汰最早的一份，5CD251 要求同时注销它持有的抗性子附加。
                    let order=first.order;
                    self.changes.retain(|v|v.order!=order);
                }
            }
            let change=changes.remove(0);
            self.changes.push(TimedChange {
                order: crate::character::appendage_order(),
                source: None,
                change,
                extra: std::mem::take(changes),
                icon: None,
                particle:None,
                appendage_kind: category.map(|(kind,_)|kind),
                behavior:None, reduction:None,
                end: now.wrapping_add(duration),
                until_removed:duration==0,
                dispellable,
            });
        }
    }
    /// 5B1820 先检查整组长度，再依序比较编号、百分号和单精度数值。
    pub(super) fn has_source_change(&self,source:[u16;2],changes:&[ChangeStatus],now:i32)->bool {
        self.changes.iter().any(|v| v.source==Some(source) && v.active_at(now) && v.values().eq(changes))
    }
    /// 8634B5、8635D7 以实际来源区分多位施放者。同源且内容相同就保留原期限，否则撤下旧组。
    pub(super) fn attach_source_change(&mut self,source:[u16;2],changes:&[ChangeStatus],duration:i32,now:i32) {
        if self.hp<=0 || duration<=0 || changes.is_empty() || self.has_source_change(source,changes,now) {return}
        self.changes.retain(|v|v.source!=Some(source));
        let prior=self.changes.len();
        self.attach_stat_group(changes.to_vec(),duration,now,true,None);
        if let Some(v)=self.changes.get_mut(prior){v.source=Some(source);}
    }
    /// 578FAE..579059 只统计仍有效的同类附加对象。达到上限时按挂接顺序撤下第一份。
    pub(super) fn critical_change(&mut self, source: &mut PlayerCharacter, now: i32) {
        if self.hp <= 0 {
            return;
        }
        let Some(effect) = source.critical_change().filter(|v| v.duration > 0) else {
            return;
        };
        self.changes.retain(|v| v.active_at(now));
        if effect.limit > 0 {
            let mut indices = self.changes.iter().enumerate()
                .filter(|(_, v)| v.appendage_kind == Some(effect.kind));
            if let Some((first, _)) = indices.next()
                && indices.count() + 1 >= effect.limit as usize
            {
                self.changes.remove(first);
            }
        }
        self.changes.push(TimedChange {
            order: crate::character::appendage_order(),
            source: None,
            change: effect.change,
            extra: Vec::new(),
            icon: None,
            particle:None,
            appendage_kind: Some(effect.kind),
            behavior:None, reduction:None,
            end: now.wrapping_add(effect.duration),
            until_removed:false,
            dispellable: effect.dispellable,
        });
    }

    /// 7369E8 → 578F40 按类别 11 的静态上限叠加，每次命中独立计时。
    pub(super) fn attach_whip(&mut self, effect:crate::jobs::mage::melee::WhipEffect,now:i32) {
        if self.hp<=0 || effect.duration<=0 {return;}
        self.attach_stat_group(effect.changes,effect.duration,now,true,Some((11,effect.limit)));
        let state=self.changes.last_mut().unwrap();
        state.behavior=Some((effect.warlike,effect.sight,effect.chance));
        state.particle=Some(Box::new((effect.power,None)));
    }

    /// 5DB96C、5DB993、5DBA34 只改变活动实例，零视野不被开启，攻击几率逐层相乘。
    pub(super) fn behavior_bonus(&self)->(i32,i32,f32) {
        self.changes.iter().filter_map(|c|c.behavior).fold((0,0,1.),|(a,b,c),(x,y,z)|(a+x,b+y,c*z))
    }

    /// 5DB98D 原非零视野才加附加值。
    pub(super) fn current_sight(&self)->Option<i32> {
        self.sight.map(|s| if s==0 {s} else {s.wrapping_add(self.behavior_bonus().1)})
    }

    /// 5AD4F0 的物理、魔法攻击加成共享附加对象，5AD580 的发射器随附加一起卸下。
    pub(super) fn attach_attack_power(&mut self,value:i32,duration:i32,now:i32,graphic:Arc<crate::particle_scene::GraphicSource>) {
        if self.hp<=0 || duration<=0 {return}
        let changes=[stat::PHYSICAL_ATTACK_BONUS,stat::MAGICAL_ATTACK_BONUS].map(|kind|crate::global::status::CreateChangeStatus(
            kind,
            true,
            value as f32,
        ));
        self.attach_stat_group(changes.into(),duration,now,true,None);
        self.changes.last_mut().unwrap().particle=Some(Box::new((graphic,None)));
    }

    /// 5AD658 使用受益者当前坐标，发射高度为脚底上方 50。
    pub(super) fn advance_attack_power(&mut self,scene:&mut crate::particle_scene::ParticleScene,now:i32)->Result<()> {
        let [x,y,z]=self.position();
        if self.act_attributes.as_ref().is_some_and(|v|!v.elemental_weak.is_empty()) {
            let height=self.hit_height();
            self.act_attributes.as_mut().unwrap().elemental_weak.emit(scene,[x,y,z],height,now)?;
        }
        let height=self.changes.iter().any(|s|s.behavior.is_some()).then(||self.hit_height()/2);
        for state in &mut self.changes {
            if let Some((graphic,clock))=state.particle.as_deref_mut() {
                let emitter=clock.get_or_insert_with(||scene.emitter(now));
                let offset=if state.behavior.is_some(){height.unwrap()}else{50};
                scene.emit_following(graphic,emitter,[x,y,z+offset],now,None)?;
            }
        }
        Ok(())
    }

    /// 827DB0 同一标志参与选招和解除。
    pub(super) fn has_dispellable(&self)->bool {!self.enchantments.is_empty() || self.changes.iter().any(|e|e.dispellable)}
    /// 7FD610 遇到第一个可解除的附加就停止。
    pub(super) fn remove_one_dispellable(&mut self)->bool {
        let change = self.changes.iter().position(|c| c.dispellable);
        if let Some(order) = self.enchantments.first().and_then(|e| e.dispel_order)
            && change.is_none_or(|i| order < self.changes[i].order)
        {
            self.enchantments.remove(0);
        } else if let Some(i) = change {
            // 同一附加持有的子效果只计一次解除。
            let order=self.changes[i].order;
            self.changes.retain(|v|v.order!=order);
        } else {
            return false;
        }
        true
    }

    /// 45FBB0 仅结束 +74 返回真的附加效果，不清空异常状态槽。
    pub fn disenchant(&mut self) {
        // 83C7A3、83A504 经 578F40 将附魔标为可驱散。已安装的 ATK 副本保留。
        self.enchantments.clear();
        self.changes.retain(|c| !c.dispellable);
    }
    /// 只有原附加仍在且未到期时继续维持其强制目标。
    pub(super) fn has_timed_change(&self,order:u64,now:i32)->bool{
        self.changes.iter().any(|c|c.order==order && c.active_at(now))
    }
    /// 5B0470 的 33 号固定变化使用浮点命中惩罚，保留小数直到攻击方判定。
    pub(super) fn attack_stuck_penalty(&self) -> f32 {
        self.changes.iter().flat_map(TimedChange::values).chain(&self.aura_changes)
            .filter(|c| c.kind == stat::STUCK && !c.percent).map(|c| c.value).sum()
    }

    /// 不含附加能力的实例沿用模板属性，避免每次攻击复制整份资料。
    pub(super) fn has_attribute_changes(&self) -> bool {
        self.golem.as_ref().is_some_and(|g|g.focus.is_some() || self.native_ai_mode.mode==9) || !self.native_multipliers.is_empty() || !self.aura_changes.is_empty() || !self.changes.is_empty() || self.act_attributes.is_some()
    }

    /// 5B0470 按能力编号合并装备、范围和当前实例的 ACT 附加，保留公共取整顺序。
    pub(super) fn equipment_value(&self, kind: i32, base: i32) -> i32 {
        // 867831 给 +230 临时加 +3074；86761B 在退出六时撤回。
        let movement_bonus = if kind == stat::MOVE_SPEED { self.native_ai_mode.movement_bonus + self.thief_chase_bonus()
            + if matches!(self.state,State::Jump(_)){self.warrior_jump().map_or(0.,|j|j.1)}else{0.}
        } else { 0. };
        let recovery_bonus=if kind==stat::HIT_RECOVERY {self.reaction.runtime.brawler.recovery_bonus()} else {0.};
        if movement_bonus == 0. && recovery_bonus==0. && !self.has_attribute_changes() {
            return base;
        }
        let mut value = AttributeValue {
            base,
            multiplier: self.native_multipliers.get(&kind).copied().unwrap_or(1.),
        };
        let scaled_hp = kind == stat::HP_MAX
            && (self.data.apc_hp_rate.is_some() || self.data.registered_hp.is_some());
        if scaled_hp {
            value.base = self.data.hp_attribute.base;
            value.multiplier *= self.data.hp_attribute.multiplier;
        }
        // 5BB34C 将模式增量加到 +230，和装备共用 4C94B0 的最终取整。
        value.multiplier += movement_bonus;
        value.multiplier += recovery_bonus;
        // 826BB0 同时调整两项攻击与移动倍率，倍率存在于 native_multipliers。
        if matches!(kind, stat::STRENGTH | stat::INTELLIGENCE) {
            value.add_base(self.spirit_bonus(lower_spirit::Class::Wisp));
        }
        // 804840、8047F0 对 +40 分别调用 46F410、46F2F0。5B1668 第三号分支为物防。
        if kind==stat::VITALITY && self.golem.is_some() && self.native_ai_mode.mode==9
            && !matches!(self.info.monster_index,75|76|78) {value.multiplier-=0.2;}
        // 806929…806B8A 以四项百分比安装到同一属性变化，重复通知替换旧值。
        if let Some(rate)=self.platany_change(kind) {value.multiplier+=rate as f32 * 0.01;}
        for c in self.changes.iter().flat_map(TimedChange::values).chain(&self.aura_changes)
            .chain(self.act_attributes.iter().flat_map(|v| v.changes()))
            .chain(self.act_attributes.iter().flat_map(|v|v.element_tolerances())) {
            // 5B0A80 的三十四号写 +258/+260；三十号仅写独立的 +358，不能混入恢复。
            if c.kind != kind
                && !(c.kind == stat::ALL_ELEMENT_RESISTANCE
                    && (stat::FIRE_RESISTANCE..=stat::LIGHT_RESISTANCE).contains(&kind))
            {
                continue;
            }
            if matches!(kind, stat::PHYSICAL_ATTACK_BONUS | stat::MAGICAL_ATTACK_BONUS) {
                if c.percent { value.add_base(crate::numeric::truncate_i32(f64::from(c.value))); }
            } else if c.percent || (stat::ATTACK_SPEED..=stat::CAST_SPEED).contains(&kind) {
                let unit = if c.percent { 0.01_f32 } else { 0.001_f32 };
                // 5B0A9E/5B0AAE 先把单项乘积写为 f32，再交给 46F2F0 相加。
                let added = (f64::from(c.value) * f64::from(unit)) as f32;
                value.multiplier += added;
            } else {
                value.add_base(crate::numeric::truncate_i32(f64::from(c.value)));
            }
        }
        if (stat::FIRE_RESISTANCE..=stat::LIGHT_RESISTANCE).contains(&kind)
            && let Some(appendages) = &self.act_attributes
        {
            appendages
                .elemental_weak
                .apply((kind - stat::FIRE_RESISTANCE) as usize, &mut value);
        }
        if scaled_hp { self.data.summon_hp(value) } else { value.integer() }
    }

    /// 全异常抗性影响具备抗性字段的槽，不修改固定免疫标志。
    pub(super) fn resistance(&self, kind: ActiveStatus) -> i32 {
        let base = self.data.resistances[kind as usize];
        if kind.resistance_tag().is_some() {
            self.equipment_value(stat::ALL_ACTIVE_STATUS_RESISTANCE, base)
        } else {
            base
        }
    }
    /// 525F40 装备、异常与动作分别从同一原值取值，解除时无需从已截断的结果反推。
    pub(super) fn modified(&self, tag: &str, base: i32) -> i32 {
        let base = match tag {
            "[physical attack]" => self.equipment_value(stat::STRENGTH, base),
            "[magical attack]" => self.equipment_value(stat::INTELLIGENCE, base),
            "[magical defense]" => self.equipment_value(stat::SPIRIT, base),
            "[physical defense]" => self.equipment_value(stat::VITALITY, base),
            "[attack speed]" => self.equipment_value(stat::ATTACK_SPEED, base),
            "[move speed]" => self.equipment_value(stat::MOVE_SPEED, base),
            // 5B0932…5B097D 的第 27 项写入 +150/+1D8，4BD0F4 在每次命中重新读取。
            "[stuck resistance]" => self.equipment_value(stat::STUCK_RESISTANCE, base),
            _ => base,
        };
        let v = AttributeValue {
            base,
            ..Default::default()
        };
        self.statuses
            .as_ref()
            .map_or(base, |s| s.modifiers(MONSTER).apply(tag, v).integer())
    }
    /// 属性增减先按当前实例组合，伤害计算再扣除攻击者强化。
    pub(super) fn defense_values(&self) -> DefenderDamageProperties {
        let mut values = self.data.defender.clone();
        if self.info.monster_index == 50080 { self.hidden_a_defense(&mut values); }
        values.vitality = self.modified("[physical defense]", values.vitality as i32) as f32;
        values.spirit = self.modified("[magical defense]", values.spirit as i32) as f32;
        // 8332C0、833E80 修改 +40 和 +60 的倍率，不写回共享模板。
        let scale=if self.praying(){10.0}else if self.native.berserk{0.7}else if self.chilling(){2.0}else{1.0};
        values.vitality*=scale;
        values.spirit*=scale;
        values.elemental_resistance[0] =
            self.modified("[fire resistance]", values.elemental_resistance[0]);
        values.defense[0] = self.equipment_value(stat::PHYSICAL_DEFENSE, values.defense[0]);
        values.defense[1] = self.equipment_value(stat::MAGICAL_DEFENSE, values.defense[1]);
        for (i, v) in values.elemental_resistance.iter_mut().enumerate() {
            *v = self.equipment_value(stat::FIRE_RESISTANCE + i as i32, *v);
        }
        values
    }
    /// 526018..52640D 的四维修正由怪物本体和投掷物共用。
    pub(super) fn attack_values(&self) -> AttackerDamageProperties {
        let mut values = self.data.attacker.clone();
        if self.statuses.is_some() || self.has_attribute_changes() {
            values.strength = self.modified("[physical attack]", values.strength as i32) as f32;
            values.intelligence =
                self.modified("[magical attack]", values.intelligence as i32) as f32;
            for (v, kind) in values
                .weapon_attack
                .iter_mut()
                .zip([stat::PHYSICAL_ATTACK, stat::MAGICAL_ATTACK])
            {
                *v += (self.equipment_value(kind, *v as i32) as f32) - (*v as i32 as f32);
            }
            for (v, kind) in values
                .attack_bonus_percent
                .iter_mut()
                .zip([stat::PHYSICAL_ATTACK_BONUS, stat::MAGICAL_ATTACK_BONUS])
            {
                *v += self.equipment_value(kind, 0) as f32;
            }
        }
        if self.native.berserk {values.strength*=1.3;}
        values
    }
    /// 逐实例更新持续时间，只有控制端可写生命和生成死亡归属。
    pub(super) fn advance_equipment(&mut self, now: i32, controller: bool) -> Result<()> {
        if let Some(attributes) = &mut self.act_attributes {
            attributes.expire_modifiers(now);
            let hp = attributes.advance_hell_of_heal(now, self.hp);
            if self.hp <= 0 || !attributes.checks_healing() && !attributes.pulling() && attributes.changes().next().is_none()
                && attributes.element_tolerances().next().is_none() && attributes.elemental_weak.is_empty() {
                self.act_attributes = None;
            }
            if controller && hp != self.hp {
                self.hp = self.requested_hp(hp.clamp(0, self.max_hp()), now)?;
                if self.hp == 0 { self.switch(State::Down, now)?; }
            }
        }
        self.changes.retain(|row| row.active_at(now));
        if self.changes.iter().any(|c|c.icon.is_some()) {
            let height=self.hit_height();
            for i in 0..self.changes.len() {
                let state = &mut self.changes[i];
                if let Some(icon) = &mut state.icon && icon.advance(now, state.end)? {
                    let slot = self.free_icon_slot();
                    self.changes[i].icon.as_mut().unwrap().begin_fade(now, height, slot)?;
                }
            }
        }
        self.advance_resources(now, controller)?;
        if let Some(states) = &mut self.statuses
            && !states.retain_hit_visuals(self.hp > 0)
        {
            self.statuses = None;
        }
        if self.hp <= 0 {
            self.changes.clear();
            return Ok(());
        }
        if self.statuses.is_none() {
            return Ok(());
        }
        let fire = self.defense_values().elemental_resistance[0];
        let poison = self.resistance(ActiveStatus::Poison);
        let burn = self.resistance(ActiveStatus::Burn);
        let states = self.statuses.as_mut().unwrap();
        states.expire_emp(now);
        states.wait_for_action(ActiveStatus::Sleep, self.state == State::Damage, now);
        states.wait_for_action(ActiveStatus::Stun, self.state == State::Held, now);
        let tick = states.advance_slots(
            now,
            self.walking_velocity != [0.; 2],
            controller,
            fire,
            poison,
            burn,
        );
        if controller && tick.removed.contains(&ActiveStatus::Sleep) {
            self.end_sleep(now)?;
        }
        if controller && tick.damage > 0 {
            self.hp = self.requested_hp(self.hp.saturating_sub(tick.damage), now)?;
            if self.hp == 0 {
                let owner = tick.owner.filter(|id| id[0] == 0x111).map(|id| id[1]);
                self.record_lethal_hit(owner);
                self.switch(State::Down, now)?;
            }
        }
        Ok(())
    }
}

impl Battle {
    /// 5AEE75 → 5AEF57 只投递累计差额。角色和怪物各自按控制权结算，沿用 HP 和死亡同步。
    pub fn advance_damage_auras<'a>(&mut self,now:i32,actors:&[AuraActor],
        players:impl Iterator<Item=&'a mut PlayerCharacter>)->Result<()> {
        let mut players=players.filter(|p| p.runtime.on_field()).collect::<Vec<_>>();
        if !players.iter().any(|p|p.has_damage_aura()) && !self.apcs.iter().any(|a|
            !a.acknowledged && !a.unsummoning() && a.player.has_damage_aura()) {
            return Ok(());
        }
        players.extend(self.apcs.iter_mut().filter(|a|!a.acknowledged && !a.unsummoning()).map(|a|&mut a.player));
        use crate::passive_object::visibility::BodySize;
        let mut sizes = std::collections::BTreeMap::new();
        for p in &players {
            let r=&p.runtime;
            if r.scene_allows_hit() && r.hit_enabled && r.damage_box_active() && !r.hp.dead && let Some(id)=r.network_identity {
                sizes.insert(id, BodySize {
                    height: r.height,
                    idle_half_width: r.idle_half_width,
                });
            }
        }
        for m in &self.monsters {
            if m.active() && !m.acknowledged && m.hp>0 {
                sizes.insert(m.identity(), BodySize {
                    height: m.hit_height(),
                    idle_half_width: m.idle_half_width(),
                });
            }
        }
        let mut changes=Vec::new();
        for i in 0..players.len() {
            let p=&mut players[i];
            if !p.has_damage_aura() {continue;}
            let Some(owner)=p.runtime.network_identity else{continue;};
            p.damage_aura(now,self.rules.magical_intelligence_divisor,actors,&sizes,&mut changes)?;
            for (target,row) in changes.drain(..) {
                if let Some(p)=players.iter_mut().find(|p|p.runtime.network_identity==Some(target)) {
                    p.runtime.damage.delayed.push(row);
                } else if let Some(m)=self.monsters.iter_mut().find(|m|m.identity()==target) {
                    m.sync.delayed.push((row,Some(owner[1])));
                    m.awake=true;
                }
            }
        }
        Ok(())
    }
}
