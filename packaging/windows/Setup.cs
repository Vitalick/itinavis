using System;
using System.Threading;
using System.Windows.Forms;
using WixToolset.Dtf.WindowsInstaller;

// Only the MSI thread uses the session. The STA owns every WinForms control.
public sealed class Setup : IEmbeddedUI
{
    readonly ManualResetEvent ready = new ManualResetEvent(false);
    readonly InstallProgress progress = new InstallProgress();
    Wizard wizard;
    Thread thread;
    bool started, failed;
    string error, product;

    public bool Initialize(Session session, string resourcePath, ref InstallUIOptions level)
    {
        if ((level & (InstallUIOptions)7) != InstallUIOptions.Full ||
            session["Installed"] != "" || session["REMOVE"] != "") return false;
        var options = new Installation();
        bool elevated = session["ITINAVIS_MACHINE"] == "1";
        if (!options.Restore(session) && elevated)
        {
            options.Machine = true;
            options.UseDefaultFolder();
        }
        var source = session["OriginalDatabase"];
        var language = session["ITINAVIS_LANGUAGE"];
        var theme = session["ITINAVIS_THEME"];
        var custom = session["ITINAVIS_CUSTOM"] == "1";
        var version = session["ProductVersion"];
        product = session["ProductCode"];
        thread = new Thread(() =>
        {
            try
            {
                Application.EnableVisualStyles();
                using (wizard = new Wizard(options, version, source, elevated, language, theme, custom))
                {
                    wizard.Install += () => { started = true; ready.Set(); };
                    Application.Run(wizard);
                }
            }
            finally { ready.Set(); }
        });
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        ready.WaitOne();
        if (!started) throw new InstallCanceledException();
        options.Apply(session);
        level = InstallUIOptions.Silent | InstallUIOptions.UacOnly;
        return true;
    }

    public MessageResult ProcessMessage(InstallMessage type, Record record, MessageButtons buttons,
                                        MessageIcon icon, MessageDefaultButton defaultButton)
    {
        if (!started) return MessageResult.None;
        if (type == InstallMessage.Error || type == InstallMessage.FatalExit)
        {
            failed = true;
            if (record != null) error = record.ToString();
        }
        progress.Report(wizard, type, record);
        return MessageResult.None;
    }

    public void Shutdown()
    {
        if (started)
        {
            // InstallEnd also carries package metadata. Verify that this
            // ProductCode was registered, including after a major upgrade.
            failed |= !new ProductInstallation(product).IsInstalled;
            wizard.BeginInvoke(new Action(() => wizard.Finish(failed, error)));
            thread.Join();
        }
        ready.Dispose();
    }
}
