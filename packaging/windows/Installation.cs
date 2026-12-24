using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using WixToolset.Dtf.WindowsInstaller;

internal sealed class Installation
{
    // Stable WiX file component id used by the 0.4.x MSI (no ARPINSTALLLOCATION).
    const string LegacyExecutable = "{7757A564-E65F-51B2-9E5B-043402348C3B}";
    public bool Machine, Desktop, StartMenu = true, Upgrade;
    public string Folder;
    public readonly Dictionary<string, string[]> Dependencies = new Dictionary<string, string[]>();
    public readonly HashSet<string> Selected = new HashSet<string>();

    public Installation()
    {
        using (var reader = new StreamReader(Assembly.GetExecutingAssembly().GetManifestResourceStream("plugins.txt")))
        {
            string row;
            while ((row = reader.ReadLine()) != null)
            {
                var fields = row.Split(',');
                Dependencies.Add(fields[0], fields.Skip(1).ToArray());
                Selected.Add(fields[0]);
            }
        }
        UseDefaultFolder();
    }

    public void UseDefaultFolder()
    {
        Folder = Machine
            ? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "Itinavis")
            : Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", "Itinavis");
    }

    static string Feature(string id) { return "PLUGIN_" + id.ToUpperInvariant().Replace('-', '_'); }

    public bool Restore(Session session)
    {
        var related = ProductInstallation.GetRelatedProducts(session["UpgradeCode"])
            .Where(item => item.IsInstalled && item.ProductCode != session["ProductCode"]).SingleOrDefault();
        if (related == null) return false;
        var product = ProductInstallation.GetProducts(related.ProductCode, null, UserContexts.All).Single();
        Machine = product.Context == UserContexts.Machine;
        Folder = product.InstallLocation;
        if (String.IsNullOrEmpty(Folder))
            Folder = Path.GetDirectoryName(new ComponentInstallation(LegacyExecutable, product.ProductCode).Path);
        if (String.IsNullOrEmpty(Folder) || !Path.IsPathRooted(Folder))
            throw new InstallerException("Cannot locate the existing Itinavis installation.");
        var features = product.Features.ToDictionary(item => item.FeatureName, item => item.State);
        StartMenu = !features.ContainsKey("StartMenu") || features["StartMenu"] == InstallState.Local;
        Desktop = features.ContainsKey("Desktop") && features["Desktop"] == InstallState.Local;
        Selected.RemoveWhere(id => !features.ContainsKey(Feature(id)) || features[Feature(id)] != InstallState.Local);
        Upgrade = true;
        return true;
    }

    public HashSet<string> Required()
    {
        return new HashSet<string>(Selected.SelectMany(key => Dependencies[key]));
    }

    public void Apply(Session session)
    {
        session["ALLUSERS"] = Machine ? "1" : "";
        session["MSIINSTALLPERUSER"] = Machine ? "" : "1";
        session["INSTALLFOLDER"] = Folder;
        // The Rust binaries are unversioned. Replace them even when the
        // installed copy has a newer timestamp. Leave shortcuts alone.
        if (Upgrade) session["REINSTALLMODE"] = "amu";
        var enabled = new List<string> { "Main" };
        var disabled = new List<string>();
        (Desktop ? enabled : disabled).Add("Desktop");
        (StartMenu ? enabled : disabled).Add("StartMenu");
        foreach (var key in Dependencies.Keys)
            (Selected.Contains(key) ? enabled : disabled).Add(Feature(key));
        session["ADDLOCAL"] = String.Join(",", enabled);
        session["REMOVE"] = String.Join(",", disabled);
    }
}
