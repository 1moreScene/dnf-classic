impl Assets {
    /// 仅在离线复查中读取本机原包。不同包的同名异文拒绝自动选用。
    pub(crate) fn audit_sources(&mut self, root: &Path) -> Result<()> {
        let mut extra = BTreeMap::<String, ImageLocation>::new();
        let mut conflicts = std::collections::BTreeSet::new();
        for file in fs::read_dir(root)? {
            let file = file?;
            let name = file.file_name().to_string_lossy().to_ascii_lowercase();
            if !(name.starts_with("sprite_map") || name.starts_with("sprite_monster_ranjerus")) || !name.ends_with(".npk") {
                continue;
            }
            #[cfg(windows)]
            let mut archive = Archive::open(file.path())?;
            // 非 Windows 的素材缓存持有字节快照，复查也用同一份快照计算摘要并延迟读取。
            #[cfg(not(windows))]
            let mut archive = PackageArchive::new(
                std::io::Cursor::new(dnf_pvf::FileBytes::open(file.path())?),
                &dnf_npk::FILENAME_KEY,
                Default::default(),
            )?;
            for i in 0..archive.entries().len() {
                let path = normalize(&archive.entries()[i].path);
                if self.image_sources.contains_key(&path) || !path.ends_with(".img") {
                    continue;
                }
                let sha256 = Sha256::digest(archive.read_entry(i)?).into();
                if let Some(old) = extra.insert(
                    path.clone(),
                    ImageLocation {
                        package: file.path(),
                        entry: i,
                        sha256,
                    },
                ) && old.sha256 != sha256
                {
                    conflicts.insert(path);
                }
            }
            self.packages.insert(file.path(), archive);
        }
        extra.retain(|k, _| !conflicts.contains(k));
        self.image_sources.extend(extra);
        Ok(())
    }
}
