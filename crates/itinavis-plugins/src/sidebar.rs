//! Optional, immutable sidebar registrations from active native modules.
use super::metadata::{Translations, local, valid_translations};
use super::{Plugin, Registry, dispatch, sdk};
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SidebarIcon {
    Import,
    Folder,
    List,
    Database,
    Terminal,
    Bookmark,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SidebarSection {
    pub id: String,
    title: Translations,
    pub icon: SidebarIcon,
    pub items: Vec<SidebarItem>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SidebarItem {
    pub id: String,
    title: Translations,
    pub menu: Option<String>,
    action: Option<String>,
    #[serde(default)]
    pub children: Vec<SidebarItem>,
}

impl Registry {
    pub fn sidebar_sections(&self) -> impl Iterator<Item = (Plugin, &SidebarSection)> {
        self.modules
            .iter()
            .filter(|(id, _)| self.active & id.bit() != 0)
            .flat_map(|(id, module)| module.sidebar.iter().map(move |section| (*id, section)))
    }
}

impl SidebarSection {
    pub fn title(&self, language: &str) -> &str {
        local(&self.title, language, &self.id)
    }
}

impl SidebarItem {
    pub fn title(&self, language: &str) -> &str {
        local(&self.title, language, &self.id)
    }

    /// Call a native leaf on a worker. Menu leaves go through the host's UI.
    pub fn invoke(&self, owner: Plugin) -> bool {
        self.action.as_ref().is_some_and(|action| {
            matches!(
                dispatch(owner, sdk::SIDEBAR_ACTION, sdk::symbol(action)),
                Ok(1)
            )
        })
    }
}

fn identifier(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn valid_items<'a>(
    items: &'a [SidebarItem],
    depth: usize,
    ids: &mut BTreeSet<&'a str>,
    supports: &impl Fn(&str) -> bool,
) -> bool {
    depth <= 8
        && !items.is_empty()
        && items.iter().all(|item| {
            identifier(&item.id)
                && ids.insert(&item.id)
                && !item.title.is_empty()
                && valid_translations(&item.title, 160)
                && match (&item.menu, &item.action, item.children.is_empty()) {
                    (Some(name), None, true) => identifier(name) && supports(name),
                    (None, Some(action), true) => identifier(action),
                    (None, None, false) => valid_items(&item.children, depth + 1, ids, supports),
                    _ => false,
                }
        })
}

pub(super) fn read(
    bytes: &[u8],
    supports: impl Fn(&str) -> bool,
) -> Result<Vec<SidebarSection>, &'static str> {
    let sections: Vec<SidebarSection> = serde_json::from_slice(bytes).map_err(|_| "invalid")?;
    let mut ids = BTreeSet::new();
    for section in &sections {
        if !identifier(&section.id)
            || !ids.insert(&section.id)
            || section.title.is_empty()
            || !valid_translations(&section.title, 160)
            || !valid_items(&section.items, 1, &mut BTreeSet::new(), &supports)
        {
            return Err("invalid");
        }
    }
    Ok(sections)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sidebar_accepts_localized_trees_and_native_lists() {
        let sections = read(
            include_bytes!("../../../plugins/import-plugin/sidebar.json"),
            |name| matches!(name, "Import" | "ImportXml" | "Undo"),
        )
        .unwrap();
        assert_eq!(sections[0].title("ru-RU"), "Импорт");
        assert_eq!(
            sections[0].items[0].children[1].title("de"),
            "Servers from XML…"
        );
        let list = br#"[{"id":"jobs","title":{"en":"Jobs"},"icon":"list","items":[{"id":"run","title":{"en":"Run"},"action":"start"}]}]"#;
        assert_eq!(
            read(list, |_| false).unwrap()[0].items[0].action.as_deref(),
            Some("start")
        );
    }

    #[test]
    fn sidebar_rejects_ambiguous_or_unsupported_registrations() {
        let leaf = json!({"id":"a","title":{"en":"A"},"menu":"Import"});
        let group =
            |id: &str, children| json!({"id":id,"title":{"en":"Group"},"children":children});
        let section =
            |items| json!({"id":"tools","title":{"en":"Tools"},"icon":"list","items":items});
        let check = |value: serde_json::Value| {
            read(value.to_string().as_bytes(), |name| name == "Import").is_err()
        };
        let valid = section(vec![leaf.clone()]);
        assert!(check(json!([valid, valid])));
        assert!(check(json!([section(vec![
            leaf.clone(),
            group("b", vec![leaf.clone()])
        ])])));
        let mut deep = leaf.clone();
        for index in 0..8 {
            deep = group(&index.to_string(), vec![deep]);
        }
        assert!(check(json!([section(vec![deep])])));
        for (key, value) in [
            ("id", json!("a:b")),
            ("title", json!({})),
            ("action", json!("x")),
            ("menu", json!("Other")),
            ("children", json!([leaf])),
        ] {
            let mut item = leaf.clone();
            item[key] = value;
            assert!(check(json!([section(vec![item])])));
        }
    }
}
