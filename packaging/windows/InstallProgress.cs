using System;
using System.Diagnostics;
using System.IO;
using System.Windows.Forms;
using WixToolset.Dtf.WindowsInstaller;

// Read MSI records synchronously, before DTF releases them. Only immutable
// values cross the boundary to the STA that owns the wizard.
internal sealed class InstallProgress
{
    long total, completed, step;
    bool reverse, copying;
    int previous = -1;

    internal void Report(Wizard wizard, InstallMessage type, Record record)
    {
        if (record == null || record.FieldCount == 0) return;
        if (type == InstallMessage.ActionStart)
        {
            string action = record.GetString(1);
            copying = action == "InstallFiles";
            step = 0;
            wizard.BeginInvoke(new Action(() => wizard.ShowAction(action)));
            return;
        }
        if (type == InstallMessage.ActionData)
        {
            if (copying)
            {
                string name = record.GetString(1);
                // During costing MSI can send its unexpanded ActionText
                // format instead of an actual InstallFiles filename.
                if (!String.IsNullOrEmpty(name) && !name.Contains("[1]") &&
                    name.IndexOfAny(Path.GetInvalidFileNameChars()) < 0)
                    wizard.BeginInvoke(new Action(() => wizard.ShowFile(name)));
            }
            completed += step;
        }
        else if (type == InstallMessage.Progress && record.FieldCount >= 2)
        {
            int value = record.GetInteger(2);
            switch (record.GetInteger(1))
            {
                case 0:
                    // Windows reports estimates while building the execution
                    // script. Wait for the execution pass before showing a bar.
                    total = record.FieldCount >= 4 && record.GetInteger(4) != 0 ? 0 : value;
                    reverse = record.FieldCount >= 3 && record.GetInteger(3) != 0;
                    step = completed = 0;
                    break;
                case 1:
                    step = record.FieldCount >= 3 && record.GetInteger(3) != 0 ? value : 0;
                    return;
                case 2: completed += value; break;
                case 3: total += value; break;
                default: return;
            }
        }
        else return;

        int percent = total > 0 ? (int)Math.Min(100, Math.Max(0, 100 * completed / total)) : -1;
        if (reverse && percent >= 0) percent = 100 - percent;
        if (percent == previous) return;
        previous = percent;
        wizard.BeginInvoke(new Action(() => wizard.ShowPercent(percent)));
    }
}

internal sealed partial class Wizard
{
    Label stage, detail, currentFile;
    ProgressBar progress;

    void RenderProgress()
    {
        stage = Caption("", 32, 164, 640, 40, false, 12);
        detail = Caption("", 32, 204, 640, 68, true);
        progress = new ProgressBar { Style = ProgressBarStyle.Marquee };
        progress.SetBounds(32, 286, 640, 12);
        Controls.Add(progress);
        currentFile = Caption("", 32, 312, 640, 54, true);
        var elapsed = Caption("", 32, 422, 640, 38, true);
        var clock = Stopwatch.StartNew();
        var timer = new Timer { Interval = 1000 };
        Action tick = () => elapsed.Text = T("Elapsed time  ", "Прошло времени  ") +
            clock.Elapsed.ToString(@"hh\:mm\:ss");
        timer.Tick += (s, e) => tick();
        elapsed.Disposed += (s, e) => timer.Dispose();
        tick();
        timer.Start();
        SetStage(T("Waiting for Windows Installer", "Ожидание установщика Windows"),
            T("Windows checks the MSI signature and security policy before copying files. This can take a few minutes.",
              "Перед копированием файлов Windows проверяет подпись MSI и разрешение на установку. Это может занять несколько минут."));
    }

    void SetStage(string title, string description)
    {
        stage.Text = title;
        detail.Text = description;
        currentFile.Text = "";
    }

    internal void ShowPercent(int value)
    {
        progress.Style = value < 0 ? ProgressBarStyle.Marquee : ProgressBarStyle.Continuous;
        if (value >= 0) progress.Value = value;
    }

    internal void ShowFile(string name) { currentFile.Text = name; }

    internal void ShowAction(string action)
    {
        switch (action)
        {
            case "FindRelatedProducts": case "RestoreInstallation": case "MigrateFeatureStates":
                SetStage(T("Checking installed versions", "Поиск установленных версий"),
                    T("Looking for an earlier installation and its component choices.",
                      "Ищем предыдущую установку и проверяем, какие компоненты были выбраны."));
                break;
            case "LaunchConditions": case "ValidateProductID": case "CostInitialize":
            case "FileCost": case "CostFinalize": case "InstallValidate":
                SetStage(T("Checking the installation folder and disk space", "Проверка папки и места на диске"), options.Folder);
                break;
            case "InstallInitialize": case "InstallFinalize":
                SetStage(T("Applying the installation plan", "Выполнение плана установки"), options.Folder);
                break;
            case "RemoveExistingProducts": case "RemoveFiles": case "RemoveShortcuts":
                if (options.Upgrade)
                    SetStage(T("Removing the previous version", "Удаление предыдущей версии"), options.Folder);
                break;
            case "CreateFolders": case "InstallFiles":
                SetStage(T("Copying application files and plugins", "Копирование файлов приложения и плагинов"), options.Folder);
                break;
            case "CreateShortcuts":
                if (options.StartMenu || options.Desktop)
                    SetStage(T("Creating shortcuts", "Создание ярлыков"),
                        (options.StartMenu ? StartName : "") + (options.Desktop ? "\n" + DesktopName : ""));
                break;
            case "WriteRegistryValues": case "RegisterProduct": case "PublishFeatures": case "PublishProduct":
                SetStage(T("Registering Itinavis in Windows", "Регистрация Itinavis в Windows"),
                    T("Saving the installation folder and selected components for future upgrades.",
                      "Сохраняем папку и выбранные компоненты для следующих обновлений."));
                break;
        }
    }
}
