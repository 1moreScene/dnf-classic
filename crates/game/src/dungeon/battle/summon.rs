//! 4FAB70 直接召唤分支。地图行、席位域对象、直接来源和 +4C8 控制角色分别登记。
use crate::jobs::constants::{job, mage as skill_id};
use crate::jobs::mage::summoner::casillas_phase;
use crate::global::motion::{IsMovablePosCollisionObject, SetVelocity, SetZVelocityByHeight};
use crate::global::object::{IsBoss, IsMyControlObject, getJob};
mod room;
use super::*;
use crate::passive_object::PassiveObject;
use dnf_protocol::peer::MAP_OBJECT_NETWORK;
use crate::{
    character::movement::MovementAxisParameters,
    physics::{BASE_GRAVITY, MotionAxis, control::PhysicsControlState},
};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{ObjectMessage, SummonMonster, SummonPacket, passive_network},
};
use std::collections::BTreeSet;

/// 50E1B0 与 50E418 的 MOB 强制退场。与角色同号的拾取动作没有关系。
pub(super) const EXIT_STATE: u8 = 0x0d;

/// 同一房间的难度、能力表和 PVF 固定。来源仅通过继承值、技能等级和 APC 倍率影响模板。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct TemplateKey {
    index: u16,
    level: u8,
    inherited: i16,
    skill_level: u8,
    owner_rate_bits: Option<u32>,
    owner_hp_bits: Option<u32>,
    registered: Option<(i32, u16, bool)>,
    skill_parameters: Option<[i32; 17]>,
}

impl Template {
    /// 4BFEC6…4BFF24 和 4FC542…4FC5A0 共享同一个所属角色。升级重建时仍从原基值换算。
    pub(super) fn set_apc_summon_hp(&mut self, rate: Option<f32>) {
        self.apc_hp_rate = rate;
        self.hp = self.summon_hp(self.hp_attribute);
    }

    /// 4C42F0 以整数基值乘单精度系数后立即截断。7A6D60 最后才应用不死族等倍率。
    pub(super) fn summon_hp(&self, mut value: crate::character::attributes::AttributeValue) -> i32 {
        if let Some(rate) = self.apc_hp_rate {
            value.base = crate::numeric::truncate_i32(f64::from(value.base) * f64::from(rate));
        }
        if let Some(hp) = self.registered_hp {
            value.base = hp.apply(value.base);
        }
        value.integer()
    }
}

#[derive(Default)]
pub(super) struct Registry {
    /// 当前场景的本机收件出口，不跨房间传递。
    pub(super) local_contacts:Option<Vec<super::SubmittedContact>>,
    /// 500CC8 起跳须读取本房间已生效的重力，包含创建首帧。
    pub(super) map_adjustment: i32,
    pub(super) registered_lords: bool,
    /// 本房间已注销的幽灵仍可对应一次晚到的 15h，按原控制席、受体和朝向核销。
    pub(super) rune_releases: Vec<super::rune::Release>,
    templates: BTreeMap<TemplateKey, Arc<Template>>,
    pub(super) rx78: Option<Arc<rx78::Parameters>>,
    /// 同房间按两种静止模板共享 ANI、PTL、OBJ；技能等级、剩余时间、命中与发射器仍归各实例。
    pub(super) stationary_robots: [Option<Arc<rx78::Parameters>>;2],
    pub(super) lantern: Option<Arc<lantern_runner::Parameters>>,
    pub(super) growth_rates: Option<[f32; 4]>,
    pub(super) status_mirrors: Vec<(dnf_protocol::peer::ActiveStatusPacket,crate::character::active_status::ActiveStatusSource)>,
    pub(super) native_targets: Vec<(crate::action::Candidate,crate::passive_object::NativeTargetCommand)>,
    pub(super) native_reports: Vec<(dnf_protocol::peer::HpDamagePacket,[i32;3])>,
    pub(super) native_manual_monsters: Vec<dnf_protocol::peer::HitPacket>,
    pub(super) circles: Vec<MonsterCircle>,
    pub(super) power_down_notices: Vec<dnf_pvf::character::TextValue>,
    /// 按房间保存向 MAP 物件发送的行为，避免各怪物世界的本地编号冲突。
    pub(super) map_behaviors: Vec<([u16; 2], crate::action::Command)>,
    pub(super) last_sources: BTreeMap<[u16; 2], last_action::Source>,
    pub(super) delivered_actions: BTreeSet<[u16; 2]>,
    /// 同一物件的普通 ACT 可在不同位置和轮次发出多条 16h，只累计已成功创建的行。
    pub(super) active_deliveries: BTreeMap<[u16; 2], usize>,
    /// 同一末动作可重复创建同模板。保留实际网络号，物件移除后仍能拒绝重放。
    pub(super) last_children: BTreeMap<([u16; 2], u16), BTreeSet<[u16; 2]>>,
    pub(super) last_creations: Vec<PeerMessage>,
    /// 同一席控制接触双方时，+268 创建的 15 须排在触发它的 13 之后。
    pub(super) contact_creations: Vec<PeerMessage>,
    pub(super) last_messages: Vec<PeerMessage>,
    /// AFD705 发出物件 33h 后，AEDBE8 才经同一来源发送 34h。
    pub(super) passive_attacks: Vec<([u16; 2], dnf_protocol::peer::SummonCommandPacket)>,
    pub(super) created: Vec<PeerMessage>,
    pub(super) removed: Vec<PeerMessage>,
    pub(super) spirit_audio: Vec<FightingSpiritAudio>,
    /// 6D1632 的观察席仅在注销扫描找到的实例上接受橡皮擦控制者发来的 17h。
    pub(super) eraser_targets: BTreeSet<(u16, [u16; 2], u32)>,
    pub(super) retired: BTreeSet<[u16; 2]>,
    pending: BTreeMap<[u16; 2], u16>,
    pub(super) shots: BTreeSet<[u16; 2]>,
    /// 同一帧所有 APC 与怪物的有效投射物，仅为仍需跟踪的网络号建立索引。
    live_shots: std::collections::HashSet<[u16; 2]>,
    /// 单槽回放在首帧出界回收前记录实际创建的原生投射物。
    #[cfg(test)]
    pub(super) emitted: Vec<u32>,
    pub(super) impacts:BTreeMap<[u16;2],super::vehicle::Impact>,
}

pub(super) struct Summon {
    pub(super) attack:Option<summoner::ContractAttack>,
    pub(super) row: SummonMonster,
    pub(super) source: Option<[u16; 2]>,
    pub(super) inherited: i16,
    pub(super) born: i32,
    pub(super) launch: Option<[MotionAxis; 3]>,
    pub(super) exiting: bool,
}

/// 51E7F0 召唤和投掷在创建角色的同一对象空间取号，FFFF 保留为请求自动分配的哨兵。
pub(super) fn allocate(player: &mut PlayerCharacter, used: &BTreeSet<u16>) -> Result<u16> {
    let damage = &mut player.runtime.damage;
    let start = next_time_random(None, &mut damage.random.borrow_mut(), &mut damage.clock)
        % u32::from(u16::MAX);
    (0..u32::from(u16::MAX))
        .map(|n| ((start + n) % u32::from(u16::MAX)) as u16)
        .find(|id| {
            !used.contains(id)
                && !player.objects.summon_ids.contains(id)
                && !player.objects.reserved_summons.contains(id)
                && !player
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.local_identity()[1] == *id)
        })
        .context("summon id space exhausted")
}

impl Monster {
    /// 808825、7FE745 以同一模板构造独立实例。51F313 登记后等待房主分配控制席。
    pub(super) fn spawn_copy(&self, identity: [u16; 2], position: [i32; 3], team: u16, now: i32) -> Result<Self> {
        let mut info = self.info.clone();
        info.monster_unique_id = identity[1];
        info.monster_type = 0;
        let mut copy = Monster::spawn(self.data.clone(), info, position, team != 0 && self.hostile, now)?;
        copy.set_initial_team(team);
        copy.right = self.right;
        copy.summon = Some(Summon {
            attack:None,
            row: SummonMonster {
                index: self.info.monster_index,
                level: self.info.monster_level,
                identity,
                direction: self.right.into(),
                position: position.map(|v| v as i16),
                action: 0,
                data: vec![],
                parameters: None,
                factory_argument: 0,
                field_2d50: 0,
            },
            source: Some(self.identity()),
            inherited: 0,
            born: now,
            launch: None,
            exiting: false,
        });
        copy.set_master(None, now);
        Ok(copy)
    }

    /// 原 51CC50 以双标识查找。保留地图行既有受击历史键，席位域必须区分不同玩家。
    pub(super) fn hit_key(&self) -> u32 {
        let [domain, uid] = self.identity();
        if self.is_map_monster() {
            uid.into()
        } else {
            crate::global::network::GetObjectId([domain, uid])
        }
    }
    /// 只有地图生成记录能匹配频道 38、掉落和领主检查。客户端过门另查存活的异队对象。
    pub fn is_map_monster(&self) -> bool {
        self.summon.is_none()
    }
    /// 495579 写入队伍后仍登记控制者。7ADA13 的 +38 检查 AI 类型，队伍 0 至 11
    /// 的脚本怪物也参与更新。房间开门和频道击杀名单仍独立按地图阵营判断。
    pub(super) fn active(&self) -> bool {
        (self.hostile || self.summon.is_some() || nonblocking_monster(self.info.monster_index)
            || self.in_player_team() && self.data.action.is_some()) && !self.lord_copy()
    }
    /// 5013A0…501460 脚标取七字节召唤参数和当前控制角色；敌方伪装时不显示。
    pub fn summon_mark(&self,local_actor:u16,local_team:u16)->Option<i32> {
        self.summon.as_ref()?.row.parameters.as_ref()?;
        if !self.visible() {return None;}
        if self.team()!=local_team {return (!self.camouflaged()).then_some(0);}
        (self.master()==Some(local_actor)).then_some(1)
    }
    /// 43E3F0 从对象 +47C 取当前队伍，地图出生与 16h 召唤共用。
    pub fn team(&self) -> u16 {
        self.team
    }

    /// 7C4C67 → 7BFE30 的 CNMadThiefMale 在普通 AI 的 +60C 回调重新设置队伍。
    pub(super) fn prepare_normal_team(&mut self) {
        // 7E1240 在猎手首次普通 AI 调用通过 43E3E0 写入同一队伍。
        if matches!(self.info.monster_index,1069|1098) || self.hall().is_some() {
            self.pending_ai_team = Some((self.created, 101));
        }
    }

    /// 5018D5…501942 严格超过 333 毫秒才检查，受击等状态跳过这一轮并更新时钟。
    pub(super) fn advance_ai_team(&mut self, now: i32) {
        let Some((last, team)) = self.pending_ai_team else { return };
        if now.wrapping_sub(last) <= 333 || self.acknowledged || self.hp <= 0 {
            return;
        }
        if matches!(self.state_packet().state, 3 | 4 | 5 | 8 | 9) {
            self.pending_ai_team = Some((now, team));
            return;
        }
        // 8742B0 仅在模式零时设置队伍并重启 +3060，+3090 的出生时钟独立计时。
        if let Some(hall)=self.native.hall.as_mut() {
            if self.native_ai_mode.mode!=0 {return;}
            hall.begin_summoning(now);
        }
        // 87A0AF…87A0B1 写回后，后续相同赋值不改变关系。
        self.team = team;
        self.pending_ai_team = None;
    }

    /// +37C 返回直接来源，不能从控制席位反推。
    pub fn source(&self) -> Option<[u16; 2]> {
        self.summon.as_ref()?.source
    }
    /// 500AE0 保存有符号继承值，不能把它当作倒计时。
    pub fn inherited(&self) -> Option<i16> {
        self.summon.as_ref().map(|s| s.inherited)
    }

    /// 50E0CE 和 50E1B8 的主动退场由控制端执行。出招、受击期间保留原状态门。
    pub(super) fn check_lifetime(&mut self, now: i32) -> Result<()> {
        let Some(s) = &self.summon else { return Ok(()) };
        let Some(p) = s.row.parameters else {
            return Ok(());
        };
        let expired = p.lifetime != 0
            && now.wrapping_sub(s.born) >= p.lifetime
            && matches!(self.state_packet().state, 0..=3 | 9);
        if self.hp > 0 && (expired || (s.source.is_none() && p.on_source_lost == 2)) {
            self.exit_summon(now)?;
        }
        Ok(())
    }
    /// 50E0CE 到期与 7383AE、738494 消耗精灵共同进入状态十三，保留控制端状态通知。
    pub(super) fn exit_summon(&mut self,now:i32)->Result<()> {
        if let Some(s)=&mut self.summon && !s.exiting {
            s.exiting=true;
            s.launch=None;
            self.hp=0;
            self.switch(State::Down,now)?;
        }
        Ok(())
    }
}

impl Battle {
    /// 735171…7352E3 区分直接来源，状态五和十三不占上限，尚未交付的 48024 也占一个名额。
    pub fn refresh_summon_counts(
        &self,
        player: &mut PlayerCharacter,
        summons: &crate::character::equipment_effects::summon::Summons,
    ) {
        if getJob(&player.skill_environment) != job::MAGE {
            return;
        }
        let stage = player
            .runtime
            .network_identity
            .and_then(|id| self.casillas_stage(id));
        Self::count_summons(&self.monsters, stage, player, summons);
    }

    /// 735171 按本体计数。不能让同一控制席的多名召唤师共用精灵、上限或卡西利亚斯。
    fn count_summons(monsters: &[Monster], stage: Option<(bool, i32)>, player: &mut PlayerCharacter,
        summons: &crate::character::equipment_effects::summon::Summons) {
        let env=&mut player.skill_environment;
        env.summon_counts.clear();
        env.summoner.casillas=None;
        env.summoner.camera=None;
        env.summoner.spirits.clear();
        let Some(owner)=player.runtime.network_identity else{return};
        env.summoner.casillas=stage;
        for m in monsters {
            // 只读取 05 的状态来源，不为每个召唤者在每帧分配攻击、投掷或受击包的参数向量。
            if !m.acknowledged && m.source()==Some(owner)
                && !matches!(m.state,State::Down|State::Spirit(5|EXIT_STATE))
                && !m.summon.as_ref().is_some_and(|s|s.exiting) {
                *env.summon_counts.entry(i32::from(m.info.monster_index)).or_default()+=1;
                if m.info.monster_index == 60024
                    && matches!(env.summoner.casillas, Some((_, casillas_phase::AIM..=casillas_phase::SLASH)))
                {
                    env.summoner.camera=Some(m.position());
                }
                if matches!(m.info.monster_index,60006..=60009|60020..=60023) {
                    env.summoner.spirits.push((m.identity(),i32::from(m.info.monster_index)));
                }
            }
        }
        for s in &summons.0 {
            if !s.dead && s.network.is_none() && !s.circle.is_empty() && s.summoner()==owner && s.kind==dnf_pvf::summon::Kind::Monster {
                *env.summon_counts.entry(s.index as i32).or_default()+=1;
            }
        }
    }

    /// 施法前刷新同一份职业环境，法阵已建立但未出怪期间也占用技能数量。
    pub fn refresh_apc_summons(&mut self, summons: &crate::character::equipment_effects::summon::Summons) {
        for i in 0..self.apcs.len() {
            let a = &self.apcs[i];
            if getJob(&a.player.skill_environment) != job::MAGE || a.acknowledged || a.unsummoning() {
                continue;
            }
            let stage = self.casillas_stage(a.identity());
            Self::count_summons(&self.monsters, stage, &mut self.apcs[i].player, summons);
        }
    }

    /// 751E88 让角色控制端遍历本次地图内的所有 ATK，成功交付后再解除对应的下级或上级精灵。
    pub fn deliver_skill_circles<'a>(&mut self,pvf:&Archive,player:&mut PlayerCharacter,
        summons:&mut crate::character::equipment_effects::summon::Summons,seat:u8,team:u16,now:i32,
        objects:impl Iterator<Item=&'a ObjectWorld>)->Result<()> {
        if let Some(args)=player.objects.casillas_command.take()
            && let Some(owner)=player.runtime.network_identity && !player.runtime.hp.dead {
            self.command_casillas(owner,args,now)?;
        }
        player.deliver_transformations(pvf, summons, seat, team, now)?;
        if player.objects.skill_circle.is_none() || !IsMyControlObject(&player.runtime) {
            return Ok(());
        }
        self.refresh_summon_counts(player, summons);
        Self::deliver_cast(
            &mut self.monsters,
            pvf,
            player,
            summons,
            seat,
            team,
            now,
            objects,
            self.apcs.iter(),
        )
    }

    /// 7384C2 → 4FAB70 共用角色的介质搜索、消耗和建阵。自身物件由 create_circles 先枚举一次。
    fn deliver_cast<'a, 'b>(monsters: &mut [Monster], pvf: &Archive, player: &mut PlayerCharacter,
        summons: &mut crate::character::equipment_effects::summon::Summons, seat: u8, team: u16,
        now: i32, objects: impl Iterator<Item=&'a ObjectWorld>, apcs: impl Iterator<Item=&'b Apc>) -> Result<()> {
        let mut others = Vec::new();
        if player.objects.skill_circle.as_ref().is_some_and(|c| c.diameter > 0) {
            for world in objects { others.push(world); }
            for m in monsters.iter() {
                if !m.objects.instances.is_empty() { others.push(&m.objects); }
            }
            for a in apcs {
                if !a.player.objects.instances.is_empty() { others.push(&a.player.objects); }
            }
        }
        let consumed = player.create_circles(pvf, summons, seat, team, now, &others)?;
        for id in consumed {
            if let Some(m) = monsters.iter_mut().find(|m| m.identity() == id) { m.exit_summon(now)?; }
        }
        Ok(())
    }

    /// +4C8 只分配控制席和网络域，48024、16h 和技能参数的直接创建者始终是正在施法的 APC。
    pub fn deliver_apc_skill_circles<'a>(&mut self, pvf: &Archive,
        summons: &mut crate::character::equipment_effects::summon::Summons, now: i32,
        objects: impl Iterator<Item=&'a ObjectWorld> + Clone) -> Result<()> {
        for i in 0..self.apcs.len() {
            let a = &mut self.apcs[i];
            if getJob(&a.player.skill_environment) != job::MAGE
                || !IsMyControlObject(&a.player.runtime)
                || a.acknowledged
                || a.unsummoning()
                || a.player.runtime.hp.dead
            {
                continue;
            }
            let owner = a.identity();
            if let Some(args) = a.player.objects.casillas_command.take() {
                self.command_casillas(owner, args, now)?;
            }
            let controller = self.local_actor();
            let seat = self.roster.members.iter().position(|id| *id == Some(controller))
                .context("missing APC controller")? as u8;
            let start = summons.0.len();
            let (before, rest) = self.apcs.split_at_mut(i);
            let (a, after) = rest.split_first_mut().unwrap();
            a.player.deliver_transformations(pvf, summons, seat, a.team, now)?;
            if a.player.objects.skill_circle.is_some() {
                Self::deliver_cast(&mut self.monsters, pvf, &mut a.player, summons, seat, a.team, now,
                    objects.clone(), before.iter().chain(after.iter()))?;
            }
            for s in &mut summons.0[start..] {
                s.owner = [dnf_protocol::peer::APC_NETWORK, controller];
            }
        }
        Ok(())
    }

    /// 944CEE 收到 48024 时先核对控制席，再交职业验证 05h 声明、次数、队伍、方向和参数。
    pub fn receive_apc_skill_circle(&mut self, pvf: &Archive, sender: u16,
        summons: &mut crate::character::equipment_effects::summon::Summons,
        packet: &dnf_protocol::peer::StationaryObjectPacket<17>,
        data: dnf_protocol::peer::SummonCircleData, now: i32) -> Result<bool> {
        let Some(owner) = packet.owner else { return Ok(false) };
        let Some(seat) = self.roster.members.iter().position(|id| *id == Some(sender)) else { return Ok(false) };
        if packet.identity[0] != passive_network(seat as u8) || self.has_object(packet.identity)
            || summons.occupied(packet.identity) || !packet.direction.horizontal() { return Ok(false); }
        let Some(a) = self.remote_apc(sender, owner) else { return Ok(false) };
        if a.unsummoning() || !a.player.receive_skill_circle(pvf, summons, packet, data, a.team, now)? {
            return Ok(false);
        }
        summons.0.last_mut().context("missing APC skill circle")?.owner = [dnf_protocol::peer::APC_NETWORK, sender];
        Ok(true)
    }

    /// 5F5F60 在角色自己的物件表落地，沿用 4FAB70 的席位取号、16h 创建和 17h 销毁顺序。
    pub fn deliver_player_dolls(&mut self,pvf:&Archive,map:&CNRDMap,player:&mut PlayerCharacter,now:i32,out:&mut Vec<PeerMessage>)->Result<()> {
        for p in player.objects.take_doll_summons() {
            if player.runtime.network_identity!=Some(p.source) || player.runtime.hp.dead || !player.objects.accepts_doll_summon(&p) {
                player.objects.delivered_doll_summon(&p);
                continue;
            }
            let ids=self.summon(pvf,map,player,p.clone(),now)?;
            player.objects.delivered_doll_summon(&p);
            for m in self.monsters.iter_mut().filter(|m|ids.contains(&m.identity())) {
                m.initialize_doll(&player.runtime,&mut player.skill_environment.modifier,now)?;
            }
            self.publish_map_creations_before_removal(p.source,out)?;
        }
        Ok(())
    }

    /// 62D540 先交付 16 再注销来源。只提前发布相同来源的创建，保留其它状态及创建的相对次序。
    pub fn publish_map_creations_before_removal(&mut self,source:[u16;2],out:&mut Vec<dnf_protocol::nudp::PeerMessage>)->Result<()> {
        let mut pending=Vec::new();
        for message in std::mem::take(&mut self.summons.created){
            if message.opcode==dnf_protocol::peer::SUMMON_MONSTER &&SummonPacket::decode_body(&message.body)?.source==source {out.push(message);}else{pending.push(message);}
        }
        self.summons.created=pending;Ok(())
    }
    /// 6BE180 → 4FAC94 和 945597 使用同一 MOB 工厂。阵已经发布 16，不能二次发包或重取号。
    pub fn install_equipment_summons(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        room: &Room,
        catalog: &dnf_pvf::equipment::Catalog,
        rules: &crate::character::equipment::EquipmentRules,
        summons: &mut crate::character::equipment_effects::summon::Summons,
        actors: &[crate::character::equipment_effects::AuraActor],
        local: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        for a in &mut self.apcs {
            if let Some((p, _)) = a.summoned {
                if a.acknowledged { continue; }
                let present = self.roster.members.contains(&Some(p.source[1]))
                    && (local.runtime.network_identity != Some(p.source) || !local.runtime.hp.dead);
                let control = IsMyControlObject(&a.player.runtime);
                if control && !a.unsummoning() && a.summon_finished(present, now)
                    && a.begin_unsummon(now)? {
                    let [network_id, object_id] = a.identity();
                    a.outgoing.push(ObjectMessage::State(dnf_protocol::peer::SetStatePacket {
                        network_id, object_id, state: Apc::UNSUMMON_STATE, arguments: vec![],
                    }).message()?);
                }
                if a.update_unsummon(now)? || (control && a.death_finished(now)?) {
                    a.acknowledged = true;
                    self.summons.retired.insert(a.identity());
                    self.summons.removed.push(ObjectMessage::Destroy(a.identity()).message()?);
                }
            }
        }
        summons.0.retain(|s| !s.in_battle || match s.kind {
            dnf_pvf::summon::Kind::Monster => self.monsters.iter().any(|m|
                Some(m.identity()) == s.network && !m.acknowledged && m.hp > 0),
            dnf_pvf::summon::Kind::Apc => self.apcs.iter().any(|a|
                Some(a.identity()) == s.network && !a.acknowledged),
        });
        for s in &mut summons.0 {
            // AEBD44、AF1874 由角色直接召唤时也经同一工厂。地图和 OBJ 来源不能冒用控制席。
            if !s.equipment && !s.map_source && (self.roster.groups.is_none() || s.summoner() != s.owner) {
                continue;
            }
            let Some(packet) = s.battle_creation()? else { continue };
            // 945796、945324 保留直接来源。地图行由房主管理，子 OBJ 仅借创建席位的网络域。
            let caster = if s.skill_id.is_some() && s.summoner() != s.owner {
                let Some(a) = self.apcs.iter().find(|a| a.identity() == packet.source
                    && a.master == Some(s.owner[1]) && !a.acknowledged && !a.unsummoning()) else {
                    s.dead = true;
                    continue;
                };
                Some(a.team)
            } else { None };
            let [domain, sender] = if s.map_source || caster.is_some() { s.owner } else { packet.source };
            let mut map_seat = None;
            if s.map_source {
                let Some(seat) = self.roster.members.iter().position(|a| *a == Some(sender)) else {
                    s.dead = true;
                    continue;
                };
                let monster = s.kind == dnf_pvf::summon::Kind::Monster;
                let owns_source = if packet.source[0] == MAP_OBJECT_NETWORK {
                    sender == self.host_actor()
                } else {
                    monster && packet.source[0] == passive_network(seat as u8)
                };
                map_seat = Some(seat);
                if domain != dnf_protocol::peer::APC_NETWORK || !owns_source
                    || self.summons.delivered_actions.contains(&packet.source)
                    || (monster && self.summons.last_sources.contains_key(&packet.source))
                {
                    s.dead = true;
                    continue;
                }
            } else if domain != 0x111 || self.roster.group(sender).and_then(|team| {
                let team = caster.unwrap_or(team);
                if s.skill_id == Some(skill_id::TRANSFORM_FLAPPER) {
                    PlayerCharacter::transformed_team(packet.index,team)
                } else {
                    Some(team)
                }
            }) != Some(packet.team) {
                if !s.equipment {
                    continue;
                }
                s.dead = true;
                continue;
            }
            match packet.actor {
                dnf_protocol::peer::SummonActor::Monster(_) => {
                    // 地图行为已由本机 ACT 或对端 33h 及 16h 核对。持续动作的多次创建各有独立身份。
                    let batch = packet.monster_packet()?;
                    let installed = if let Some(seat) = map_seat {
                        self.install_summon_batch(pvf, map, seat, batch, now, None, None)?
                    } else if s.skill_id == Some(skill_id::TRANSFORM_FLAPPER) || s.skill_parameters.is_some() {
                        // 该 15h 已经核对施法者，16h 已按原法阵逐字段重建，沿用同一取号与工厂。
                        let Some(seat)=self.roster.members.iter().position(|m|*m==Some(sender)) else {s.dead=true;continue};
                        self.install_summon_batch(pvf,map,seat,batch,now,None,s.skill_parameters)?
                    } else {
                        self.create_summons(pvf, map, sender, batch, now, None)?
                    };
                    if !installed {
                        s.dead = true;
                        continue;
                    }
                }
                dnf_protocol::peer::SummonActor::Apc => {
                    if self.has_object(packet.identity) || self.summons.retired.contains(&packet.identity)
                        || self.roster.members.contains(&Some(packet.identity[1])) {
                        s.dead = true;
                        continue;
                    }
                    // 战场同样具有原八席分组，召唤 APC 仍取场景 6 的技能和天平。
                    let pvp = self.roster.groups.is_some() && !self.monster_difficulty.war_room;
                    let mode = if pvp { 4 } else { room.skill_mode() };
                    let mut a = Apc::from_summon_in_mode(pvf, catalog, rules, room, &s.document.path, packet, now, mode)?;
                    if let Some(table) = &self.tower {
                        a.register_tower_level(table, self.registered_level(packet.source))?;
                    }
                    if pvp {
                        a.player.enter_pvp(pvf)?;
                    }
                    if self.roster.groups.is_some() {
                        a.player.runtime.pvp_group = Some(a.team);
                    }
                    // 945336..9453AB 在两端按新角色的 +B8 检查地面，失败才回到直接来源。
                    let r = &mut a.player.runtime;
                    let mut foot = r.collision_footprint();
                    foot.team = i32::from(a.team);
                    if let Some([x, y]) = map.character_spawn_position(foot, r.floating_height)
                        .or_else(|| actors.iter().find(|p| p.identity == packet.source)
                            .map(|p| [p.position[0], p.position[1]]))
                    {
                        r.physics.axes[0].position = x as f32;
                        r.physics.axes[1].position = y as f32;
                    }
                    s.position = r.position();
                    if s.map_source {
                        self.summons.delivered_actions.insert(packet.source);
                    }
                    a.setMaster(sender, self.local_actor());
                    self.target_registry.register(crate::action::Key::Character(a.identity()));
                    self.apcs.push(a);
                }
            }
            if sender == self.local_actor() {
                local.objects.summon_ids.insert(packet.identity[1]);
            }
            s.in_battle = true;
        }
        summons.0.retain(|s| !(s.equipment || s.map_source) || !s.dead);
        Ok(())
    }

    /// 拒绝同一地图行二次生成角色，包含先前已淡出或被注销的角色编号。
    pub fn accepts_map_apc(&self, packet: &dnf_protocol::peer::SummonActorPacket) -> bool {
        !self.summons.delivered_actions.contains(&packet.source)
            && !self.summons.retired.contains(&packet.identity)
            && !self.roster.members.contains(&Some(packet.identity[1]))
            && !self.has_object(packet.identity)
    }

    /// 最后一名 APC 的淡出先移除本体再发送 17。对象表已空时仍须交付本帧的创建和回收。
    pub fn has_summon_work(&self) -> bool {
        !self.monsters.is_empty()
            || !self.summons.circles.is_empty()
            || !self.apcs.is_empty()
            || !self.summons.created.is_empty()
            || !self.summons.removed.is_empty()
    }

    /// 角色出手后的第一份 16h 尚未进入场景对象表，空决斗场也要驱动本帧的召唤工厂。
    pub fn has_summon_work_for(&self, player: &PlayerCharacter) -> bool {
        self.has_summon_work()
            || IsMyControlObject(&player.runtime)
                && (player.has_nen_flowers() || player.illusion_cast().is_some_and(|slot| slot.get().is_some())
                    || player.pending_fighting_spirit()
                    || player.pending_lantern_runners()
                    || player.gunner_actions.mechanic_air.is_some() && player.objects.instances.iter().any(|o|o.mechanic_air.is_some() && !o.dead)
                    || player.gunner_actions.ordnance.as_ref().is_some_and(|o| o.pending.get().is_some() || o.mechanic.crisis.get().is_some()))
    }

    /// 单人房不收集战斗广播，仍要把角色域的退场交给频道注销。
    pub fn drain_solo_removals(&mut self, out: &mut Vec<PeerMessage>) {
        out.extend(self.summons.removed.drain(..).filter(|p| p.destroyed_apc().is_some()));
    }

    /// 退场后同步移除客户端对应的角色外观，保留房间内已用编号。
    pub fn retired_equipment_apc(&self, index: usize) -> bool {
        self.apcs[index].summoned.is_some() && self.apcs[index].acknowledged
    }

    /// 7AE9D0 从直接来源逐层回到角色。每个来源在创建时必须已经存在，查找仍设深度上界。
    pub fn attack_owner(&self, mut id: [u16; 2]) -> Option<u16> {
        for _ in 0..=self.monsters.len() {
            if id[0] == 0x111 {
                // 501654 经 +2BC 取得 APC 本人，不能把控制席位当成击杀人。
                return (self.roster.members.contains(&Some(id[1]))
                    || self.apcs.iter().any(|a| a.identity() == id && !a.acknowledged))
                    .then_some(id[1]);
            }
            id = self
                .monsters
                .iter()
                .find(|m| m.identity() == id)?
                .source()?;
        }
        None
    }

    /// 51E7F0 在创建者的席位域内从随机起点查找可用号。整个批次通过检查后才对外可见。
    pub fn summon(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        packet: SummonPacket,
        now: i32,
    ) -> Result<Vec<[u16; 2]>> {
        self.summon_from(pvf, map, player, packet, now, None)
    }

    /// 6297A0、62F670 的 +94C 列表在对象移除后减员，死亡动作未完成时仍占名额。
    fn source_count(&self, source: [u16; 2]) -> usize {
        self.monsters.iter().filter(|m| !m.acknowledged && m.source() == Some(source)).count()
    }

    /// 同一轮收包可能先移除末名守护者、再交付房主的第二击，中间没有场景更新。
    pub fn receive_map_state(
        &self, world: &mut ObjectWorld, p: &dnf_protocol::peer::SetStatePacket, now: i32,
    ) -> Result<()> {
        if p.state == 1 && let Some(o) = world.instances.iter_mut()
            .find(|o| o.peer_id == Some([p.network_id,p.object_id]) && o.is_bound_seal()) {
            o.seal_update(self.source_count(o.local_identity()), now)?;
        }
        world.receive_object_state(p,now)
    }

    /// 机关与角色共用 51E7F0 的席位编号，16 的来源仍记录 MAP 实例。
    pub fn update_map_summons(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        world: &mut ObjectWorld,
        now: i32,
    ) -> Result<bool> {
        let mut created = false;
        for o in &mut world.instances {
            let seal = o.is_bound_seal();
            let mut opened = false;
            if seal {
                let active = self.source_count(o.local_identity());
                let clear = self.monsters.iter().all(|m| !m.hostile || m.acknowledged)
                    && self.apcs.iter().all(|a| !a.hostile() || a.acknowledged);
                o.enable_seal(clear);
                opened = o.seal_update(active, now)?;
                self.hell_waves.source = Some(o.local_identity());
                self.hell_waves.engaged |= active != 0 || opened;
            }
            while let Some(packet) =
                o.next_map_summon(map, now, self.summon_basis, |id| self.source_count(id))?
            {
                if let Some(count) = o.generator_wave()
                    && !self.generator_ready(pvf, player, &packet, count, now)?
                {
                    break;
                }
                self.summon_from(pvf, map, player, packet, now, Some(o))?;
                self.hell_waves.engaged |= seal;
                created = true;
            }
            // 6C53FF 先发第二批守护者，6C5411 再发本轮预留成员。
            if opened && !self.hell_waves.waiting.is_empty() {
                created |= self.release_hell_wave(o, map, now)?;
            }
        }
        // 来源中途退场或波次取消时，剩下的阵只播完动画，不再等待出怪。
        let controlled = self.local_actor() == self.host_actor();
        for c in &mut self.summons.circles {
            if controlled
                && let Some(source) = c.generator
                && !world.instances.iter().any(|o| {
                    o.peer_id == Some(source) && !o.dead && o.generator_wave().is_some_and(|n| n > 0)
                })
            {
                c.generator = None;
            }
        }
        Ok(created)
    }

    /// 普通召唤和 MAP 召唤只在直接来源不同，分配、生成和发送共用一次事务。
    fn summon_from(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        mut packet: SummonPacket,
        now: i32,
        source: Option<&mut PassiveObject>,
    ) -> Result<Vec<[u16; 2]>> {
        let local = self.local_actor();
        ensure!(
            player.runtime.network_identity == Some([0x111, local]),
            "wrong summon actor"
        );
        self.register_player_level(player);
        let seat = self
            .roster
            .members
            .iter()
            .position(|a| *a == Some(local))
            .context("missing summon seat")?;
        let network = passive_network(seat as u8);
        let mut used: BTreeSet<_> = player
            .objects
            .instances
            .iter()
            .map(|o| o.local_identity()[1])
            .collect();
        used.extend(
            self.summons
                .retired
                .iter()
                .filter(|id| id[0] == network)
                .map(|id| id[1]),
        );
        used.extend(
            self.monsters
                .iter()
                .map(Monster::identity)
                .filter(|id| id[0] == network)
                .map(|id| id[1]),
        );
        used.extend(&player.objects.summon_ids);
        used.extend(&player.objects.reserved_summons);
        for m in &mut packet.monsters {
            if m.identity[1] == u16::MAX {
                let uid = allocate(player, &used)?;
                m.identity = [network, uid];
            }
            ensure!(
                m.identity[0] == network && used.insert(m.identity[1]),
                "duplicate summon identity"
            );
        }
        let action = self.summons.last_sources.get(&packet.source).is_some_and(|source|!source.is_native());
        let msg = packet.message()?;
        let ids: Vec<_> = packet.monsters.iter().map(|m| m.identity).collect();
        let origin=packet.source;
        let index=packet.monsters.first().map(|m|m.index);
        ensure!(
            self.create_summons(pvf, map, local, packet, now, source)?,
            "invalid summon request {origin:?} {index:?}"
        );
        player.objects.summon_ids.extend(ids.iter().map(|id| id[1]));
        if self.roster.members.iter().flatten().count() > 1 {
            if action || self.summons.delivered_actions.contains(&origin)
                || self.summons.active_deliveries.contains_key(&origin) {
                self.summons.last_messages.push(msg);
            } else {
                self.summons.created.push(msg);
            }
        }
        Ok(ids)
    }

    /// 945597 远端与本地共用工厂。15 和 16 不能覆盖对方已登记的实例。
    pub fn receive_summon(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &PlayerCharacter,
        packet: SummonPacket,
        now: i32,
    ) -> Result<bool> {
        let Some([0x111, sender]) = player.runtime.network_identity else {
            return Ok(false);
        };
        if sender == self.local_actor()
            || packet.monsters.iter().any(|m| {
                player
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.peer_id == Some(m.identity))
            })
        {
            return Ok(false);
        }
        self.register_player_level(player);
        // 5F5F60 普通人偶的 16h 由角色发出，依据尚未核销的 23017 实例核对来源、等级和参数。
        if packet.source==[0x111,sender] && packet.monsters.iter().any(|m|m.index==60010) {
            let Some(delivery)=player.objects.remote_doll_delivery(&packet) else{return Ok(false)};
            let id=packet.monsters[0].identity;
            if !self.create_summons(pvf,map,sender,packet,now,None)? {return Ok(false);}
            let m=self.monsters.iter_mut().find(|m|m.identity()==id).context("missing summoned doll")?;
            m.initialize_doll(&player.runtime,&mut player.skill_environment.modifier.clone(),now)?;
            player.declare_doll_explosion(m.doll.grade);
            delivery.set(true);
            return Ok(true);
        }
        // 7385AE 的方式二必须先登记法阵，72C7D0 的方式一必须先登记命中，均不能裸发角色 16h。
        if packet.source==[0x111,sender] && packet.monsters.iter().any(|m|{
            (summoner::mage_monster(m.index) || PlayerCharacter::transformed_team(m.index,0).is_some())
                && m.parameters.is_some_and(|p|p.skill_level!=0)
        }) {
            return Ok(false);
        }
        if packet.monsters.iter().any(|m|m.index==crate::jobs::fighter::nen_flower::MONSTER) {
            let Some(slot)=player.nen_cast() else{return Ok(false)};
            let Some(mut cast)=slot.get() else{return Ok(false)};
            let row=&packet.monsters[0];
            let Some(team)=self.roster.group(sender) else{return Ok(false)};
            if cast.next_packet([0x111,sender],team,row.identity,map,true).as_ref()!=Some(&packet){return Ok(false)}
            let id=row.identity;
            if !self.create_summons(pvf,map,sender,packet,now,None)? {return Ok(false)}
            self.install_nen_flower(id,cast,now)?;
            slot.set(Some(cast));
            return Ok(true);
        }
        if packet.monsters.iter().any(|m| matches!(m.index,crate::jobs::fighter::illusion::MONSTER | crate::jobs::fighter::illusion::BOMB)) {
            let Some(slot) = player.illusion_cast() else { return Ok(false) };
            let Some(cast) = self.check_illusion(player, &packet, sender, map) else {return Ok(false)};
            let id = packet.monsters[0].identity;
            if !self.create_summons(pvf, map, sender, packet, now, None)? {return Ok(false)}
            self.install_illusion(id, cast.duration, now)?;
            slot.set(cast.remaining());
            return Ok(true);
        }
        // 72C400 的 16h 由施术者发出，23063 是计算出生点的实际工厂。
        if packet.source == [0x111,sender] && packet.monsters.iter().any(|r|matches!(r.index,60013..=60017|60025)) {
            let Some(f) = self.verify_air_unit(player,&packet,false) else {return Ok(false)};
            let id=packet.monsters[0].identity;
            if !self.create_summons(pvf,map,sender,packet.clone(),now,None)?{return Ok(false)}
            self.install_air_unit(pvf,player,id,&f,now)?;
            self.verify_air_unit(player,&packet,true);
            return Ok(true);
        }
        if packet.monsters.iter().any(|row|row.index==60042) {
            let Some((id,runner))=self.check_lantern_runner(pvf,player,&packet)? else{return Ok(false)};
            if !self.create_summons(pvf,map,sender,packet,now,None)?{return Ok(false)}
            self.install_lantern_runner(id,runner)?;
            return Ok(true)
        }
        if crate::jobs::gunner::mechanic::awakening::FightingSpirit::handles_summon(&packet) {
            return self.receive_fighting_spirit(pvf, map, player, sender, packet, now);
        }
        // 723279 每只一包，观察席须先有状态 29 的技能快照。只有安装成功才消费资格。
        if packet.source == [0x111, sender] && packet.monsters.iter().any(|m|matches!(m.index,60002..=60004|60018|60041)) {
            let Some(o) = player.gunner_actions.ordnance.as_ref() else {return Ok(false);};
            let [row] = packet.monsters.as_slice() else {return Ok(false);};
            let pending=if row.action==1 {&o.mechanic.crisis}else{&o.pending};
            let Some(robot) = pending.get() else {return Ok(false);};
            let id = row.identity;
            let Some(next) = robot.accepts(&packet) else {return Ok(false);};
            if !self.create_summons(pvf, map, sender, packet, now, None)? {return Ok(false);}
            self.set_robot_skill(pvf, id, robot, robot.runner_speed(player))?;
            pending.set(next);
            return Ok(true);
        }
        self.create_summons(pvf, map, sender, packet, now, None)
    }

    /// 945597 的特殊来源还需查当房机关表，不能以房主身份冒充已退场的 MAP 行。
    pub fn receive_map_summon(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &PlayerCharacter,
        world: &mut ObjectWorld,
        packet: SummonPacket,
        now: i32,
    ) -> Result<bool> {
        let Some([0x111, sender]) = player.runtime.network_identity else { return Ok(false); };
        if sender == self.local_actor() || packet.source[0] != MAP_OBJECT_NETWORK
            || packet.monsters.iter().any(|m| player.objects.instances.iter().any(|o| o.peer_id == Some(m.identity)))
        {
            return Ok(false);
        }
        self.register_map_actions(world)?;
        if self.summons.delivered_actions.contains(&packet.source) {
            return Ok(false);
        }
        self.register_map_custom(world, packet.source)?;
        if let Some((me, def)) = world.removed_action(packet.source)
            && let Some(source) = last_action::Source::load(self.host_actor(), me, def)?
        {
            self.summons.last_sources.insert(packet.source, source);
        }
        if self.summons.last_sources.contains_key(&packet.source) {
            return self.create_summons(pvf,map,sender,packet,now,None);
        }
        let source = world.instances.iter_mut().find(|o| o.peer_id == Some(packet.source));
        if packet.channel {
            let Some(o) = source.filter(|_|sender == self.host_actor()) else { return Ok(false) };
            return self.install_hell_monster(o, map, &packet, now);
        }
        let seal = source.as_ref().is_some_and(|o| o.is_bound_seal());
        // 15h 和 16h 独立取号。仅在实际安装成功后核销一个来源匹配的阵。
        let circle = if source.as_ref().is_some_and(|o| o.generator_wave().is_some()) {
            let Some(i) = self.summons.circles.iter().position(|c| c.generator == Some(packet.source))
            else { return Ok(false); };
            Some(i)
        } else {
            None
        };
        let installed = self.create_summons(pvf, map, sender, packet, now, source)?;
        if installed && let Some(i) = circle {
            self.summons.circles[i].generator = None;
        }
        self.hell_waves.engaged |= installed && seal;
        Ok(installed)
    }

    /// 945796 → 7C22C0、501590、500AE0、51F090。普通召唤没有频道预留的 211 地图行。
    pub(super) fn create_summons(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        sender: u16,
        p: SummonPacket,
        now: i32,
        source: Option<&mut PassiveObject>,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|a| *a == Some(sender)) else {
            return Ok(false);
        };
        if p.channel || p.monsters.is_empty() {
            return Ok(false);
        }
        if let Some(m)=self.monsters.iter().find(|m|m.identity()==p.source && m.golem.is_some()) {
            let [row]=p.monsters.as_slice() else{return Ok(false)};
            if !self.monsters.iter().any(|master| master.acknowledged &&
                golem::soul_for(master.info.monster_index,m.info.monster_index)==Some(row.index)) {
                return Ok(false);
            }
        }
        let first_index = p.monsters[0].index;
        self.register_native_summoner(sender, p.source, first_index)?;
        self.register_apc_object_summoner(sender,p.source)?;
        if self.summons.delivered_actions.contains(&p.source) {return Ok(false);}
        let action_source = self.summons.last_sources.get(&p.source);
        if let Some(last) = action_source {
            if !last.accepts(sender, &p) {
                return Ok(false);
            }
        } else if let Some((current, last)) = self.active_summon_source(sender, seat, &p, now)? {
            if !current.accepts(sender, &p) {
                return Ok(false);
            }
            // 按实际 ACT 重建本行的来源。工厂和身份检查失败不能留下可绕过下次动作核验的授权。
            let id = p.source;
            self.summons.last_sources.insert(id, current);
            let installed = self.install_summon_batch(pvf, map, seat, p, now, source, None);
            self.summons.last_sources.remove(&id);
            if installed? {
                if last {
                    self.summons.active_deliveries.remove(&id);
                } else {
                    self.summons.delivered_actions.remove(&id);
                    *self.summons.active_deliveries.entry(id).or_default() += 1;
                }
                return Ok(true);
            }
            return Ok(false);
        } else if p.source[0] == MAP_OBJECT_NETWORK {
            let Some(o) = source.as_deref() else {
                return Ok(false);
            };
            if sender != self.host_actor()
                || self.source_count(p.source) >= o.map_summon_limit()
                || !o.accepts_map_summon(&p, self.summon_basis)?
            {
                return Ok(false);
            }
        } else if p.source == [0x111, sender] {
            if self.roster.group(sender) != Some(p.team) {
                return Ok(false);
            }
        } else if let Some(a)=self.apcs.iter().find(|a|a.identity()==p.source){
            if let Some(f)=self.verify_apc_air(a,sender,&p) {
                return self.create_apc_air_unit(pvf,map,seat,p,now,f);
            }
            if !a.permits_summon(sender,&p){return Ok(false);}
            // 7CC38C 的职业判断作用于直接施法者。角色与 APC 共用同一份机器人快照。
            if let Some((robot,next))=a.pending_robot(&p) {
                let owner=p.source;
                let speed = robot.runner_speed(&a.player);
                let id=p.monsters[0].identity;
                if !self.install_summon_batch(pvf,map,seat,p,now,source,None)? {return Ok(false);}
                self.set_robot_skill(pvf, id, robot, speed)?;
                if let Some(o)=self.apcs.iter().find(|a|a.identity()==owner).and_then(|a|a.player.gunner_actions.ordnance.as_ref()) {
                    if robot.launch.is_some() {o.mechanic.crisis.set(next);} else {o.pending.set(next);}
                }
                return Ok(true);
            }
        } else if !self.monsters.iter().any(|m| {
            m.identity() == p.source
                && m.master() == Some(sender)
                && m.team() == p.team
                && m.active()
                && m.permits_monster_summon(&p,self.summon_basis)
        }) {
            return Ok(false);
        }
        self.install_summon_batch(pvf, map, seat, p, now, source, None)
    }

    /// 945796 → 7C22C0 与 945852 → 51F090。调用方已核验来源，分配、模板、队伍、
    /// 目标登记和领主死亡清理共用一条路径。已由召唤表发布的 16h 不再重取编号或转发。
    pub(super) fn install_summon_batch(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        seat: usize,
        p: SummonPacket,
        now: i32,
        mut source: Option<&mut PassiveObject>,
        skill_parameters: Option<[i32; 17]>,
    ) -> Result<bool> {
        let doll=self.apcs.iter().any(|a|a.identity()==p.source && a.player.objects.accepts_doll_summon(&p)).then(||p.clone());
        let action_source = self.summons.last_sources.get(&p.source);
        let native_source=action_source.is_some_and(last_action::Source::is_native);
        let mut seen = BTreeSet::new();
        for m in &p.monsters {
            let [x, y, _] = m.position.map(i32::from);
            if m.identity[0] != passive_network(seat as u8)
                || m.identity[1] == u16::MAX
                || (m.direction>1 && !(native_source && m.direction==dnf_protocol::peer::ObjectDirection::Neutral as u8))
                || ((!(0..map.columns() as i32 * 16).contains(&x)
                    || !(0..map.rows() as i32 * 12).contains(&y))
                    && !action_source.is_some_and(|s|s.declared_position(m.position)))
                || !seen.insert(m.identity)
                || self.summons.retired.contains(&m.identity)
                || self.has_object(m.identity)
            {
                return Ok(false);
            }
        }
        // 7AE9D0 沿创建者回到角色，不能把代为控制的玩家当作所属角色。
        let source_id = match action_source.and_then(last_action::Source::parent) {
            Some(crate::action::Key::Character(id)) => id,
            _ => p.source,
        };
        // 9457D6…945800 仅直接来源属于 0x11 时才写 +378。OBJ 可以传递登记等级，但不是主人。
        let registered = (self.tower.is_some() || self.summon_equalization.is_some()).then(|| {
            let registered = match action_source.and_then(last_action::Source::parent) {
                Some(crate::action::Key::Character(id) | crate::action::Key::Monster(id)) => id,
                _ => p.source,
            };
            let master = p.source[0] == 0x111 || self.monsters.iter().any(|m| m.identity() == p.source);
            (self.registered_level(registered), p.team, master)
        });
        let owner = self.attack_owner(source_id);
        let apc = self.apcs.iter().find(|a| owner == Some(a.identity()[1]) || a.owns(source_id));
        let status = apc.and_then(|a| a.ai.scripts.character.profile.summon_rates.first());
        let hp_rate = status.map(|row| row[0]);
        let owner_rate = apc.map(|a| status.map_or(a.player.runtime.attack_damage_rate, |row| row[1]));
        // 4FAB70 逐只发包。来源仍逐包检查，模板不含对象身份和生命周期。
        if p.inherited != 0 && self.summons.growth_rates.is_none() {
            self.summons.growth_rates = Some(
                dnf_pvf::parameter::EtcParameterDocument::parse(&pvf.read("etc/etcparameter.etc")?)?
                    .summoned_monster_status_up_rate()?,
            );
        }
        let rates = if p.inherited != 0 { self.summons.growth_rates } else { None };
        let mut batch = Vec::new();
        let Some(first_index) = p.monsters.first().map(|row| row.index) else { return Ok(false) };
        for row in p.monsters {
            let info = MapMonster {
                monster_index: row.index,
                monster_level: row.level.max(1),
                monster_unique_id: row.identity[1],
                prefix: 0,
                list_index: 0,
                monster_type: 0,
                is_box_monster: 0,
                box_index: 0,
            };
            let level = row.parameters.map_or(0, |v| v.skill_level);
            let key = TemplateKey {
                index: info.monster_index,
                level: info.monster_level,
                inherited: p.inherited,
                skill_level: level,
                owner_rate_bits: owner_rate.map(f32::to_bits),
                owner_hp_bits: hp_rate.map(f32::to_bits),
                registered,
                skill_parameters,
            };
            if let std::collections::btree_map::Entry::Vacant(slot) = self.summons.templates.entry(key) {
                let mut template = Template::load(
                    pvf,
                    &self.monster_resources.paths,
                    &info,
                    &self.tables,
                    &self.monster_resources,
                    Origin::Summon(Growth {
                        inherited: p.inherited,
                        rates,
                        level,
                    }, self.monster_difficulty),
                )?;
                if let Some(rate) = owner_rate {
                    template.set_apc_summon_hp(hp_rate);
                    template.attacker.final_damage_multiplier = rate;
                }
                if let Some((level, team, master)) = registered {
                    if let Some(table) = &self.tower {
                        template.register_tower(table, level, team, master);
                    } else if let Some((table, slave)) = &self.summon_equalization {
                        template.register_war_summon(table, *slave, level);
                    }
                }
                if let Some(parameters)=skill_parameters {
                    let (_,mob)=Doc::load(pvf,&self.monster_resources.paths,info.monster_index)?;
                    template.install_summon_skill(pvf,&mob,info.monster_index,level,parameters)?;
                }
                slot.insert(Arc::new(template));
            }
            let mut m = Monster::spawn(
                self.summons.templates[&key].clone(),
                info,
                row.position.map(i32::from),
                p.team != self.roster.group(self.roster.local).unwrap_or(0),
                now,
            )?;
            // 945828→+C8→4A5D90 仅左右值改构造器朝向；原 Neutral 四保留初始朝右。
            if row.direction<=1 {m.right = row.direction != 0;}
            if !m.install_native_factory_argument(row.factory_argument,now) {return Ok(false);}
            m.apply_summon_height();
            // 945822 在构造完成后用 16h 的队伍覆盖实例，不能套用地图默认队伍。
            m.set_initial_team(p.team);
            m.reaction.map_adjustment = self.summons.map_adjustment;
            // 7CC38C 对 CNGunner 的转换失败时保留 7CC150 的初始化参数。
            if matches!(row.index,60002|60013..=60017) && (p.source[0] == 0x111 || self.monsters.iter().any(|m| m.identity() == p.source)) {
                let data = if let Some(data) = &self.summons.rx78 {
                    data.clone()
                } else {
                    self.summons.rx78.insert(Arc::new(rx78::Parameters::load(pvf)?)).clone()
                };
                // 7CCF10 的空投分支共用演出定义，攻击与时钟由各自的 59 技能实例给出。
                if row.index==60002 {m.rx78 = Some(rx78::Instance::new(data));}
            }
            m.summon = Some(Summon {
                attack:None,
                launch: launch(&row, m.data.floating_height, m.reaction.map_adjustment)?,
                exiting: false,
                row,
                source: Some(p.source),
                inherited: p.inherited,
                born: now,
            });
            if let Some(a)=self.apcs.iter_mut().find(|a|a.identity()==p.source) {
                m.initialize_doll(&a.player.runtime,&mut a.player.skill_environment.modifier,now)?;
            }
            if m.data.casillas.is_some() {m.enter_casillas(now)?;}
            // 82C2D0 只在自身创建通知且 +37C 非空时挂接。地图同类没有这件临时装备。
            if crate::passive_object::native_rtti::ador2(m.info.monster_index.into()) {
                m.activate_temporary_equipment(pvf,"equipment/monster/spirit/magefireglow.equ",0)?;
            }
            self.check_spawn_after_boss(&mut m)?;
            batch.push(m);
        }
        if action_source.is_some() {
            self.summons.last_sources.remove(&p.source);
            if !native_source {
                self.summons.delivered_actions.insert(p.source);
            }
        }
        if native_source {
            for m in &mut self.monsters { m.objects.delivered_native_summon(p.source, first_index); }
        }
        if let Some(packet)=doll && let Some(a)=self.apcs.iter_mut().find(|a|a.identity()==packet.source) {
            a.player.declare_doll_explosion(packet.monsters[0].factory_argument);
            a.player.objects.delivered_doll_summon(&packet);
        }
        if let Some(source) = self.monsters.iter_mut().find(|m| m.identity() == p.source) {
            if source.zepplin.is_some() {
                source.finish_zepplin_delivery();
            }
            if zealot::believer(source.info.monster_index) {
                source.register_zealot_summon();
            }
            if source.bones.is_some() && source.master()!=Some(self.roster.local)
                && let Some(tiger)=batch.first() {
                source.tiger_effects(tiger.position(),now)?;
            }
            source.register_monster_summon();
        }
        for mut m in batch {
            if let Some(o) = source.as_deref_mut() {
                o.register_map_summon(
                    &mut m.passage,
                    &m.summon.as_ref().context("missing summon row")?.row,
                    now,
                )?;
            }
            if let Some(actor) = self.summons.pending.remove(&m.identity())
                && self.roster.members.contains(&Some(actor))
            {
                m.set_master(Some(actor), now);
            }
            self.target_registry.register(crate::action::Key::Monster(m.identity()));
            self.register_darksteel_monster(&mut m);
            lower_spirit::notify(&mut self.monsters,m.info.monster_index,true);
            self.register_rukuku(p.source, &m);
            self.monsters.push(m);
        }
        Ok(true)
    }

    /// 房主的 06 与其他创建者的 16 可能跨连接乱序，未创建前不允许任何HP或动作写入。
    pub(super) fn defer_summon_master(&mut self, id: [u16; 2], actor: u16) {
        if self
            .roster
            .members
            .iter()
            .enumerate()
            .any(|(i, a)| a.is_some() && id[0] == passive_network(i as u8))
            && !self.summons.retired.contains(&id)
            && !self.monsters.iter().any(|m| m.identity() == id)
        {
            self.summons.pending.insert(id, actor);
        }
    }

    /// 505D99 直接来源被移除时继承上级。角色消失或死亡时清除引用，绝不改写仍在线的控制角色。
    fn detach(&mut self, id: [u16; 2], parent: Option<[u16; 2]>) {
        for m in &mut self.monsters {
            if let Some(s) = &mut m.summon
                && s.source == Some(id)
            {
                s.source = parent;
                if parent.is_none() && s.row.parameters.is_some_and(|p| p.on_source_lost == 1) {
                    m.team = 0x65;
                    m.hostile = true;
                }
            }
        }
    }

    /// 离线角色无法继续承担归属，已离开的席位不再参与迟到的分配。
    pub(super) fn drop_missing_sources(&mut self) {
        let members = self.roster.members;
        self.summons
            .pending
            .retain(|_, a| members.contains(&Some(*a)));
        let lost: BTreeSet<_> = self
            .monsters
            .iter()
            .filter_map(Monster::source)
            .filter(|id| id[0] == 0x111 && !members.contains(&Some(id[1])) && !self.apcs.iter().any(|a|a.identity()==*id&&!a.acknowledged))
            .collect();
        for id in lost {
            self.detach(id, None);
        }
    }

    /// 原 50E0AC 的来源死亡检查及 9459A1 对象注销。注销时释放模板与投掷物。
    pub(super) fn retire_summons(
        &mut self,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
    ) {
        if !self.summons.shots.is_empty() {
            let live = &mut self.summons.live_shots;
            live.clear();
            let objects = self.apcs.iter().filter(|a| !a.acknowledged)
                .map(|a| &a.player.objects).chain(self.monsters.iter().map(|m| &m.objects));
            live.extend(objects.flat_map(|w| w.instances.iter())
                .filter(|o| !o.dead).filter_map(|o| o.peer_id));
            self.summons.shots.retain(|id| {
                if live.contains(id) {return true;}
                player.objects.summon_ids.remove(&id[1]);
                false
            });
        }
        if !self.monsters.iter().any(|m| m.summon.is_some()) {
            return;
        }
        let lost:Vec<_>=self.apcs.iter().filter(|a|a.acknowledged||a.player.runtime.hp.dead).map(Apc::identity).collect();
        for id in lost{self.detach(id,None);}
        for actor in std::iter::once(&*player).chain(others.iter().copied()) {
            if actor.runtime.hp.dead
                && let Some(id) = actor.runtime.network_identity
            {
                self.detach(id, None);
            }
        }
        let gone: Vec<_> = self
            .monsters
            .iter()
            .filter(|m| m.acknowledged && m.death_ready())
            .map(Monster::identity)
            .collect();
        for id in gone {
            let Some(i) = self.monsters.iter().position(|m| m.identity() == id) else {
                continue;
            };
            self.detach(id, self.monsters[i].source());
            if !self.monsters[i].is_map_monster()
                && !self.monsters[i].objects.instances.iter().any(|o| !o.dead)
                && self.monsters[i].objects.effects.is_empty()
                && !(self.monsters[i].data.last_action.is_some()
                    && self.monsters[i].death.as_ref().is_some_and(|d| !d.last_started))
            {
                // 17h 在帧间已经注销时，物件可能先于 resolve_monster_summons 释放。
                let index=self.monsters[i].info.monster_index;
                if matches!(index,602|603) && self.monsters[i].take_removal() {
                    lower_spirit::notify(&mut self.monsters,index,false);
                }
                self.retired_audio.capture(&mut self.monsters[i]);
                self.monsters.remove(i);
                // 与接收端的注销记录同步保留本机号，换房后才允许 15 复用，避免迟到的 17 误删。
                self.summons.retired.insert(id);
            }
        }
    }

    /// 50B970 未置 +2CF8 的对象由 50BE20 发送 17，不生成频道击杀或等待通知 38。
    pub(super) fn finish_summons(&mut self) -> Result<()> {
        let mut spirit_removed = false;
        for m in &mut self.monsters {
            if !m.is_map_monster()
                && m.hp == 0
                && m.death_ready()
                && !m.acknowledged
                && m.master() == Some(self.roster.local)
            {
                if self.roster.members.iter().flatten().count() > 1 {
                    // 首帧已经发布的死亡状态不在淡出结束时重复发送。跨帧跳过时仍先发 05。
                    if let Some(p)=m.take_sacrifice_state(){self.summons.removed.push(ObjectMessage::State(p).message()?);}
                    if m.state_changed {
                        let state=ObjectMessage::State(m.state_packet()).message()?;
                        // 13 号状态可与 17h 同帧完成。此时 collect_peer 已跳过本体，
                        // 必须先发死亡状态，才能让观察席核对 7D2BBF、83BD1A 的退场 15h。
                        if (m.casillas.is_some() || m.luis_departure_limit().is_some()) && let Some(i)=self.summons.created.iter().position(|q|
                            q.opcode==dnf_protocol::peer::CREATE_PASSIVE_OBJECT &&
                            dnf_protocol::peer::PassiveObjectHeader::decode(&q.body).is_ok_and(|p|p.owner==Some(m.identity()))) {
                            self.summons.created.insert(i,state);
                        } else {self.summons.removed.push(state);}
                    }
                    if let Some(hp) = m.hp_change() {
                        self.summons.removed.push(hp.message());
                    }
                    self.summons
                        .removed
                        .push(ObjectMessage::Destroy(m.identity()).message()?);
                }
                m.acknowledged = true;
                spirit_removed |= m.fighting_spirit.is_some();
            }
        }
        // 本批只注销，无中途入场。连续的 549760(1) 仅第一次改变实际倍率。
        if spirit_removed { self.release_fighting_spirit(); }
        Ok(())
    }
}

impl Battle {
    /// 房间对象查找同时覆盖 MOB 和它实际发出的投掷物。席位只提供命名空间，不表示对象种类。
    pub fn has_object(&self, id: [u16; 2]) -> bool {
        self.summons.circles.iter().any(|c| c.id == id) || self.apcs.iter().any(|a|a.owns(id)) || self.monsters.iter().any(|m| {
            m.identity() == id || m.objects.has_inactive(id) || m.objects.instances.iter().any(|o| o.peer_id == Some(id))
        })
    }
    /// 93B820 和 944CEE 的直线投掷只接受当前 MOB 已声明的 OBJ 和 PTL。
    pub(super) fn receive_throw(
        &mut self,
        sender: u16,
        p: dnf_protocol::peer::PassiveObjectPacket,
        map: &CNRDMap,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|a| *a == Some(sender)) else {
            return Ok(false);
        };
        let [x, y, _] = p.motion.position;
        if sender == self.roster.local
            || p.identity[0] != passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || self.summons.retired.contains(&p.identity)
            || !(0..map.columns() as i32 * 16).contains(&x)
            || !(0..map.rows() as i32 * 12).contains(&y)
        {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            !m.is_map_monster() && m.identity() == p.owner && m.hp > 0 && m.master() == Some(sender)
        }) else {
            return Ok(false);
        };
        let State::Attack(i) = m.state else {
            return Ok(false);
        };
        // 该次攻击每个槽最多收到一次，不能用第一颗投掷物的标记屏蔽后续不同的运动包。
        let attack = m.attack_values();
        let mut selected = None;
        for (t, used) in m.data.skills[i].throws.iter().zip(&mut m.thrown) {
            if !*used && t.object.packet(p.owner, p.identity, p.motion.position, p.motion.right)? == p {
                selected = Some((t, used));
                break;
            }
        }
        let Some((t, used)) = selected else { return Ok(false) };
        let now = m.last.unwrap_or(m.animation.frame_start_ms);
        let o = t.object.fire(
            &mut m.objects,
            now,
            p.motion.position,
            p.motion.right,
            t.life,
            [0; 2],
        )?;
        o.inherit_monster(&attack);
        o.peer_id = Some(p.identity);
        *used = true;
        Ok(true)
    }
}

impl Monster {
    /// 原图怪物的本地投掷保持原路径，召唤者一侧只让实际控制者发射一次并分配公共实例号。
    pub(super) fn throw_at(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        i: usize,
        now: i32,
        frame: usize,
    ) -> Result<()> {
        let owner = self.identity();
        let slot = self.data.skills[i].index;
        let template=self.info.monster_index;
        if (template,slot)==(1094,4) && self.removed_equipment.contains(&9) {return Ok(())}
        let native = self.uses_particle_packet(i);
        let summon = !self.is_map_monster() || native;
        if summon && !party.controller {
            return Ok(());
        }
        let shot_right = if self.hunter_command().is_some() {
            let Some(right) = self.hunter_shot_direction(frame) else { return Ok(()) };
            right
        } else {
            self.right
        };
        // 83832C 只比较当前帧，跨过第六帧不会补发。
        let eye = native_rtti::hollow_eye(self.info.monster_index) && self.data.skills[i].index == 2;
        if eye && (frame != 6 || self.attack_motion.eye_seed.is_none()) {
            return Ok(());
        }
        // 8336A0 只在帧号等于 1 的首次回调抽取一次。833A50 低于 30 时追加两个角度。
        if zealot::believer(self.info.monster_index) && matches!(self.data.skills[i].index, 1 | 2) {
            if frame != 1 || self.thrown.first() == Some(&true) {
                return Ok(());
            }
            if matches!(self.info.monster_index, 50009 | 56414)
                && player.runtime.damage.random_value() % 100 >= 30
            {
                self.thrown.iter_mut().skip(1).for_each(|used| *used = true);
            }
        }
        // 7EF16E…7EF1C3 取 AI 目标当前 Y，空指针传零。两个 PTL 共享同一份取样。
        let missile = native_rtti::araclotho(template) && slot == 1;
        let lightning = if (template,slot)==(50081,2) {
            let Some(shot)=self.hidden_b_shot() else {return Ok(())};
            Some(shot)
        } else {None};
        let icicle = self.data.attack_motion.icicle_level;
        let parameter = if (template,slot)==(902,2) && let Some(data)=&self.data.summon_skill {data.fire_level()}
        else if let Some(level) = icicle {level} else if let Some((_,level))=lightning {level} else if eye {
            self.data.attack_motion.eye_level.context("missing zombie eye parameter")?
        } else if missile {
            player.objects.action_scene().iter().find(|a| Some(a.key) == self.control.target)
                .map_or(0, |a| a.position[1])
        } else if native_rtti::atlas(template) && slot == 2{self.data.magma.as_ref().unwrap().ints[1]} else if (template,slot)==(50034,0){self.data.magma.as_ref().unwrap().ints[0]} else { 0 };
        // 7EF140 的导弹使用动作首帧，其他记录延续 MOB 的严格大于帧号。
        let wave_ready=self.attack_motion.emitted!=0;
        let ready = |t: &Throw| if (template,slot)==(904,1){wave_ready}else{missile || frame > t.after_frame};
        if !self.data.skills[i].throws.iter().zip(&self.thrown)
            .any(|(t, used)| !used && ready(t)) {
            return Ok(());
        }
        if (template,slot)==(1032,2) {
            let chosen=player.runtime.damage.random_value() as usize%3;
            for (i,used) in self.thrown.iter_mut().enumerate() {*used=i!=chosen;}
        }
        let origin = self.position();
        let mut aim = None;
        if self.info.monster_index == 50062 {
            match slot {
                0 => {
                    // 84EE70 只抽一次，另外两组在当前动作内失效。
                    let group = (player.runtime.damage.random_value() % 3) as usize;
                    for (n, flag) in self.thrown.iter_mut().take(12).enumerate() {
                        *flag = n / 4 != group;
                    }
                }
                2 => {
                    // 84FED5 再检查一次目标。失效时使用进入攻击时存下的瞄准点。
                    let Some((key,angle,distance))=self.native.aim else{return Ok(())};
                    let bomb = &self.data.skills[i].throws[0].object;
                    let Some(me) = self.object_candidate() else {return Ok(())};
                    let subject = crate::action::Subject {
                        me, objects: player.objects.action_scene(), frame: frame as i32, master: me.master,
                        hit: None, removed: None, attacker: None,
                    };
                    aim = Some(if let Some(target) = subject.enemies().find(|a| a.key == key) {
                        bomb.aimed(origin, target.position, crate::global::motion::GetDistanceObject(origin, target.position, false))?
                    } else {
                        bomb.aimed_polar(angle, distance)?
                    });
                }
                _ => {}
            }
        }
        if template==900 && slot==6 {
            // 84A765..84A780 即使目标已失效也撤掉手中炸弹。
            self.attached.retain(|(a,_)| a.layer != 100);
            // 8486F0…8487F7 在触发帧重新确认目标，失效时同样消耗这次动作的触发位。
            let Some(t)=player.objects.action_scene().iter().find(|a|Some(a.key)==self.control.target && a.alive) else {
                self.thrown.fill(true);
                return Ok(());
            };
            let bomb=&self.data.skills[i].throws[0].object;
            aim=Some(bomb.aimed(origin,t.position,crate::global::motion::GetDistanceObject(origin,t.position, false))?);
        }
        if template==50004 && slot==3 {
            if let Some(t)=player.objects.action_scene().iter().find(|a|Some(a.key)==self.control.target && a.alive) {
                let bomb=&self.data.skills[i].throws[0].object;
                aim=Some(bomb.aimed(origin,t.position,crate::global::motion::GetDistanceObject(origin,t.position, false))?);
            }
        }
        // 7FFA53 在同批五枚投射物之后仅播放一次。
        if native_rtti::evil_eye(template) && slot == 2 && self.data.skills[i].throws.iter()
            .zip(&self.thrown).any(|(t, used)| !*used && ready(t)) {
            self.native.sounds.push("EYE_SHOT");
        }
        if template==900 && matches!(slot,3..=5) {self.native.sounds.push("THROW_STONE");}
        let attack = self.attack_values();
        for (t, used) in self.data.skills[i].throws.iter().zip(&mut self.thrown) {
            if *used || !ready(t) {
                continue;
            }
            // 84EAF0 按等帧回调，卡帧越过的批次不补发。
            if (matches!((template,slot),(50062,1)|(32|34|61124,1)) || t.object.definition.index==30003) && frame != t.after_frame + 1 {
                *used = true;
                continue;
            }
            let steel;
            let (object, yaw, right) = match &aim {
                _ if template==32 && slot==1=>{
                    let factor=100-player.runtime.damage.random_value()%20;
                    steel=t.object.with_speed(golem::bullet_speed(&t.object,factor));
                    (&steel,(player.runtime.damage.random_value()%71) as i16-35,self.right)
                }
                Some((obj, angle)) => (obj, *angle, true),
                None => (&t.object, t.yaw, t.direction(shot_right)),
            };
            let [x, y, z] = t.offset;
            let x = if eye && self.right { 40 } else if t.object.definition.index==30003 && shot_right {80} else { x };
            let p = lightning.map(|(pos,_)|pos).unwrap_or([
                origin[0] + if right { x } else { -x },
                origin[1] + y,
                origin[2] + z,
            ]);
            let o = object.fire_at_level(
                &mut self.objects,
                now,
                p,
                right,
                t.life,
                [i32::from(yaw), object.pitch()],
                if eye || lightning.is_some() || icicle.is_some() || t.object.definition.index==30360 { parameter } else { 0 },
            )?;
            if matches!(t.object.definition.index,30200|30110|30321) { o.set_factory_parameter(parameter); }
            let data=if let Some(skill)=&self.data.summon_skill {skill.apply_shot(o,self.summon.as_ref().and_then(|s|s.attack),now)?} else {vec![]};
            if eye { self.native.sounds.push("ZOMBIE_EYEPULL"); }
            o.inherit_monster(&attack);
            o.set_throw_creator(owner, self.control.target);
            if summon {
                let uid = allocate(player, &BTreeSet::new())?;
                let id = [passive_network(party.seat), uid];

                o.peer_id = Some(id);
                player.objects.summon_ids.insert(uid);
                self.objects.published.insert(id);
                party.summons.shots.insert(id);
                if !party.others.is_empty() {
                    let message = if native {
                        let packet = dnf_protocol::peer::PassiveObjectPacket {
                            owner,
                            identity: id,
                            secondary: [u16::MAX, 0],
                            index: t.object.definition.index.try_into()?,
                            parameter,
                            data,
                            motion: object.movement(p, right, yaw)?,
                        };
                        crate::global::projectile::SendCreatePassiveObjectPacketParticleInfo(&packet)?
                    } else {
                        ObjectMessage::Create(t.object.packet(owner, id, p, self.right)?)
                            .message()?
                    };
                    party.summons.created.push(message);
                }
            }
            *used = true;
            // 84A633…84A6A0 即使越过多帧，每次只派发一个已到期的三连投槽。
            if (template,slot)==(900,4) {break;}
        }
        if (template,slot)==(1094,4) && self.thrown.first()==Some(&true) {self.remove_equipment(&[9]);}
        Ok(())
    }
}

/// 833842 和 82E05E 抽取的顺序是速度 X、Y，方向 X、Y，最后取高度；16h 正文先放三个短整数。
pub(super) fn starfish_launch(mut random: impl FnMut(u32) -> u32) -> Vec<u8> {
    let x = 100 + random(200);
    let y = 50 + random(100);
    let direction = [1 - random(2) as u8, 3 - random(2) as u8];
    let height = 40 + random(60);
    let mut data = Vec::with_capacity(8);
    for v in [x, y, height] {
        data.extend((v as u16).to_le_bytes());
    }
    data.extend(direction);
    data
}

/// 同一份动作一参数交给 9458F0，校验时不要把攻击者的面向当作抛出方向。
pub(super) fn valid_starfish_launch(m: &SummonMonster) -> bool {
    let [a, b, c, d, e, f, x, y] = m.data[..] else {
        return false;
    };
    m.action == 1
        && (100..300).contains(&u16::from_le_bytes([a, b]))
        && (50..150).contains(&u16::from_le_bytes([c, d]))
        && (40..100).contains(&u16::from_le_bytes([e, f]))
        && x <= 1
        && (2..=3).contains(&y)
}

/// 9458F0、500BB0 和 500C50。缓存的三轴只有首个控制者推进，换主使用收到的运动基准。
fn launch(row: &SummonMonster, floating_height: i32, map_adjustment: i32) -> Result<Option<[MotionAxis; 3]>> {
    // 9458E8 查 +210 的浮空类型。地面怪物即使出生 Z 非零，也应消费跳跃参数。
    let requested = floating_height <= 0 && row.action == 1 && row.data.len() == 8;
    if floating_height > 0 || (row.position[2] <= 0 && !requested) {
        return Ok(None);
    }
    let mut physics = PhysicsControlState {
        axes: row.position.map(|v| MotionAxis {
            position: f32::from(v),
            velocity: 0.,
            acceleration: 0,
            acceleration_remaining_ms: 0,
        }),
        owner_attached: true,
        locally_controlled: true,
        synchronization_needed: 0,
    };
    // 500CC8 先通过 4C9380 取普通重力，500CE4 再按该加速度和出生高度计算初速。
    physics.set_acceleration(2, BASE_GRAVITY + map_adjustment)?;
    if requested {
        let read = |n: usize| i32::from(i16::from_le_bytes([row.data[n], row.data[n + 1]]));
        for axis in 0..2 {
            let direction = match row.data[6 + axis] {
                0 => MovementDirection::Left,
                1 => MovementDirection::Right,
                2 => MovementDirection::Up,
                3 => MovementDirection::Down,
                4 => MovementDirection::Stopped,
                _ => anyhow::bail!("invalid summon direction"),
            };
            let speed = read(axis * 2);
            let motion = MovementAxisParameters {
                straight_speed: speed,
                diagonal_speed: speed,
                acceleration: 0,
            }
            .resolve(direction, false, 1000);
            SetVelocity(&mut physics, axis, motion.velocity)?;
        }
        SetZVelocityByHeight(&mut physics, read(4))?;
    }
    Ok(Some(physics.axes))
}

impl Monster {
    /// 520B50 按公共轴积分并复用地图通行检查。落地后恢复通常的怪物决策，不在换主时重复起跳。
    pub(super) fn advance_launch(&mut self, map: &CNRDMap, dt: i32) -> Result<bool> {
        let Some(mut axes) = self.summon.as_ref().and_then(|s| s.launch) else {
            return Ok(false);
        };
        axes[2].advance(dt, None)?;
        self.position[2] = axes[2].position.max(0.);
        for (i, a) in axes[..2].iter_mut().enumerate() {
            let mut footprint = CollisionFootprint {
                position: self.position(),
                width: self.data.width[0],
                depth: self.data.width[1],
                team: self.team().into(),
                bounded_by_map: true,
            };
            a.advance(
                dt,
                Some(&mut |v| {
                    footprint.position[i] = v;
                    map.can_place_instance(&footprint, self.data.floating_height, &[], &self.passage)
                }),
            )?;
            self.position[i] = a.position;
        }
        let flying = axes[2].position > 0. || axes[2].velocity > 0.;
        self.summon.as_mut().unwrap().launch = flying.then_some(axes);
        Ok(flying)
    }
}

pub(super) struct Growth {
    pub(super) inherited: i16,
    pub(super) rates: Option<[f32; 4]>,
    pub(super) level: u8,
}

impl Growth {
    /// 502F70 按真实字段顺序应用两个倍率表。4C42F0 每次单独截断，不能合并成一次乘法。
    pub(super) fn apply(
        &self,
        doc: &Doc,
        values: &mut dnf_pvf::monster::BaseParameter,
    ) -> Result<()> {
        let mut scale = |index: usize, amount: i32, rate: f32| {
            let factor = (100.0 + amount as f32 * rate) / 100.0;
            values[index] =
                crate::numeric::truncate_i32(f64::from(values[index]) * f64::from(factor));
        };
        if let Some(rates) = self.rates {
            for (i, rate) in [7, 9, 5, 6].into_iter().zip(rates) {
                scale(i, self.inherited.into(), rate);
            }
        }
        if self.level > 0
            && let Some(rates) = doc.summon_skill_status_up_rate()?
        {
            for (i, rate) in [1, 2, 3, 4, 5, 6, 7, 8, 9, 10].into_iter().zip(rates) {
                scale(i, i32::from(self.level) - 1, rate);
            }
        }
        Ok(())
    }
}

impl Monster {
    /// 4A6830 逐次扩大搜索半径，复用 4A61A0 的轮廓与来源对象本身的通行足迹。
    pub(super) fn forward_summon_position(&self, map: &CNRDMap) -> Option<[i32; 3]> {
        let [x, y, _] = self.position();
        let point = [x + if self.right { 75 } else { -75 }, y];
        self.summon_position(map, point)
    }

    /// 4A6830 同时供朝向前方和施法者原地的召唤使用，保留相同的通行足迹。
    pub(super) fn summon_position(&self, map: &CNRDMap, point: [i32; 2]) -> Option<[i32; 3]> {
        let foot = self.footprint();
        (0..3)
            .find_map(|n| {
                crate::global::motion::SimpleMoveToNearMovablePos(point, 30 + n * 10, |a, b| {
                    IsMovablePosCollisionObject(
                        map,
                        &crate::world::CollisionFootprint {
                            position: [a, b, 0],
                            ..foot
                        },
                        self.data.floating_height,
                        &[],
                    )
                })
            })
            .map(|[a, b]| [a, b, 0])
    }

    /// 4FAB79 不以 HP 阻断已发生的回调；实例须尚未离场，派生类另查其声明和阶段。
    fn permits_monster_summon(&self, packet: &SummonPacket,basis:i32) -> bool {
        if self.zepplin.is_some() {return self.permits_zepplin_unload(packet);}
        if self.huntress.is_some(){return self.permits_huntress(packet);}
        if self.nugol.is_some(){return self.permits_larva(packet);}
        if self.bones.is_some() {return self.permits_tiger(packet,basis);}
        if self.cold.is_some() {return self.permits_toy(packet,basis);}
        if self.rebirth.is_some() || self.hakudo.is_some() || self.piper.is_some() {
            return self.permits_circle_summon(packet,basis);
        }
        if zealot::believer(self.info.monster_index) {return self.permits_zealot_summon(packet);}
        if self.info.monster_index == 252 { return self.permits_rukuku(packet,basis); }
        if self.data.attack_motion.king.is_some() { return self.permits_king_spawn(packet, basis); }
        if self.golem.is_some(){return self.permits_soul(packet);}
        if self.doll_master.is_some(){return self.permits_doll_golem(packet);}
        if native_rtti::goliath(self.info.monster_index) || native_rtti::dingo(self.info.monster_index) || matches!(self.info.monster_index, 17 | 60011 | 711 | 50068 | 50091 | 1010) {
            !self.acknowledged && self.permits_underfoot_summon(packet,basis)
        } else if self.data.vapor.is_some() {
            self.permits_vapor_summon(packet,basis)
        } else if self.hall().is_some() {
            self.permits_city_hall(packet)
        } else if self.data.seal.is_some() {
            !self.acknowledged && self.permits_seal(packet)
        } else if self.data.attack_motion.lotus.is_some() {
            self.permits_starfish(packet)
        } else if self.data.flower.is_some() {
            self.permits_flower_transformation(packet)
        } else {
            !self.acknowledged
        }
    }

    /// 51DB25 向被移除的怪物本体派发一次 +168。每端都生成房间效果，只有控制端发出召唤。
    fn on_removed(
        &mut self,
        scene: &mut crate::particle_scene::ParticleScene,
        player: &mut PlayerCharacter,
        local: u16,
        now: i32,
        requests: &mut Vec<SummonPacket>,
    ) -> Result<()> {
        self.vehicle_removed(scene, now)?;
        if self.zepplin.is_some() { self.remove_zepplin(scene, now); }
        if self.hall().is_some() {
            let count = self.city_hall_removed(scene, now)?;
            if self.master() == Some(local) {
                for _ in 0..count {
                    requests.push(self.city_hall_packet(player)?);
                }
            }
        }
        Ok(())
    }

    /// 退出攻击早于本体移除。若同帧发生，仍保留两次回调各自的随机数顺序。
    fn take_attack_summon(
        &mut self,
        player: &mut PlayerCharacter,
        local: u16,
        requests: &mut Vec<SummonPacket>,
    ) -> Result<()> {
        if let Some(p)=self.huntress.as_mut().and_then(|h|h.robot.take()) && self.master()==Some(local){
            requests.push(p);
        }
        if let Some(hall) = &mut self.native.hall
            && std::mem::take(&mut hall.leaving_attack)
            && self.master() == Some(local)
        {
            requests.push(self.city_hall_packet(player)?);
            self.reset_city_hall_interval(player);
        }
        Ok(())
    }
}

impl Battle {
    /// 在当前怪物表派发动作和退场回调，解除借用后再通过公共 4FAB70 创建和发送。
    pub fn resolve_monster_summons(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        scene: &mut crate::particle_scene::ParticleScene,
        now: i32,
    ) -> Result<()> {
        self.resolve_gunner_robot(pvf, map, player, now)?;
        self.resolve_apc_robots(pvf,map,player,now)?;
        self.resolve_air_units(pvf,map,player,now)?;
        self.resolve_fighting_spirit(pvf, map, player, now)?;
        self.resolve_lantern_runners(pvf,map,player,now)?;
        self.resolve_fighter_illusions(pvf, map, player, now)?;
        self.resolve_nen_flowers(pvf,map,player,now)?;
        self.resolve_rebirth_summons(pvf, map, player, now)?;
        self.resolve_growth(pvf, now)?;
        self.resolve_act_summons(pvf, map, player, now)?;
        self.advance_revival_actors(now)?;
        self.resolve_last_actions(pvf, map, player, now)?;
        self.resolve_native_object_summons(pvf,map,player,now)?;
        self.remove_rune_ghosts(player, now, map)?;
        self.resolve_flower_transformations(pvf,map,player,now)?;
        let local = self.local_actor();
        let mut requests = Vec::new();
        let mut defeated_teams=std::collections::BTreeSet::new();
        let mut removed_masters=Vec::new();
        let mut removed_spirits=Vec::new();
        let mut removed_indices=Vec::new();
        let mut divisions = Vec::new();
        let mut steel_removed=false;
        let mut boss_removed=false;
        let mut reveal = Vec::new();
        for m in &mut self.monsters {
            m.emit_golem_pieces(scene);
            if m.info.monster_index == 252 && m.master()==Some(local)
                && let Some(p)=m.take_rukuku(map,self.summon_basis,|n|(player.runtime.damage.random_value()%n) as i32)? {
                divisions.push(p);
            }
            if m.data.attack_motion.king.is_some() {
                m.take_king_spawns(map, self.summon_basis, player, m.master()==Some(local), &mut requests)?;
            }
            m.take_attack_summon(player, local, &mut requests)?;
            if m.take_removal() {
                removed_indices.push(m.info.monster_index);
                if cold_heart(m.info.monster_index) {m.remove_heart(scene,now);defeated_teams.insert(m.team());}
                if matches!(m.info.monster_index,602|603) {removed_spirits.push(m.info.monster_index);}
                if matches!(m.info.monster_index,50094|56109) {
                    removed_masters.push((m.info.monster_index,m.source()));
                }
                steel_removed|=m.data.darksteel.is_some();
                boss_removed |= IsBoss(m.info.monster_type);
                m.on_removed(scene, player, local, now, &mut requests)?;
                if let Some(copy) = m.lord_reveal() {
                    reveal.push((copy, m.position(), m.right));
                } else if m.lord.is_some() {
                    m.lord_removed(scene,player,now)?;
                    m.native.sounds.push("ZIEG_DIE_EFFECT");
                }
                if let Some(seat)=self.roster.members.iter().position(|v|*v==Some(local)){
                    m.remove_offering(player,local,seat as u8,now)?;
                }
            }
        }
        // 51DB25 将注销逐个通知给仍在场的观察对象，保留同帧的原先后顺序。
        if !removed_indices.is_empty() {
            for m in self.monsters.iter_mut().filter(|m|m.info.monster_index==1077) {
                for &id in &removed_indices {m.piper_removed(id);}
            }
        }
        for team in defeated_teams {self.team_defeat(team,player)?;}
        for id in removed_spirits {lower_spirit::notify(&mut self.monsters,id,false);}
        for (id, position, right) in reveal {
            self.reveal_lord_copy(id, position, right, player, now)?;
        }
        for (id,owner) in removed_masters {
            self.golem_master_removed(pvf,map,player,id,owner,scene,now)?;
        }
        if boss_removed {self.soldier_boss_removed(player,now);}
        if steel_removed {self.clear_darksteel_weight(player);self.remove_darksteel_scene();}
        for packet in divisions {
            self.create_rukuku(pvf,map,player,packet,now)?;
        }
        for packet in requests {
            self.summon(pvf, map, player, packet, now)?;
        }
        Ok(())
    }
}

#[cfg(test)]
include!("summon_test.rs");
