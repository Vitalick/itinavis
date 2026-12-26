use super::*;

impl SystemIcons for NativeIcons {
    const NETWORK_DETAILS: bool = true;

    fn start() -> Self {
        Self {
            _shell: drives::shell::Apartment::new(),
        }
    }

    fn path_key(path: &Path, folder: bool) -> IconKey {
        use std::path::{Component, Prefix};
        // No UNC, device paths or shell namespace lookups for network objects.
        if !matches!(path.components().next(), Some(Component::Prefix(p))
                if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return IconKey::by_type(path, folder);
        }
        // Most Windows types share a single association. Only containers,
        // programs and shortcuts need to be resolved by their actual path.
        if !folder
            && !path.extension().is_some_and(|ext| {
                [
                    "exe",
                    "lnk",
                    "url",
                    "ico",
                    "cur",
                    "ani",
                    "scr",
                    "msc",
                    "appref-ms",
                ]
                .iter()
                .any(|suffix| ext.eq_ignore_ascii_case(suffix))
            })
        {
            return IconKey::by_type(path, false);
        }
        IconKey::Local(path.to_owned(), folder)
    }

    fn load(&self, key: &IconKey, edge: u32) -> Loaded {
        drives::shell::load(key, edge)
    }

    fn resize_drag_icon(icon: &Arc<RenderImage>, size: u32, edge: u32) -> Loaded {
        drives::shell::resize_icon(icon, size, edge)
    }

    fn stock_drag_icon(paths: &gpui_kit::FileDragPaths, edge: u32) -> Loaded {
        drives::shell::stock_icon(paths, edge)
    }
}
