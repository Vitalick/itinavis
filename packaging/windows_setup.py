"""Build the MSI's embedded UI and the upgrade action with WiX DTF."""
import hashlib
import os
from pathlib import Path
import subprocess
from urllib.request import urlopen
import zipfile

from install import resolve

HERE = Path(__file__).resolve().parent
DTF = {
    "customaction": "0e0a762db83e9dea9aadb1c0ec3cb80a8757cef1efca6d579682abc2fa7d779a",
    "windowsinstaller": "9afbc9c8f0dd5bcb82f50055b5feff036e8bf28bd7f3fa8bd6442347b610cca9",
}


def dtf(cache, package, scratch):
    name = "wixtoolset.dtf." + package
    archive = cache / (name + ".zip")
    if not archive.exists():
        url = f"https://api.nuget.org/v3-flatcontainer/{name}/5.0.2/{name}.5.0.2.nupkg"
        with urlopen(url, timeout=90) as response:
            data = response.read()
        if hashlib.sha256(data).hexdigest() != DTF[package]:
            raise ValueError(f"Unexpected NuGet package: {name}")
        archive.write_bytes(data)
    if hashlib.sha256(archive.read_bytes()).hexdigest() != DTF[package]:
        raise ValueError(f"Invalid cached NuGet package: {name}")
    with zipfile.ZipFile(archive) as source:
        source.extractall(scratch / name)
    return scratch / name


def compile_setup(scratch, cache, modules, logo):
    csc = Path(os.environ["SystemRoot"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
    tools = dtf(cache, "customaction", scratch) / "tools"
    library = dtf(cache, "windowsinstaller", scratch) / "lib/net20/WixToolset.Dtf.WindowsInstaller.dll"
    catalog = scratch / "plugins.txt"
    (scratch / "logo.png").write_bytes(logo)
    catalog.write_text("".join(",".join([key, *resolve(modules, [key])[:-1]]) + "\n"
                               for key in modules), encoding="ascii")
    for result, sources in (("Setup", ["Setup.cs", "Wizard.cs", "InstallProgress.cs", "VisualCpp.cs"]),
                            ("UpgradeActions", ["Upgrade.cs"])):
        config = scratch / ("EmbeddedUI.config" if result == "Setup" else "CustomAction.config")
        config.write_text('<configuration><startup useLegacyV2RuntimeActivationPolicy="true">'
                          '<supportedRuntime version="v4.0"/></startup></configuration>')
        dll = scratch / (result + ".managed.dll")
        subprocess.run([csc, "/nologo", "/target:library", "/optimize+", "/codepage:65001",
                        "/reference:" + str(library), "/resource:" + str(HERE / "itinavis.ico"),
                        "/resource:" + str(scratch / "logo.png"),
                        "/resource:" + str(catalog), "/out:" + str(dll),
                        *(HERE / "windows" / src for src in ["Installation.cs", *sources])], check=True)
        subprocess.run([tools / "WixToolset.Dtf.MakeSfxCA.exe", scratch / (result + ".dll"),
                        tools / "x64/SfxCA.dll", dll, library, config], check=True)
