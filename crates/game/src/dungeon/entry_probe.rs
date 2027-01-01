//! 离屏测试的直达入口，仅在 probe 特性启用，正式频道不调用。
use super::*;

impl DungeonEntry {
    /// 离线探针只装入指定的特殊副本声明，不改选图资格、材料或在线角色。
    pub fn probe_special(pvf: &Archive, level: u8, selection: SelectDungeon) -> Result<Self> {
        let script = DungeonScript::load(pvf, selection.dungeon_index.into())?;
        if script.normal_entry() || script.power_entry() {
            return Self::from_selection(pvf, level, selection);
        }
        Ok(Self {
            tower: tower::DeathTower::load(&script)?,
            dungeon: Some((selection, script)),
            selected_difficulty: None,
            destroy_remaining: Vec::new(),
            phase: EntryPhase::Selecting,
            layout: None,
            room: None,
            visited: BTreeMap::new(),
        })
    }

    /// 未登记 WDM 的独立 DGN 只验证起始格，不凭普通房的指定表推断首领候选。
    pub fn probe_start(
        &mut self,
        maps: &MapCatalog,
        info: DungeonInfo,
        pos: [u8; 2],
    ) -> Result<()> {
        let script = self.script();
        let maze = script
            .mazes
            .get(usize::from(info.maze_index))
            .context("missing maze")?;
        let choices = maps.initial_maps(&info, maze, pos.map(i32::from))?;
        ensure!(!choices.is_empty(), "missing initial MAP");
        self.destroy_remaining = Self::destruction_targets(maze)?;
        self.layout = Some(DungeonLayout {
            dummy: None,
            info,
            starts: vec![(pos, choices.clone())],
            rooms: vec![layout::RoomChoice {
                position: pos,
                maps: choices,
                exits: Vec::new(),
            }],
            quest_rooms: Vec::new(),
        });
        self.phase = EntryPhase::AwaitingMap;
        Ok(())
    }

    /// 战场及塔没有普通起始格，测试只装入登记的战场或第一层，出生矩形取 MAP 第一组。
    pub fn probe_first_floor(
        &mut self,
        pvf: &Archive,
        maps: &MapCatalog,
        start: StartMap,
    ) -> Result<()> {
        let (selection, script) = self.dungeon.as_ref().context("missing dungeon")?;
        let id = selection.dungeon_index;
        let map_index = match script.tower_maps.first() {
            Some(&[_, n]) => n.try_into()?,
            None => maps.war_map(id, script)?.context("missing war map")?,
        };
        ensure!(
            matches!(&start.info, MapInfo::Create(m) if m.map_index == map_index),
            "wrong start"
        );
        let area = maps.maps.get(&map_index).context("missing area")?;
        let spawn = area.map.pvp_start_area.context("missing start area")?;
        let mut monster_difficulty = battle::MonsterDifficulty::new(script, 0)?;
        monster_difficulty.dungeon_index = Some(id);
        self.room = Some(Room {
            shadow_type: Default::default(),
            monster_difficulty,
            start,
            map_index,
            gates: vec![],
            collision: CNRDMap::load(pvf, &area.path, &area.map)?,
            start_area: Some(spawn[..4].try_into()?),
        });
        self.phase = EntryPhase::Loading;
        Ok(())
    }
}
