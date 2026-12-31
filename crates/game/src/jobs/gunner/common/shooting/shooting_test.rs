/// 原独立弹安装的十八组输入覆盖两性、三级原参数与既有倍率/贯穿/暴击，不归零初值。
#[test]
fn noirpera_apc_headshot_parameters()->Result<()> {
    use super::super::player::PlayerCharacter;
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=crate::test_archive()?;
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
    let pvf = crate::test_archive()?;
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
