//! Freedesktop lookup runs on the icon worker. Only opted-in local launcher
//! entries can supply a theme icon name. Never execute them or follow icon paths.
use super::IconKey;
use image::RgbaImage;
use resvg::{tiny_skia, usvg};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    env, fs,
    io::Read,
    path::{Component, Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

static GENERATION: AtomicUsize = AtomicUsize::new(0);

impl super::SystemIcons for super::NativeIcons {
    fn start() -> Self {
        Self {}
    }
    fn path_key(path: &Path, folder: bool) -> IconKey {
        if folder
            || path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("desktop"))
        {
            IconKey::Local(path.to_owned(), folder)
        } else {
            IconKey::by_type(path, false)
        }
    }
    fn load(&self, key: &IconKey, edge: u32) -> super::Loaded {
        load(key, edge).map(super::render_rgba)
    }
    fn invalidate() {
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
}

pub(super) fn load(key: &IconKey, edge: u32) -> Option<RgbaImage> {
    thread_local! {
        static DESKTOP: RefCell<Option<(usize, Instant, Desktop)>> = const { RefCell::new(None) };
    }
    DESKTOP.with_borrow_mut(|slot| {
        let version = GENERATION.load(Ordering::Relaxed);
        if slot.as_ref().is_none_or(|(old, time, _)| {
            *old != version || time.elapsed() >= super::REFRESH_INTERVAL
        }) {
            *slot = Some((version, Instant::now(), Desktop::discover()));
        }
        slot.as_ref()?.2.icon(key, edge)
    })
}

fn launcher_icon(path: &Path) -> Option<String> {
    if !path.extension()?.eq_ignore_ascii_case("desktop")
        || !path.symlink_metadata().ok()?.is_file()
    {
        return None;
    }
    let mut text = String::new();
    fs::File::open(path)
        .ok()?
        .take(65536)
        .read_to_string(&mut text)
        .ok()?;
    let mut header = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            header = line == "[Desktop Entry]";
        } else if header && let Some(icon) = line.strip_prefix("Icon=") {
            let name = icon.trim();
            return (!name.is_empty()
                && name.len() < 256
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.')))
            .then(|| name.to_owned());
        }
    }
    None
}

#[derive(Default)]
struct Desktop {
    themes: Vec<Vec<Directory>>,
    folders: HashMap<PathBuf, &'static str>,
    extensions: HashMap<String, (u16, String)>,
    types: HashMap<String, String>,
    generic: HashMap<String, String>,
}

struct Directory {
    path: PathBuf,
    min: u32,
    max: u32,
}

fn setting<'a>(block: &'a str, key: &str) -> Option<&'a str> {
    block.lines().find_map(|line| {
        let (name, value) = line.split_once('=')?;
        (name.trim() == key)
            .then(|| value.trim().trim_matches('"'))
            .filter(|v| !v.is_empty())
    })
}

fn current_theme() -> String {
    let desktop = env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let config = dirs::config_dir();
    if desktop.contains("kde") {
        if let Some(base) = &config
            && let Ok(text) = fs::read_to_string(base.join("kdeglobals"))
            && let Some(block) = text.split("[Icons]").nth(1)
            && let Some(name) = setting(block.split('[').next().unwrap_or_default(), "Theme")
        {
            return name.into();
        }
        return "breeze".into();
    }
    if !desktop.contains("gnome")
        && let Some(base) = config
    {
        for file in ["gtk-4.0/settings.ini", "gtk-3.0/settings.ini"] {
            if let Ok(text) = fs::read_to_string(base.join(file))
                && let Some(name) = setting(&text, "gtk-icon-theme-name")
            {
                return name.into();
            }
        }
    }
    // At most one settings query per process, without initialising GTK or
    // opening a second display connection on the file browser's worker.
    let mut query = Command::new("/usr/bin/gsettings");
    if desktop.contains("xfce") {
        query = Command::new("/usr/bin/xfconf-query");
        query.args(["-c", "xsettings", "-p", "/Net/IconThemeName"]);
    } else {
        let schema = if desktop.contains("cinnamon") {
            "org.cinnamon.desktop.interface"
        } else if desktop.contains("mate") {
            "org.mate.interface"
        } else {
            "org.gnome.desktop.interface"
        };
        query.args(["get", schema, "icon-theme"]);
    }
    query
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().trim_matches('\'').to_owned())
        .unwrap_or_else(|| "Adwaita".into())
}

impl Desktop {
    fn discover() -> Self {
        let mut desktop = Self::default();
        for (dir, name) in [
            (dirs::desktop_dir(), "user-desktop"),
            (dirs::download_dir(), "folder-download"),
            (dirs::document_dir(), "folder-documents"),
            (dirs::picture_dir(), "folder-pictures"),
            (dirs::audio_dir(), "folder-music"),
            (dirs::video_dir(), "folder-videos"),
            (dirs::public_dir(), "folder-publicshare"),
            (dirs::template_dir(), "folder-templates"),
            (dirs::home_dir(), "user-home"),
        ] {
            if let Some(dir) = dir {
                desktop.folders.insert(dir, name);
            }
        }
        let data = env::var_os("XDG_DATA_DIRS")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        let mut roots: Vec<_> = dirs::home_dir()
            .map(|p| p.join(".icons"))
            .into_iter()
            .collect();
        for root in dirs::data_dir()
            .into_iter()
            .chain(env::split_paths(&data))
            .filter(|p| p.is_absolute())
        {
            desktop.mime_database(&root.join("mime"));
            roots.push(root.join("icons"));
        }
        let mut seen = HashSet::new();
        for name in [current_theme().as_str(), "hicolor", "Adwaita"] {
            desktop.theme(name, &roots, &mut seen);
        }
        desktop.themes.push(vec![Directory {
            path: "/usr/share/pixmaps".into(),
            min: 1,
            max: u32::MAX,
        }]);
        desktop
    }

    fn mime_database(&mut self, root: &Path) {
        if let Ok(text) = fs::read_to_string(root.join("globs2")) {
            for line in text.lines() {
                let mut fields = line.split(':');
                if let Some(weight) = fields.next().and_then(|w| w.parse().ok())
                    && let Some(mime) = fields.next()
                    && let Some(ext) = fields.next().and_then(|p| p.strip_prefix("*."))
                    && !ext.contains(['*', '?', '['])
                    && fields.next() != Some("cs")
                {
                    let value = self.extensions.entry(ext.to_ascii_lowercase()).or_default();
                    if weight > value.0 {
                        *value = (weight, mime.to_owned());
                    }
                }
            }
        }
        for (file, names) in [
            ("icons", &mut self.types),
            ("generic-icons", &mut self.generic),
        ] {
            if let Ok(text) = fs::read_to_string(root.join(file)) {
                for (mime, name) in text.lines().filter_map(|line| line.split_once(':')) {
                    names.entry(mime.into()).or_insert_with(|| name.into());
                }
            }
        }
    }

    fn theme(&mut self, name: &str, roots: &[PathBuf], seen: &mut HashSet<String>) {
        if name.is_empty()
            || name.contains('/')
            || matches!(name, "." | "..")
            || seen.len() >= 32
            || !seen.insert(name.to_owned())
        {
            return;
        }
        let paths: Vec<_> = roots.iter().map(|p| p.join(name)).collect();
        let Some(index) = paths
            .iter()
            .find_map(|dir| fs::read_to_string(dir.join("index.theme")).ok())
        else {
            return;
        };
        let mut dirs = Vec::new();
        for section in index.split("\n[") {
            let Some((sub, block)) = section.split_once(']') else {
                continue;
            };
            if !sub
                .split('/')
                .any(|p| matches!(p, "places" | "mimetypes" | "devices"))
                && !matches!(
                    setting(block, "Context"),
                    Some("Places" | "MimeTypes" | "Devices")
                )
            {
                continue;
            }
            if !Path::new(sub)
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
            {
                continue;
            }
            let number = |key| setting(block, key).and_then(|s| s.parse::<u32>().ok());
            let Some(size) = number("Size") else { continue };
            let scale = number("Scale").unwrap_or(1);
            for path in paths.iter().map(|p| p.join(sub)).filter(|p| p.is_dir()) {
                dirs.push(Directory {
                    path,
                    min: number("MinSize").unwrap_or(size).saturating_mul(scale),
                    max: number("MaxSize").unwrap_or(size).saturating_mul(scale),
                });
            }
        }
        self.themes.push(dirs);
        if let Some(parents) = setting(&index, "Inherits") {
            for parent in parents.split(',') {
                self.theme(parent.trim(), roots, seen);
            }
        }
    }

    fn mime(&self, ext: &str) -> Option<&str> {
        self.extensions
            .get(ext)
            .map(|(_, m)| m.as_str())
            .or_else(|| mime_guess::from_ext(ext).first_raw())
    }

    fn icon(&self, key: &IconKey, edge: u32) -> Option<RgbaImage> {
        // Ordinary directories and unknown extensions use the shared
        // fallback key in FileIcon. Don't decode a fresh copy for each path.
        if let IconKey::Local(path, true) = key
            && !self.folders.contains_key(path)
        {
            return None;
        }
        let mut dirs = Vec::new();
        for theme in &self.themes {
            let start = dirs.len();
            dirs.extend(theme);
            dirs[start..].sort_by_key(|dir: &&Directory| {
                dir.min
                    .saturating_sub(edge)
                    .max(edge.saturating_sub(dir.max))
            });
        }
        let lookup = |name: &str| {
            if name.contains('/') {
                return None;
            }
            let png = format!("{name}.png");
            let svg = format!("{name}.svg");
            dirs.iter().find_map(|dir| {
                render(&dir.path.join(&png), edge).or_else(|| render(&dir.path.join(&svg), edge))
            })
        };
        let ext = match key {
            IconKey::Local(path, false) => {
                if let Some(name) = launcher_icon(path)
                    && let Some(icon) = lookup(&name)
                {
                    return Some(icon);
                }
                path.extension().unwrap_or_default()
            }
            IconKey::Network(_) => return None,
            IconKey::File(ext) => ext.as_os_str(),
            IconKey::Local(path, true) => return lookup(self.folders.get(path)?),
            IconKey::Folder => return lookup("folder").or_else(|| lookup("inode-directory")),
        }
        .to_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
        if ext.is_empty() {
            return lookup("application-octet-stream").or_else(|| lookup("text-x-generic"));
        }
        let mime = self.mime(&ext)?;
        self.types
            .get(mime)
            .and_then(|name| lookup(name))
            .or_else(|| lookup(&mime.replace('/', "-")))
            .or_else(|| self.generic.get(mime).and_then(|name| lookup(name)))
            .or_else(|| lookup(&format!("{}-x-generic", mime.split('/').next()?)))
    }
}

fn render(path: &Path, edge: u32) -> Option<RgbaImage> {
    let size = fs::metadata(path).ok()?;
    if !size.is_file() || size.len() > 4 * 1024 * 1024 {
        return None;
    }
    let data = fs::read(path).ok()?;
    if path.extension()? == "png" {
        let mut reader =
            image::ImageReader::with_format(std::io::Cursor::new(data), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(2048);
        limits.max_image_height = Some(2048);
        reader.limits(limits);
        return Some(
            reader
                .decode()
                .ok()?
                .resize_exact(edge, edge, image::imageops::FilterType::Lanczos3)
                .into_rgba8(),
        );
    }
    let mut options = usvg::Options::default();
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    let svg = usvg::Tree::from_str(std::str::from_utf8(&data).ok()?, &options).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(edge, edge)?;
    let scale = edge as f32 / svg.size().width().max(svg.size().height());
    resvg::render(
        &svg,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let mut output = RgbaImage::new(edge, edge);
    for (target, pixel) in output.pixels_mut().zip(pixmap.pixels()) {
        let p = pixel.demultiply();
        *target = image::Rgba([p.red(), p.green(), p.blue(), p.alpha()]);
    }
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launchers_only_contribute_theme_names_from_the_main_section() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("app.desktop");
        fs::write(&path, "[Desktop Entry]\nIcon=my-app\n[Other]\nIcon=other\n").unwrap();
        assert_eq!(launcher_icon(&path).as_deref(), Some("my-app"));
        for contents in [
            "[Desktop Entry]\nIcon=../bad",
            "[Other]\nIcon=bad",
            "Icon=bad",
        ] {
            fs::write(&path, contents).unwrap();
            assert!(launcher_icon(&path).is_none());
        }
    }

    #[test]
    fn special_directories_inheritance_and_high_dpi_png() {
        let base = tempfile::tempdir().unwrap();
        let child = base.path().join("child");
        let parent = base.path().join("parent");
        fs::create_dir_all(child.join("16/places")).unwrap();
        fs::create_dir_all(child.join("32/places")).unwrap();
        fs::create_dir_all(parent.join("16/places")).unwrap();
        let index =
            "[Icon Theme]\nInherits=parent\n[16/places]\nSize=16\n[32/places]\nSize=16\nScale=2\n";
        fs::write(child.join("index.theme"), index).unwrap();
        fs::write(parent.join("index.theme"), index).unwrap();
        for (dir, icon, red) in [
            (&child, "16/places/folder", 10),
            (&child, "32/places/folder", 20),
            (&parent, "16/places/folder-download", 30),
        ] {
            RgbaImage::from_pixel(1, 1, image::Rgba([red, 0, 0, 255]))
                .save(dir.join(format!("{icon}.png")))
                .unwrap();
        }
        let mut desktop = Desktop::default();
        desktop.theme("child", &[base.path().into()], &mut HashSet::new());
        desktop
            .folders
            .insert("/downloads".into(), "folder-download");
        let folder = IconKey::Local("/downloads".into(), true);
        assert_eq!(desktop.icon(&folder, 16).unwrap()[(0, 0)][0], 30);
        assert!(
            desktop
                .icon(&IconKey::Local("/other".into(), true), 16)
                .is_none()
        );
        assert_eq!(desktop.icon(&IconKey::Folder, 16).unwrap()[(0, 0)][0], 10);
        assert_eq!(desktop.icon(&IconKey::Folder, 32).unwrap()[(0, 0)][0], 20);
    }

    #[test]
    fn common_globs_and_mime_defaults() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("globs2"),
            "# generated by update-mime-database
50:text/x-python:*.py
50:application/pdf:*.pdf
50:image/jpeg:*.jpg
50:application/zip:*.zip
50:text/x-c++src:*.cpp
50:application/x-shellscript:*.sh\n",
        )
        .unwrap();
        let mut desktop = Desktop::default();
        desktop.mime_database(dir.path());
        for (ext, expected) in [
            ("py", "text/x-python"),
            ("pdf", "application/pdf"),
            ("jpg", "image/jpeg"),
            ("zip", "application/zip"),
            ("cpp", "text/x-c++src"),
            ("sh", "application/x-shellscript"),
            ("png", "image/png"),
        ] {
            assert_eq!(desktop.mime(ext), Some(expected));
        }
        assert_eq!(desktop.mime("unregistered-itinavis-extension"), None);
    }

    #[test]
    fn mime_rules_apply_to_local_and_remote_files_without_reading_documents() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path();
        fs::write(
            dir.join("globs2"),
            "55:application/alt:*.txt\n10:text/plain:*.txt",
        )
        .unwrap();
        fs::write(dir.join("icons"), "application/alt:my-doc").unwrap();
        fs::write(dir.join("generic-icons"), "image/png:my-doc").unwrap();
        fs::write(
            dir.join("my-doc.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">
                <rect width="8" height="8" fill="red" opacity=".5"/>
            </svg>"#,
        )
        .unwrap();
        let mut desktop = Desktop::default();
        desktop.mime_database(dir);
        desktop.themes.push(vec![Directory {
            path: dir.into(),
            min: 8,
            max: 32,
        }]);
        for key in [
            IconKey::Local("absent.txt".into(), false),
            IconKey::File("TXT".into()),
            IconKey::File("png".into()),
        ] {
            let icon = desktop.icon(&key, 24).unwrap();
            assert_eq!(icon.dimensions(), (24, 24));
            let p = icon[(12, 12)];
            assert_eq!(p[0], 255);
            assert!((127..=128).contains(&p[3]));
        }
    }
}
