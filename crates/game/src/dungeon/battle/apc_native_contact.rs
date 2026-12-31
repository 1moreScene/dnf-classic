//! 玩家和 APC 更新产生的 4FAF50 在同一帧交给地图怪物，不重新运行通常 ANI 碰撞。
use crate::global::object::IsMyControlObject;
use super::*;
use crate::action::Key;

impl Battle {
    /// 7079C0 的逐项调用在通常 ANI 判交之前。按已选顺序消费，不能由地图怪物数组改变施放顺序。
    pub(super) fn resolve_ordered_monster_contacts(
        &mut self, player: &mut PlayerCharacter, others: &[&PlayerCharacter], seat: u8, now: i32,
    ) -> Result<()> {
        let queue = player.objects.instances.iter().enumerate()
            .filter(|(_, o)| o.ordered_contacts())
            .flat_map(|(source, o)| o.native_contact_targets().filter_map(move |key| match key {
                Key::Monster(id) => Some((source, id)),
                _ => None,
            })).collect::<Vec<_>>();
        for (source, id) in queue {
            let team = player.runtime.combat_team();
            let participating = player.runtime.regeneration_scene.pvp_elapsed_ms.is_none()
                || player.runtime.pvp_group.is_some();
            let Some(index) = self.monsters.iter().position(|m| m.identity() == id && m.active()
                && m.hp > 0 && !m.acknowledged && !player.runtime.hp.dead && participating
                && !m.lord_copy() && m.enemy_of_character(player, team))
            else {
                let o = &mut player.objects.instances[source];
                o.take_native_contact_for(Key::Monster(id));
                o.finish_native_contact_attempt()?;
                continue;
            };
            let (before, rest) = self.monsters.split_at_mut(index);
            let (m, after) = rest.split_first_mut().unwrap();
            let mut party = PartyFrame {
                map_targets: &self.map_targets,
                controller: m.master() == Some(self.roster.local),
                others, seat, winds: &mut self.winds, summons: &mut self.summons,
                before, after, monster_hit: None,
                player_object_count: player.objects.instances.len(), projectile_count: 0,
                target_hit: &mut self.target_hit, equipment_hits: &mut self.equipment_hits,
                hits: &mut self.hits, score: &mut self.score,
            };
            m.attacked_by(player, &self.rules, now, &mut self.effects, &mut party, Some(source))?;
        }
        Ok(())
    }

    /// 68E780的同步调用不能等到下一帧；仅取真实排队的手动来源，保留原13、六回调和APC命中事件。
    pub(super) fn resolve_apc_native_monster_contacts(&mut self,player:&mut PlayerCharacter,
        others:&[&PlayerCharacter],now:i32)->Result<()> {
        let seat=self.roster.members.iter().position(|a|*a==Some(self.roster.local)).context("missing native APC seat")? as u8;
        for i in 0..self.monsters.len() {
            let (before,rest)=self.monsters.split_at_mut(i);let (monster,after)=rest.split_first_mut().unwrap();
            let key=Key::Monster(monster.identity());
            let mut party=PartyFrame{map_targets:&self.map_targets,controller:monster.master()==Some(self.roster.local),others,seat,
                winds:&mut self.winds,summons:&mut self.summons,before,after,monster_hit:None,
                player_object_count:player.objects.instances.len(),projectile_count:0,target_hit:&mut self.target_hit,
                equipment_hits:&mut self.equipment_hits,hits:&mut self.hits,score:&mut self.score};
            for actor in &mut self.apcs {
                if !IsMyControlObject(&actor.player.runtime) {
                    continue;
                }
                let sources = actor
                    .player
                    .objects
                    .instances
                    .iter()
                    .enumerate()
                    .filter_map(|(i, o)| o.has_native_contact_for(key).then_some(i))
                    .collect::<Vec<_>>();
                for source in sources {
                    if actor.acknowledged || actor.unsummoning() || actor.player.runtime.hp.dead || monster.hp<=0
                        || monster.acknowledged || !monster.active() || !monster.enemy_of_character(&actor.player,actor.team) {
                        let object=&mut actor.player.objects.instances[source];object.take_native_contact_for(key);object.finish_native_contact_attempt()?;continue;
                    }
                    let previous=actor.player.runtime.hp.value;
                    let cursor=actor.player.objects.instances[source].contact_message_cursor();
                    let hits=party.hits.len();
                    let struck=monster.attacked_by(&mut actor.player,&self.rules,now,&mut self.effects,&mut party,Some(source))?;
                    if party.hits.len()>hits {
                        actor.player.objects.defer_contact_notifications(source,cursor);
                    }
                    if struck {
                        actor.monster_event(monster,previous,false,now)?;
                    }
                }
            }
        }
        // 目标已从活动表移除时，原+168会释放引用；无效调用不阻止终跳来源执行同帧销毁。
        let present=self.monsters.iter().map(|m|Key::Monster(m.identity())).collect::<Vec<_>>();
        for actor in &mut self.apcs {for object in &mut actor.player.objects.instances {
            let lost=object.native_contact_targets().filter(|k|matches!(k,Key::Monster(_)) && !present.contains(k)).collect::<Vec<_>>();
            for target in lost {object.take_native_contact_for(target);object.finish_native_contact_attempt()?;}
        }}
        Ok(())
    }
}
