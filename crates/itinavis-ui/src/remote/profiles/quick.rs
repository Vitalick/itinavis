use super::*;

impl Workspace {
    pub(in crate::remote) fn save_quick_profile(
        &self,
        profile: &mut Profile,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let path =
            settings::config_file("ssh-profiles.json").map_err(|_| "ssh.profile.read_error")?;
        let current = catalog::load(&path).map_err(|_| "ssh.profile.read_error")?;
        let mut next = current.clone();
        profile.id = next.new_id();
        let base = format!("{}@{}", profile.user, profile.host);
        profile.name = base.clone();
        let mut n = 1;
        while next
            .profiles
            .iter()
            .any(|p| p.group.is_empty() && p.name.eq_ignore_ascii_case(&profile.name))
        {
            profile.name = format!("{base} ({n})");
            n += 1;
        }
        next.save_profile(profile.clone())?;
        let store = self.server_store.0.get().cloned();
        if store.as_ref().is_some_and(|s| s.read(cx).busy) {
            return Err("ssh.profile.conflict");
        }
        let saved = catalog::save_change(&path, &current, next, false)?;
        if let Some(store) = store {
            store.update(cx, |s, cx| {
                s.replace_data(saved, cx);
                cx.notify();
            });
        }
        Ok(())
    }
}
