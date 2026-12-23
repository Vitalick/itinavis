using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Security.Principal;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Win32;

internal sealed partial class Wizard : Form
{
    internal enum Page { Welcome, Scope, Options, Review, Installing, Complete, Failed }
    readonly Installation options;
    readonly string version, source;
    readonly bool elevated;
    readonly float scale;
    bool ru, dark, custom, installVisualCpp;
    Page page;
    Color panel, muted, accent;
    string failure;
    public event Action Install;

    public Wizard(Installation options, string version, string source, bool elevated, string language, string theme, bool custom)
    {
        this.options = options;
        this.version = version;
        this.source = source;
        this.elevated = elevated;
        this.custom = custom;
        ru = language == "ru" || (language == "" && CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "ru");
        dark = theme == "dark" || (theme == "" && (int)Registry.GetValue(
            @"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            "AppsUseLightTheme", 1) == 0);
        Icon = new Icon(Assembly.GetExecutingAssembly().GetManifestResourceStream("itinavis.ico"), 48, 48);
        Text = "Itinavis " + version;
        Font = new Font("Segoe UI", 10);
        FormBorderStyle = FormBorderStyle.FixedSingle;
        StartPosition = FormStartPosition.CenterScreen;
        MaximizeBox = false;
        AutoScaleMode = AutoScaleMode.None;
        using (var graphics = CreateGraphics()) scale = graphics.DpiX / 96f;
        ClientSize = new Size((int)(704 * scale), (int)(504 * scale));
        DoubleBuffered = true;
        FormClosing += (s, e) => { if (page == Page.Installing) e.Cancel = true; };
        Shown += (s, e) => {
            if (options.Upgrade && VisualCpp.Installed) StartInstallation();
            else if (options.Upgrade) ShowPage(Page.Review);
            else ShowPage(elevated ? Page.Scope : Page.Welcome);
        };
    }

    string T(string en, string russian) { return ru ? russian : en; }
    string ScopeName(bool machine) { return machine ? T("For all users", "Для всех пользователей") : T("Just for me", "Только для меня"); }
    string StartName { get { return T("Create a Start menu shortcut", "Создать ярлык в меню «Пуск»"); } }
    string DesktopName { get { return T("Create a desktop shortcut", "Создать ярлык на рабочем столе"); } }

    Label Caption(string text, int x, int y, int w, int h, bool secondary = false, float size = 10)
    {
        var label = new Label { Text = text, AutoEllipsis = true, UseMnemonic = false,
            ForeColor = secondary ? muted : ForeColor, TextAlign = ContentAlignment.MiddleLeft };
        if (size != 10) label.Font = new Font(Font.FontFamily, size, FontStyle.Bold);
        label.SetBounds(x, y, w, h);
        Controls.Add(label);
        return label;
    }

    Button Command(string text, int x, int y, int width, Action action, bool primary = false)
    {
        var button = new Button { Text = text, FlatStyle = FlatStyle.Flat, Cursor = Cursors.Hand,
            BackColor = primary ? accent : panel, ForeColor = primary ? Color.White : ForeColor };
        button.FlatAppearance.BorderSize = 0;
        button.SetBounds(x, y, width, 36);
        button.Click += (s, e) => action();
        Controls.Add(button);
        if (primary) AcceptButton = button;
        return button;
    }

    void Toggle(string text, int x, int y, int w, bool initial, Action<bool> change)
    {
        var box = new CheckBox { Text = text, Checked = initial };
        box.SetBounds(x, y, w, 28);
        box.CheckedChanged += (s, e) => change(box.Checked);
        Controls.Add(box);
    }

    void Choice(int y, string title, string detail, bool selected, Action choose)
    {
        var radio = new RadioButton { Text = title, Checked = selected, BackColor = panel,
            Padding = new Padding(16, 0, 0, 0), Font = new Font(Font, FontStyle.Bold) };
        radio.SetBounds(32, y, 640, 46);
        radio.CheckedChanged += (s, e) => { if (radio.Checked) choose(); };
        Controls.Add(radio);
        var note = Caption(detail, 32, y + 46, 640, 38, true);
        note.Padding = new Padding(35, 0, 0, 8);
        note.BackColor = panel;
        note.Click += (s, e) => radio.Checked = true;
    }

    internal void ShowPage(Page next)
    {
        SuspendLayout();
        page = next;
        while (Controls.Count > 0) Controls[0].Dispose();
        BackColor = dark ? Color.FromArgb(25, 30, 39) : Color.White;
        panel = dark ? Color.FromArgb(39, 47, 60) : Color.FromArgb(239, 244, 250);
        ForeColor = dark ? Color.WhiteSmoke : Color.FromArgb(27, 38, 55);
        muted = dark ? Color.LightSteelBlue : Color.FromArgb(75, 93, 117);
        accent = Color.FromArgb(28, 97, 185);
        // Read a PNG frame directly. GDI+ expects uncompressed icon frames.
        var image = new Bitmap(Assembly.GetExecutingAssembly().GetManifestResourceStream("logo.png"));
        var logo = new PictureBox { Image = image, SizeMode = PictureBoxSizeMode.Zoom };
        logo.Disposed += (s, e) => logo.Image.Dispose();
        logo.SetBounds(32, 24, 44, 44);
        Controls.Add(logo);
        Caption(Text, 88, 24, 250, 44, false, 14);
        if (page < Page.Installing)
        {
            Command(ru ? "English" : "Русский", 442, 28, 100, () => { ru = !ru; ShowPage(page); });
            Command(dark ? T("Light", "Светлая") : T("Dark", "Тёмная"), 550, 28, 122,
                () => { dark = !dark; ShowPage(page); });
            CancelButton = Command(T("Cancel", "Отмена"), 32, 440, 104, Close);
            if (!options.Upgrade && page > Page.Welcome && !(elevated && page == Page.Scope))
                Command(T("Back", "Назад"), 414, 440, 100, () => ShowPage(
                    page == Page.Review && !custom ? Page.Scope : page - 1));
            Command(page == Page.Review ? T("Install", "Установить") : T("Next", "Далее"),
                524, 440, 148, Next, true);
        }
        switch (page)
        {
            case Page.Welcome:
                Heading(T("Install Itinavis", "Установка Itinavis"));
                Choice(154, T("Quick installation", "Быстрая установка"),
                    T("Recommended folder, all included plugins and a Start menu shortcut.",
                      "Стандартная папка, все плагины пакета и ярлык в меню «Пуск»."), !custom, () => custom = false);
                Choice(256, T("Custom installation", "Выборочная установка"),
                    T("Choose the folder, plugins and shortcuts.", "Выберите папку, плагины и ярлыки."),
                    custom, () => custom = true);
                break;
            case Page.Scope:
                Heading(T("Who will use Itinavis?", "Кто будет пользоваться Itinavis?"));
                if (!elevated)
                    Choice(154, ScopeName(false), T("No administrator rights required.", "Права администратора не нужны."),
                        !options.Machine, () => SelectScope(false));
                Choice(elevated ? 154 : 256, ScopeName(true), T("Administrator rights required.", "Нужны права администратора."),
                    options.Machine, () => SelectScope(true));
                break;
            case Page.Options:
                Heading(T("Folder and components", "Папка и компоненты"));
                var folder = new TextBox { Text = options.Folder, ForeColor = ForeColor, BackColor = panel };
                folder.SetBounds(32, 137, 504, 28);
                folder.TextChanged += (s, e) => options.Folder = folder.Text;
                Controls.Add(folder);
                Command(T("Browse…", "Обзор…"), 548, 130, 124, () => {
                    using (var dialog = new FolderBrowserDialog { SelectedPath = options.Folder })
                        if (dialog.ShowDialog(this) == DialogResult.OK) folder.Text = dialog.SelectedPath;
                });
                Plugins();
                Toggle(StartName, 32, 391, 300, options.StartMenu, b => options.StartMenu = b);
                Toggle(DesktopName, 338, 391, 336, options.Desktop, b => options.Desktop = b);
                break;
            case Page.Review:
                Heading(T("Ready to install", "Всё готово к установке"));
                Caption(ScopeName(options.Machine), 32, 139, 640, 28, false, 11);
                var path = new TextBox { Text = options.Folder, ReadOnly = true, BorderStyle = BorderStyle.None,
                    BackColor = BackColor, ForeColor = muted };
                path.SetBounds(34, 171, 638, 30);
                Controls.Add(path);
                Caption(T("Components", "Компоненты"), 32, 199, 640, 26, false, 11);
                Caption("Itinavis, CLI" + String.Concat(options.Selected.Union(options.Required()).OrderBy(id => id)
                    .Select(id => ", " + id)), 32, 225, 640, 60, true);
                Caption((options.StartMenu ? "✓  " : "–  ") + StartName + "\n" +
                    (options.Desktop ? "✓  " : "–  ") + DesktopName, 32, 285, 640, 54);
                if (!VisualCpp.Installed)
                {
                    Toggle(T("Install Microsoft Visual C++ x64", "Установить Microsoft Visual C++ x64"),
                        32, 347, 640, installVisualCpp, value => installVisualCpp = value);
                    Caption(T("Required to run Itinavis. Downloading from Microsoft requires internet access. Windows may ask for administrator rights.",
                        "Нужен для запуска Itinavis. Для загрузки с сайта Microsoft нужен интернет. Windows может запросить права администратора."),
                        32, 375, 640, 53, true);
                }
                break;
            case Page.Installing:
                Heading(options.Upgrade ? T("Updating Itinavis", "Обновление Itinavis") :
                    T("Installing Itinavis", "Установка Itinavis"));
                RenderProgress();
                break;
            case Page.Complete:
            case Page.Failed:
                bool ok = page == Page.Complete;
                Heading(ok ? T("Itinavis is ready", "Itinavis готов к работе") : T("Installation failed", "Ошибка установки"));
                Caption(ok ? options.Folder : failure, 32, 146, 640, 202, true);
                bool launch = false;
                if (ok && VisualCpp.Installed)
                    Toggle(T("Launch Itinavis", "Запустить Itinavis"), 32, 444, 460, false, value => launch = value);
                else if (ok)
                    Caption(T("Install Microsoft Visual C++ x64 before launching Itinavis.",
                        "Для запуска Itinavis установите Microsoft Visual C++ x64."), 32, 353, 640, 65);
                Command(T("Finish", "Готово"), 524, 440, 148, () => {
                    if (launch)
                    {
                        // Ask the desktop shell to open the app with the signed-in
                        // user's token, even when setup needed administrator rights.
                        string app = Path.Combine(options.Folder, "itinavis-ui.exe");
                        string explorer = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "explorer.exe");
                        try { Process.Start(explorer, "\"" + app + "\""); }
                        catch (Win32Exception ex) { MessageBox.Show(this, ex.Message); return; }
                    }
                    Close();
                }, true);
                break;
        }
        if (scale != 1)
            foreach (Control control in Controls) control.Scale(new SizeF(scale, scale));
        ResumeLayout(true);
    }

    void Heading(string text) { Caption(text, 32, 82, 640, 40, false, 17); }

    void SelectScope(bool machine)
    {
        options.Machine = machine;
        options.UseDefaultFolder();
    }

    static bool IsAdmin()
    {
        return new WindowsPrincipal(WindowsIdentity.GetCurrent()).IsInRole(WindowsBuiltInRole.Administrator);
    }

    void Next()
    {
        if (page == Page.Welcome) { ShowPage(Page.Scope); return; }
        if (page == Page.Scope)
        {
            if (options.Machine && !IsAdmin())
            {
                try
                {
                    Process.Start(new ProcessStartInfo(Path.Combine(Environment.SystemDirectory, "msiexec.exe"),
                        "/i \"" + source + "\" ALLUSERS=1 MSIINSTALLPERUSER=\"\" ITINAVIS_MACHINE=1 ITINAVIS_LANGUAGE=" +
                        (ru ? "ru" : "en") + " ITINAVIS_THEME=" + (dark ? "dark" : "light") +
                        " ITINAVIS_CUSTOM=" + (custom ? "1" : "0")) { UseShellExecute = true, Verb = "runas" });
                    Close();
                }
                catch (Win32Exception ex) { if (ex.NativeErrorCode != 1223) MessageBox.Show(this, ex.Message); }
                return;
            }
            if (custom) { ShowPage(Page.Options); return; }
            options.UseDefaultFolder();
            options.Selected.UnionWith(options.Dependencies.Keys);
            options.Desktop = false;
            options.StartMenu = true;
        }
        if (page == Page.Options)
        {
            try
            {
                if (!Path.IsPathRooted(options.Folder) || options.Folder.Length < 4 ||
                    options.Folder[1] != ':' || options.Folder[2] != '\\') throw new ArgumentException();
                options.Folder = Path.GetFullPath(options.Folder);
            }
            catch (Exception)
            {
                MessageBox.Show(this, T("Choose a local installation folder.", "Выберите локальную папку установки."));
                return;
            }
        }
        if (page == Page.Review) StartInstallation();
        else ShowPage(Page.Review);
    }

    async void StartInstallation()
    {
        while (Process.GetProcessesByName("itinavis-ui").Length != 0)
            if (MessageBox.Show(this, T("Save your work, close Itinavis and click Retry.",
                "Сохраните работу, закройте Itinavis и нажмите «Повторить»."), Text,
                MessageBoxButtons.RetryCancel) != DialogResult.Retry) { Close(); return; }
        ShowPage(Page.Installing);
        if (installVisualCpp && !VisualCpp.Installed)
        {
            SetStage(T("Downloading Microsoft Visual C++ x64", "Загрузка Microsoft Visual C++ x64"),
                T("Downloading the installer from Microsoft and verifying its SHA-256 checksum.",
                  "Скачиваем установщик с сайта Microsoft и проверяем контрольную сумму SHA-256."));
            try
            {
                Action verified = () => SetStage(
                    T("Installing Microsoft Visual C++ x64", "Установка Microsoft Visual C++ x64"),
                    T("Follow the instructions in the Microsoft window. Close it when the installation finishes.",
                      "Следуйте указаниям в окне Microsoft. После завершения установки закройте его."));
                if (!await Task.Run(() => VisualCpp.Install(() => BeginInvoke(verified))))
                {
                    ShowPage(Page.Review);
                    return;
                }
            }
            catch (Exception ex)
            {
                ShowPage(Page.Review);
                MessageBox.Show(this, T("Could not install Microsoft Visual C++ x64. ",
                    "Не удалось установить Microsoft Visual C++ x64. ") + ex.Message, Text);
                return;
            }
            ShowPage(Page.Installing);
        }
        Install();
    }

    public void Finish(bool failed, string error)
    {
        failure = error ?? T("Windows Installer stopped the installation.", "Windows Installer прервал установку.");
        ShowPage(!failed && File.Exists(Path.Combine(options.Folder, "itinavis-ui.exe")) ? Page.Complete : Page.Failed);
    }

    void Plugins()
    {
        var list = new Panel { AutoScroll = true, BackColor = panel };
        list.SetBounds(32, 178, 640, 202);
        Controls.Add(list);
        var boxes = new Dictionary<string, CheckBox>();
        bool updating = false;
        Action refresh = () => {
            updating = true;
            var required = options.Required();
            foreach (var pair in boxes)
            {
                bool auto = required.Contains(pair.Key) && !options.Selected.Contains(pair.Key);
                pair.Value.Checked = auto || options.Selected.Contains(pair.Key);
                pair.Value.ForeColor = auto ? muted : ForeColor;
                pair.Value.Text = pair.Key + (auto ? T(" (required)", " (авто)") : "");
            }
            updating = false;
        };
        foreach (var key in options.Dependencies.Keys)
        {
            int y = boxes.Count * 32;
            var box = new CheckBox();
            box.SetBounds(12, y + 2, 166, 29);
            boxes.Add(key, box);
            box.CheckedChanged += (s, e) => {
                if (updating) return;
                if (box.Checked) options.Selected.Add(key);
                else options.Selected.Remove(key);
                refresh();
            };
            list.Controls.Add(box);
            var label = new Label { Text = Description(key), ForeColor = muted, TextAlign = ContentAlignment.MiddleLeft };
            label.SetBounds(180, y + 2, 424, 29);
            list.Controls.Add(label);
        }
        if (boxes.Count == 0) Caption(T("Core application only", "Только базовое приложение"), 44, 190, 500, 35).BringToFront();
        refresh();
    }

    string Description(string key)
    {
        switch (key)
        {
            case "analysis": return T("Explore disk usage", "Анализ занятого места на диске");
            case "compat": return T("Load compatible Windows plugins", "Подключение совместимых плагинов Windows");
            case "ftp": return T("Transfer files over FTP and FTPS", "Передача файлов по FTP и FTPS");
            case "http": return T("Browse HTTP directories", "Просмотр каталогов по HTTP");
            case "image": return T("Preview raster images", "Просмотр растровых изображений");
            case "import": return T("Import saved connections", "Импорт сохранённых подключений");
            case "json": return T("Format JSON", "Форматирование JSON");
            case "markdown": return T("Render Markdown documents", "Просмотр документов Markdown");
            case "network": return T("Provide shared network services", "Общие сетевые службы");
            case "pdf": return T("Read PDF documents", "Просмотр документов PDF");
            case "s3": return T("Browse S3 object storage", "Доступ к объектным хранилищам S3");
            case "sftp": return T("Transfer files over SSH", "Передача файлов по SSH");
            case "sql": return T("Browse SQL databases", "Просмотр баз данных SQL");
            case "ssh": return T("Open secure remote terminals", "Защищённые удалённые терминалы");
            case "svg": return T("Preview vector images", "Просмотр векторных изображений");
            case "table": return T("View CSV and TSV tables", "Просмотр таблиц CSV и TSV");
            case "toml": return T("Format TOML", "Форматирование TOML");
            case "web": return T("Format web source files", "Форматирование исходного кода веб-страниц");
            case "webdav": return T("Manage files over WebDAV", "Работа с файлами по WebDAV");
            case "yaml": return T("Format YAML", "Форматирование YAML");
            default: return key;
        }
    }
}
