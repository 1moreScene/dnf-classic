/// 原 45BFE5 的武器旁路经实际装备来源收集器验收，护甲与装扮沿用同一字段消费者。
#[test]
fn noirpera_fighter_equipment_attack_pause_attribute()->Result<()> {
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=crate::test_archive()?;
    let evidence:serde_json::Value=serde_json::from_slice(&std::fs::read(root.join("docs/pvf-script/evidence/fighter-melee.json"))?)?;
    let actor=crate::jobs::player::PlayerCharacter::load_job(&pvf,1,[0.;3],0,0,60,2)?;
    for row in evidence["equipment_hit_pause"].as_array().context("missing native equipment rows")? {
        let mut ability=Ability::default();
        ability.values.insert("[attack speed]".into(),row["amount"].as_i64().unwrap() as i32);
        let mut bonuses=Bonuses::default();
        bonuses.add_equipment(&ability,row["slot"].as_u64().unwrap() as u8)?;
        let mut attributes=actor.runtime.attributes.clone();attributes.reset_values();
        bonuses.apply(&mut attributes)?;
        assert_eq!(attributes.attack_hit_pause_attribute,(row["result"].as_f64().unwrap() as f32),"{row}");
    }
    Ok(())
}

impl EquipmentRules {
    /// 测试共用实际部位、耐久和套装检查。只提供编号，所有属性从当前 EQU 读取。
    pub(crate) fn test_gear(
        &self,
        a: &Archive,
        catalog: &Catalog,
        job: u8,
        ids: &[u32],
    ) -> Result<EquipmentBonuses> {
        let mut items = Vec::new();
        for &id in ids {
            let e = catalog.get(id)?;
            items.push(EquippedItem {
                id,
                slot: e.slot,
                additional: 0,
                attribute: 0,
                durability: e.max_durability.unwrap_or(1).try_into()?,
                look: 0,
                enchant: 0,
                enhance_type: 0,
                enhance_value: 0,
                avatar_sockets: vec![],
            });
        }
        self.collect(a, catalog, job, &items)
    }
}
