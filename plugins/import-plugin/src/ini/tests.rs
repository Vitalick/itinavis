use super::*;
use std::fs;

#[test]
fn legacy_text_and_per_display_settings_do_not_touch_other_sources() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("legacy.ini");
    let source = r#"[coNfigURation]
DirBrackets=3
ShowHiddenSystem=2
ShowParentDirInRoot=1
[Layout]
DriveBar1=0
DriveBar2=1
DirectoryTabs=1
[Colors]
MarkColor=$AA1100
BackColor=-1
[AllResolutions]
FontName=Тест
FontWeight=700
Fontsize=9
[1920x1080 (8x16)]
Fontsize=12
Dpi=144
Tabstops=300,450,640,150,730
[ColorsDark]
RedirectSection=other.ini
CursorColor=1234
[Associations]
action=secret
[History]
0=another secret"#;
    let bytes = WINDOWS_1251.encode(source).0.into_owned();
    fs::write(&path, &bytes).unwrap();
    let p = read(
        &path,
        Charset::Auto,
        Display {
            resolution: (1920, 1080),
            dpi: 96,
        },
    )
    .unwrap();
    assert_eq!(fs::read(path).unwrap(), bytes);
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    let has = |change| p.settings.iter().any(|s| s.change == change);
    assert!(has(Change::Font("Тест".into())));
    assert!(has(Change::Size(16)));
    assert!(has(Change::Weight(700)));
    assert!(
        has(Change::Flag("brackets".into(), true)) && has(Change::Flag("suffix_dir".into(), true))
    );
    assert!(
        has(Change::Flag("show_hidden".into(), true))
            && has(Change::Flag("show_system".into(), false))
    );
    assert!(
        has(Change::Color("base_bg".into(), None))
            && has(Change::Color("marked_row".into(), Some(0x0011AA)))
    );
    assert!(
        p.settings
            .iter()
            .any(|s| matches!(&s.change,Change::Widths(w) if w[0].1==100))
    );
    assert!(!has(Change::Flag("both_drive_bars".into(), true)));
    assert_eq!(p.redirects, [("colorsdark".into(), "other.ini".into())]);
    assert!(!format!("{p:?}").contains("secret"));
}

#[test]
fn tabs_are_ordered_and_missing_plugins_never_turn_into_commands() {
    let input = r#"[left]
path=C:\Средняя
ShowAllDetails=1
SpecialView=3
sortorder=2
negative Sortorder=1
addsortorders=1,-4
[LEFTTABS]
0_path=C:\A
1_path=\\host\share
1_options=1|0|0|0|0|2
1_caption=Сеть
activetab=1
activelocked=1
activecaption=Работа
[Right]
path=C:\B
[RightTabs]
0_path=C:\B
[CustomFields]
Titles=Основной|Другое
Headers1=Объём\nАвтор\nМодуль
Contents1=[=tc.size]\n[=tc.owner]\n[=unknown.plugin]
Widths1=120,60,-99,84,88
Contents2=[=unknown.private]
"#;
    let mut bytes = vec![0xff, 0xfe];
    bytes.extend(input.encode_utf16().flat_map(u16::to_le_bytes));
    let p = parse(&bytes, Charset::Auto, Display::default()).unwrap();
    let mut tabs = p.settings.iter().filter_map(|s| {
        if let Change::Tabs(_, tabs) = &s.change {
            Some(tabs)
        } else {
            None
        }
    });
    let left = tabs.next().unwrap();
    assert_eq!(left.len(), 3);
    assert!(left[1].active && left[1].pinned && left[1].locked);
    assert_eq!(
        left[1].sort,
        [
            ("size".into(), true),
            ("name".into(), false),
            ("modified".into(), true)
        ]
    );
    assert!(left[2].pinned && !left[2].locked);
    assert_eq!(tabs.next().unwrap().len(), 1);
    assert!(p.settings.iter().any(|s|matches!(&s.change,Change::Set(title,cols) if title=="Основной" && cols[2]==("size".into(),Some(99)))));
    assert!(p.notes.iter().any(|n| n.reason == Reason::Partial));
    assert!(!format!("{p:?}").contains("unknown.private"));
}
#[test]
fn invalid_or_unknown_settings_leave_no_effects() {
    for data in [b"".as_slice(), b"[x", b"[layout]\nCmdLine=\0\0"] {
        assert!(parse(data, Charset::Auto, Display::default()).is_err());
    }
    let p=parse(b"[configuration]\nDirBrackets=11\nAlwaysToRoot=not-a-number\nUnrecognized=abc\n[layout]\nCmdLine=2",Charset::Utf8,Display::default()).unwrap();
    assert!(p.settings.is_empty());
    assert_eq!(p.notes.len(), 4);
}

#[test]
fn redirected_sections_and_unsupported_views_never_override_current_columns() {
    let ini = br"[configuration]
AlternateUserIni=more.ini
[layout]
CmdLine=0
[colors]
ForeColor=123
[ColorsDark]
RedirectSection=0
ForeColor=123
[left]
RedirectSection=0
ShowAllDetails=0
SpecialView=3
show=2
sortorder=2
negative Sortorder=9
[lefttabs]
RedirectSection=0
0_path=D:\Documents
0_options=1|0|0|0|0|0|0|2,-4
[right]
RedirectSection=0
ShowAllDetails=2
[customfields]
RedirectSection=0
Titles=Unknown|Other
Contents1=[=unknown.plugin]
Widths1=110,87,94
Contents2=[=tc.size]\n\n[=tc.owner]
Widths2=134,78,88";
    let p = parse(ini, Charset::Auto, Display::default()).unwrap();
    assert!(p.settings.iter().any(|r| r.change == Change::Tree(1)));
    assert!(p.settings.iter().any(|r| r.change == Change::View(0, true)));
    assert!(
        !p.settings.iter().any(|r| r.section == "colors"
            || matches!(&r.change, Change::ColumnView(..) | Change::Sort(..)))
    );
    assert!(p.settings.iter().any(|r| r.section == "colorsdark"));
    assert!(
        p.settings.iter().any(
            |r| matches!(&r.change,Change::Tabs(0,t) if t[0].sort[2]==("modified".into(),true))
        )
    );
    assert!(p.settings.iter().any(
        |r| matches!(&r.change,Change::Set(n,c) if n=="Other" && c.last().unwrap().1==Some(88))
    ));
    assert!(
        !p.settings
            .iter()
            .any(|r| matches!(&r.change,Change::Set(n,_) if n=="Unknown"))
    );
    assert!(
        p.notes
            .iter()
            .any(|n| n.key == "show" && n.reason == Reason::Partial)
    );
}
