# /// script
# requires-python = ">=3.11.4"
# dependencies = ["mac-alias==2.2.4; sys_platform == 'darwin'", "cryptography>=45,<50"]
# ///
import contextlib
import hashlib
import io
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile
from unittest.mock import MagicMock, patch

import build
import check_dependencies
import install
import legacy
import native
import distribute
import release
import signing
import website


class PackageTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.release = self.root / "release"
        self.package = self.root / "package"
        self.dest = self.root / "installed"
        self.package.mkdir()
        (self.release / "plugins").mkdir(parents=True)
        for binary in build.BINARIES:
            (self.release / binary).write_bytes(binary.encode())
        self.enterContext(contextlib.redirect_stdout(io.StringIO()))

    def stage(self, mac=False, core=False):
        target = "aarch64-apple-darwin" if mac else "x86_64-unknown-linux-gnu"
        ext = build.extension(target)
        modules = {} if core else build.catalog(ext)
        for key, info in modules.items():
            src = self.release / build.library(key, ext)
            src.write_bytes(key.encode())
            shutil.copyfile(src, self.release / "plugins" / info["file"])
        (self.release / "plugins/third-party.so").write_bytes(b"not bundled")
        # A Windows checkout may not have the symlink privilege.
        links = patch.object(Path, "symlink_to") if mac and os.name == "nt" else contextlib.nullcontext()
        with links:
            build.stage_package(self.package, self.release, target, "1.2.3", [], modules)
        return modules

    def test_vendored_terminal_license_is_included(self):
        manifest = build.ROOT / "vendor/vt100/Cargo.toml"
        notices = build.notices([{"name": "vt100", "version": "0.16.2", "license": "MIT",
                                  "manifest_path": str(manifest), "source": None}])
        self.assertIn(manifest.with_name("LICENSE").read_text("utf-8"), notices)

    def test_public_key_reader_stays_in_ui(self):
        graph = "itinavis-ui v1\nssh-key v1\n"
        with patch.object(check_dependencies, "output", side_effect=[graph, "alloc,ecdsa", graph]):
            check_dependencies.check("itinavis-ui", {"ssh-key"}, set())
        for features, consumers in [("alloc,ecdsa,ed25519", graph), ("alloc,ecdsa", graph + "engine v1\n")]:
            with patch.object(check_dependencies, "output", side_effect=[graph, features, consumers]):
                with self.assertRaisesRegex(ValueError, "ssh-key"):
                    check_dependencies.check("itinavis-ui", {"ssh-key"}, set())
        with patch.object(check_dependencies, "output", return_value="itinavis-cli v1\nssh-key v1\n"):
            with self.assertRaisesRegex(ValueError, "ssh-key"):
                check_dependencies.check("itinavis-cli", {"ssh-key"}, set())

    def test_network_provider_only_uses_ring_for_settings(self):
        consumers = "ring v1\nitinavis-config v1\n"
        graph = "itinavis-s3-plugin v1\n" + consumers
        blocked = {"ring", "rustls"}
        with patch.object(check_dependencies, "output", side_effect=[graph, consumers]):
            check_dependencies.check("itinavis-s3-plugin", blocked, set())
        for tree, users in [(graph, consumers + "itinavis-s3-plugin v1\n"), (graph + "rustls v1\n", consumers)]:
            with patch.object(check_dependencies, "output", side_effect=[tree, users]):
                with self.assertRaises(ValueError):
                    check_dependencies.check("itinavis-s3-plugin", blocked, set())

    def test_native_catalog_and_dependency_order(self):
        for ext, count in (("dll", 20), ("so", 18), ("dylib", 18)):
            modules = build.catalog(ext)
            self.assertEqual(len(modules), count)
            for key, deps in {"http": ["network", "webdav"], "sftp": ["ssh"],
                              "s3": ["network"], "ftp": []}.items():
                self.assertEqual(install.resolve(modules, [key]), deps + [key])
        with self.assertRaises(ValueError):
            install.resolve({"a": {"requires": ["a"]}}, ["a"])

    def test_limited_install_update_and_explicit_opt_out(self):
        modules = self.stage()
        self.assertFalse((self.package / "plugins/third-party.so").exists())
        self.assertEqual(install.install(self.package, self.dest, ["sftp"]), ["ssh", "sftp"])
        folder = self.dest / "plugins"
        current = folder / modules["ssh"]["file"]
        outdated = folder / modules["sftp"]["file"]
        unchanged = current.stat().st_ino
        custom = folder / "third-party.so"
        custom.write_bytes(b"independent")
        outdated.write_bytes(b"previous")
        install.install(self.package, self.dest, core=True)
        self.assertEqual(outdated.read_bytes(), b"previous")
        with patch("builtins.input", side_effect=["none", ""]):
            install.install(self.package, self.dest)
        self.assertEqual(outdated.read_bytes(), b"previous")
        selected = install.install(self.package, self.dest, ["json"])
        self.assertEqual(set(selected), {"ssh", "sftp", "json"})
        self.assertEqual(current.stat().st_ino, unchanged)
        self.assertEqual(outdated.read_bytes(), b"sftp")
        self.assertEqual(custom.read_bytes(), b"independent")
        self.assertFalse((folder / "filesystem-ftp.so").exists())

    def test_default_choices_and_corrupt_payload(self):
        modules = self.stage()
        with patch("builtins.input", return_value=""):
            self.assertEqual(set(install.install(self.package, self.dest)), set(modules))
        (self.package / "plugins/terminal-ssh.so").write_bytes(b"damaged")
        with self.assertRaisesRegex(ValueError, "Checksum mismatch"):
            install.install(self.package, self.dest, ["ssh"])
        self.assertEqual((self.dest / "plugins/terminal-ssh.so").read_bytes(), b"ssh")

    def test_package_includes_only_referenced_document_images(self):
        references = set()
        for path in build.DOCUMENTS:
            if path.endswith(".md"):
                page = (build.ROOT / path).read_text("utf-8")
                for image in re.findall(r'(?:\]\(|src(?:set)?=")([^)"\s]+\.(?:png|webp))[)"]', page):
                    resolved = (build.ROOT / path).parent.joinpath(image).resolve()
                    references.add(resolved.relative_to(build.ROOT).as_posix())
        self.assertCountEqual(references, [p for p in build.DOCUMENTS if p.startswith("docs/images/")])

    def test_windows_installer_document_allowlist(self):
        script = (build.HERE / "Install-Itinavis.ps1").read_text("utf-8")
        documents = script.split("$documents = @(", 1)[1].split(")", 1)[0]
        paths = [s.replace("\\", "/") for s in re.findall(r"'([^']+)'", documents)]
        self.assertCountEqual(paths, build.DOCUMENTS)

    def assert_installed_docs(self, root):
        for doc in build.DOCUMENTS:
            if doc.endswith((".md", ".png", ".webp")):
                self.assertEqual((root / doc).read_bytes(), (build.ROOT / doc).read_bytes(), doc)
        for language, suffix in build.DOC_LANGUAGES:
            guide = "docs/USER_GUIDE" + suffix
            text = (root / guide).read_text("utf-8")
            readme = (root / ("README" + suffix)).read_text("utf-8")
            images = re.findall(r'\bsrc(?:set)?="([^"]+)"', readme)
            self.assertEqual(images.count(f"docs/images/overview-{language}.png"), 1)
            tables = re.findall(r"<table>(.*?)</table>", readme, re.DOTALL)
            self.assertEqual(len(tables), 3)
            cells = re.findall(r"<td\b[^>]*>(.*?)</td>", "\n".join(tables), re.DOTALL)
            demos = ("tab-drag", "four-panes", "move-pane", "workspace", "detach", "linked", "preview")
            features = ("sftp-copy", "hostname", *demos, "direct", "parameter", "queue", "batch", "space")
            self.assertEqual(len(cells), len(features))
            self.assertEqual(readme.count("<picture>"), len(features))
            for cell in cells:
                self.assertEqual(cell.count("<picture>"), 1)
                self.assertIn(f'href="{guide}#', cell)
            for name in features:
                demo = f'src="docs/images/{name}-demo-en.png"'
                matches = [cell for cell in cells if demo in cell]
                self.assertEqual(len(matches), 1, demo)
                self.assertIn('media="(prefers-reduced-motion: reduce)"', matches[0])
                self.assertIn(f'srcset="docs/images/{name}-en.png"', matches[0])
            highlights = re.findall(r'\bsrc(?:set)?="(images/[^"]+)"', text)
            self.assertCountEqual(
                (s for s in highlights if "-demo-" in s),
                (f"images/{name}-demo-en.png" for name in demos),
            )
            images.extend("docs/" + s for s in highlights)
            images.extend("docs/" + s for s in re.findall(r"!\[[^\]]*\]\((images/[^)]+)\)", text))
            for image in images:
                self.assertTrue((root / image).is_file(), image)
                if image != f"docs/images/overview-{language}.png":
                    self.assertIn(image, build.SHARED_IMAGES)
                if "-demo-" in image:
                    self.assertIn(b"acTL", (root / image).read_bytes()[:128], image)

            headings = re.findall(r"^#+ (.+)$", text, re.MULTILINE)
            anchors = {re.sub(r"[^\w -]", "", h.lower()).replace(" ", "-") for h in headings}
            sections = re.findall(r"\]\(#([^)]+)\)", text)
            links = re.findall(r'(?:\]\(|href=")(docs/USER_GUIDE[^#)"]+)#([^)"]+)', readme)
            for link, section in links:
                self.assertEqual(link, guide)
                sections.append(section)
            for section in sections:
                self.assertIn(section, anchors, f"{guide}#{section}")

    def test_core_archive(self):
        self.stage(core=True)
        self.assertEqual(install.install(self.package, self.dest), [])
        self.assert_installed_docs(self.dest)
        self.assertFalse((self.dest / "plugins").exists())

    def test_mac_bundle(self):
        self.stage(mac=True)
        install.install(self.package, self.dest, ["http"])
        contents = self.dest / "Contents"
        self.assert_installed_docs(contents / "Resources")
        info = plistlib.loads((contents / "Info.plist").read_bytes())
        self.assertEqual(info["CFBundleExecutable"], "itinavis-ui")
        self.assertIn("Finder", info["NSAppleEventsUsageDescription"])
        self.assertEqual((contents / "Resources/Itinavis.icns").read_bytes()[:4], b"icns")
        plugins = contents / "MacOS/plugins"
        self.assertEqual({p.name for p in plugins.iterdir()},
                         {"filesystem-http.dylib", "filesystem-webdav.dylib", "service-network.dylib"})
        self.assertFalse((contents / "MacOS/filesystem-http.dylib").exists())
        if os.name != "nt":
            self.assertEqual(os.readlink(self.package / "itinavis-cli"), install.MAC_BIN + "itinavis-cli")

    def test_unmanaged_and_linked_destinations(self):
        self.stage()
        self.dest.mkdir()
        (self.dest / "data").write_bytes(b"keep")
        with self.assertRaisesRegex(ValueError, "Unmanaged"):
            install.install(self.package, self.dest, everything=True)
        if os.name != "nt":
            (self.dest / install.MARKER).write_text("Itinavis v1\n")
            (self.dest / "plugins").symlink_to(self.release / "plugins")
            with self.assertRaisesRegex(ValueError, "symbolic link"):
                install.install(self.package, self.dest, everything=True)

    def test_rollback(self):
        self.stage()
        install.install(self.package, self.dest, everything=True)
        for name in build.BINARIES:
            (self.dest / name).write_bytes(b"old")
        replace = os.replace

        def fail(source, dest):
            if dest.name == "itinavis-ui":
                raise OSError("locked")
            replace(source, dest)

        with patch("install.os.replace", side_effect=fail), self.assertRaises(OSError):
            install.install(self.package, self.dest, everything=True)
        for name in build.BINARIES:
            self.assertEqual((self.dest / name).read_bytes(), b"old")

    def test_release_plan_and_verification(self):
        self.assertEqual(release.plan("1.2.3", None), "preview")
        self.assertEqual(release.plan("1.2.3", "v1.2.3"), "stable")
        self.assertEqual(release.plan("1.2.3-rc.2", "v1.2.3-rc.2"), "preview")
        with self.assertRaises(ValueError):
            release.plan("1.2.3", "v1.2.4")
        self.stage()
        target = "x86_64-unknown-linux-gnu"
        out = self.root / "dist"
        out.mkdir()
        name, = native.filenames(target, "1.2.3", "stable")
        self.assertTrue(name.endswith(".AppImage"))
        runtime = b"\x7fELF" + bytes(native.RUNTIME_SIZE - 4)
        (out / name).write_bytes(runtime + b"hsqs")
        (out / (name + ".sha256")).write_text(f"{install.digest(out/name)}  {name}\n")
        with self.assertRaisesRegex(ValueError, "Invalid native"):
            release.verify_assets(out, "1.2.3", "stable", [target])
        with patch("release.RUNTIME_SHA256", hashlib.sha256(runtime).hexdigest()):
            release.verify_assets(out, "1.2.3", "stable", [target])
        with self.assertRaisesRegex(ValueError, "Missing"):
            release.verify_assets(out, "1.2.3", "stable")
        (out / name).write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "checksum"):
            release.verify_assets(out, "1.2.3", "stable", [target])

    def test_windows_outputs_and_portable_layout(self):
        modules = build.catalog("dll")
        names = native.filenames(distribute.WINDOWS, "1.2.3", "stable")
        self.assertEqual([Path(n).suffix for n in names], [".msi", ".zip"])
        self.assertEqual(len(distribute.assets(distribute.WINDOWS, "1.2.3", "stable")), 4)
        files = native.portable_files(modules)
        self.assertEqual({name.split("/")[1] for name in files.values()},
                         {"Itinavis.exe", "app", "vcruntime140.dll"})
        self.assertIn("Itinavis/app/vcruntime140.dll", files.values())
        self.assertEqual(len(files), 26)
        _, cabinet = native.wix_source(self.package, "1.2.3-rc.2", modules)
        self.assertEqual(set(cabinet.values()), set(files) - {"vcruntime140.dll", "app/vcruntime140.dll"})
        path = self.root / names[1]
        with zipfile.ZipFile(path, "w") as archive:
            for name in files.values():
                archive.writestr(name, "fixture")
        release.verify_payload(path)
        with zipfile.ZipFile(path, "a") as archive:
            archive.writestr("Itinavis/Install.cmd", "unexpected")
        with self.assertRaisesRegex(ValueError, "Incorrect portable"):
            release.verify_payload(path)

    def test_windows_upgrade_keeps_shortcut_components_in_place(self):
        for modules in ({}, build.catalog("dll")):
            tree, _ = native.wix_source(self.package, "0.5.2", modules)
            self.assertEqual(tree.find("Package/MajorUpgrade").get("Schedule"), "afterInstallExecute")
            create = tree.find("Package/InstallExecuteSequence/CreateShortcuts")
            self.assertEqual(create.get("Condition"), "NOT WIX_UPGRADE_DETECTED")
            for name in ("StartMenu", "Desktop"):
                component = tree.find(f".//Component[@Id='{name}Shortcut']")
                key = component.find("RegistryValue[@KeyPath='yes']")
                self.assertEqual((key.get("Root"), key.get("Key"), key.get("Name")),
                                 ("HKMU", r"Software\Itinavis", name + "Shortcut"))
                link = component.find("Shortcut")
                self.assertEqual(link.get("Target"), "[#F_itinavis_ui.exe]")
                self.assertIsNone(link.get("Icon"))

    def test_windows_wizard_and_plugin_dependencies(self):
        for modules in ({}, build.catalog("dll")):
            tree, _ = native.wix_source(self.package, "1.2.3", modules)
            self.assertIsNotNone(tree.find(".//Shortcut[@Directory='ProgramMenuFolder']"))
            self.assertIsNotNone(tree.find(".//Feature[@Id='Desktop'][@Level='2']/ComponentRef[@Id='DesktopShortcut']"))
            self.assertEqual(tree.find("Package").get("Scope"), "perUserOrMachine")
            self.assertIsNotNone(tree.find(".//UI/EmbeddedUI[@SourceFile='Setup.dll']"))
            self.assertIsNotNone(tree.find(".//Feature[@Id='StartMenu'][@Level='1']/ComponentRef[@Id='StartMenuShortcut']"))
            for sequence in ["InstallUISequence", "InstallExecuteSequence"]:
                self.assertIsNotNone(tree.find(f".//{sequence}/Custom[@Action='RestoreInstallation'][@Before='FindRelatedProducts']"))
            self.assertEqual({value.get("Name") for value in tree.findall(".//RegistryValue[@Root='HKMU']")},
                             {"DesktopShortcut", "StartMenuShortcut", "InstallFolder"})
            self.assertIsNotNone(tree.find(".//SetProperty[@Id='ARPINSTALLLOCATION'][@Value='[INSTALLFOLDER]']"))
        feature = tree.find(".//Feature[@Id='PLUGIN_SFTP']")
        self.assertEqual(len(feature.findall("ComponentRef")), 2)

    def test_appdir_only_ships_runtime_and_notices(self):
        modules = self.stage()
        links = patch.object(Path, "symlink_to") if os.name == "nt" else contextlib.nullcontext()
        with links:
            root = native.appdir(self.package, build.icon_images()[256])
        files = {path.relative_to(root).as_posix() for path in root.rglob("*") if path.is_file()}
        expected = {"AppRun", "itinavis.desktop", "itinavis.png", "usr/bin/itinavis-cli", "usr/bin/itinavis-ui"}
        expected.update("usr/bin/plugins/" + module["file"] for module in modules.values())
        expected.update("usr/share/doc/itinavis/" + name for name in native.NOTICES)
        if os.name != "nt":
            expected.add(".DirIcon")
        self.assertEqual(files, expected)

    def test_wix_setup_reuses_the_tool_and_repairs_a_missing_extension(self):
        def install_tool(command, **kwargs):
            if command[0] == "dotnet":
                self.assertEqual(command[1:6], ["tool", "install", "wix", "--version", native.WIX_VERSION])
                folder = command[command.index("--tool-path") + 1]
                folder.mkdir(parents=True)
                (folder / "wix.exe").touch()
            else:
                self.assertEqual(command[0], kwargs["cwd"] / "wix.exe")
                self.assertEqual(command[1:3], ["extension", "add"])
                name, version = command[3].split("/")
                folder = kwargs["cwd"] / ".wix/extensions" / name / version / "wixext5"
                folder.mkdir(parents=True, exist_ok=True)
                (folder / (name + ".dll")).touch()
            return subprocess.CompletedProcess(command, 0)

        with patch("native.shutil.which", return_value="dotnet"), \
                patch("native.wix_version", side_effect=lambda path: native.WIX_VERSION if path.exists() else None), \
                patch("native.subprocess.run", side_effect=install_tool) as run:
            wix, extensions = native.ensure_wix(self.root)
            self.assertEqual(wix, self.release / "wix/wix.exe")
            self.assertEqual(run.call_count, 3)
            self.assertEqual([dll.stem for dll in extensions[1::2]], list(native.WIX_EXTENSIONS))
            run.reset_mock()
            self.assertEqual(native.ensure_wix(self.root), (wix, extensions))
            run.assert_not_called()
            extensions[-1].unlink()
            native.ensure_wix(self.root)
            self.assertEqual(run.call_count, 1)
            self.assertTrue(extensions[-1].is_file())

    def test_wix_version_accepts_build_metadata(self):
        tool = self.root / "wix.exe"
        tool.touch()
        with patch("native.subprocess.run", return_value=subprocess.CompletedProcess([], 0, "5.0.2+aa65968c\n")):
            self.assertEqual(native.wix_version(tool), "5.0.2")

    def test_wix_reports_missing_sdk_and_failed_install(self):
        with patch("native.shutil.which", return_value=None), self.assertRaisesRegex(SystemExit, ".NET SDK"):
            native.ensure_wix(self.root)
        with patch("native.shutil.which", return_value="dotnet"), \
                patch("native.subprocess.run", return_value=subprocess.CompletedProcess([], 1)), \
                self.assertRaisesRegex(SystemExit, "NuGet"):
            native.ensure_wix(self.root)

    @patch("legacy.sys.platform", "darwin")
    def test_macos_packaging_backport(self):
        script = self.root / "packaging/native.py"
        script.parent.mkdir()
        original = b'        "icon": "test.icns", "hide_extensions": [app.name],\n'
        script.write_bytes(original)
        old = script.with_name("build.py")
        old.write_bytes(b"pass\n")
        legacy.prepare(self.root, self.release, "0.4.2")
        self.assertIn(b"dmgbuild==1.6.7", old.read_bytes())
        self.assertEqual(script.read_bytes(), original)
        old.write_bytes(b"pass\n")
        legacy.prepare(self.root, self.release, "0.4.1")
        self.assertEqual(script.read_bytes(), b'        "icon": "test.icns",\n')

    @patch("legacy.sys.platform", "win32")
    def test_legacy_windows_uses_the_prepared_wix_directory(self):
        script = self.root / "packaging/native.py"
        script.parent.mkdir()
        script.write_bytes(b'local = scratch.parent / "wix/wix.exe"')
        with patch("legacy.ensure_wix", return_value=(self.release / "wix/wix.exe", [])):
            legacy.prepare(self.root, self.root, "0.4.2")
        self.assertEqual(script.read_bytes(), b'local = scratch.parent / "release/wix/wix.exe"')

    @unittest.skipUnless(sys.platform == "darwin", "requires Foundation and AppKit")
    def test_applications_alias_is_portable_and_has_an_icon(self):
        from mac_alias import bookmark

        link = self.root / "Applications"

        def verify_failure(message):
            result = subprocess.run(["/usr/bin/osascript", "-l", "JavaScript", native.HERE / "dmg.js",
                                     "verify", link], capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(message, result.stderr)

        raw = native.applications_bookmark()
        alias = bookmark.Bookmark.from_bytes(raw)
        data = alias.tocs[0][1]
        self.assertEqual(data[bookmark.kBookmarkPath], ["Applications"])
        self.assertTrue(data[bookmark.kBookmarkVolumeIsRoot])
        self.assertNotIn(bookmark.kBookmarkVolumeUUID, data)
        self.assertNotIn(bookmark.kBookmarkCNIDPath, data)
        link.write_bytes(raw)
        native.dmg_artwork("shortcut", link)
        native.dmg_artwork("verify", link)
        subprocess.run(["xattr", "-s", "-d", "com.apple.ResourceFork", link], check=True)
        verify_failure(b"Missing Applications alias icon")
        original = link.rename(self.root / "original")
        link.write_bytes(original.read_bytes())
        verify_failure(b"Expected a Finder alias")
        data[bookmark.kBookmarkPath] = ["Users"]
        link.write_bytes(alias.to_bytes())
        native.dmg_artwork("shortcut", link)
        verify_failure(b"does not open /Applications")

    def test_dmg_detach_retries_only_temporary_busy_errors(self):
        mount = self.root / "mounted"
        busy = subprocess.CalledProcessError(native.errno.EBUSY, "hdiutil")
        denied = subprocess.CalledProcessError(native.errno.EACCES, "hdiutil")
        with patch("native.time.sleep"), patch("native.subprocess.run") as run:
            run.side_effect = [busy, None]
            native.detach_dmg(mount)
            self.assertEqual(run.call_count, 2)
            run.reset_mock()
            run.side_effect = denied
            with self.assertRaises(subprocess.CalledProcessError):
                native.detach_dmg(mount)
            self.assertEqual(run.call_count, 1)
            run.reset_mock()
            run.side_effect = busy
            with self.assertRaises(subprocess.CalledProcessError):
                native.detach_dmg(mount)
            self.assertEqual(run.call_count, 4)

    def test_dmg_layout_and_detach_on_failed_launch(self):
        modules = self.stage(mac=True)
        volume = self.root / "volume"
        mounted = self.root / "mounted"

        def run(command, **kwargs):
            if command[-2:] == ["background", self.root / "arrow.tiff"]:
                (self.root / "arrow.tiff").write_bytes(b"arrow only")
            if command[:2] == ["hdiutil", "attach"]:
                shutil.copytree(volume, mounted, symlinks=True)

        def create(path, title, *, settings):
            self.assertEqual(settings["files"], [str(volume / "Itinavis.app"), str(volume / "Applications")])
            self.assertNotIn("symlinks", settings)
            self.assertNotIn("Itinavis.app", settings.get("hide_extensions", []))
            self.assertEqual(Path(settings["background"]).read_bytes(), b"arrow only")
            self.assertEqual(settings["window_rect"][1], (640, 320))
            self.assertEqual(settings["icon_size"], 128)
            self.assertEqual(settings["icon_locations"], {"Itinavis.app": (140, 120), "Applications": (500, 120)})
            (volume / ".background.tiff").touch()

        builder = MagicMock(build_dmg=create)
        store = MagicMock()
        view = {"iconSize": 128, "arrangeBy": "none", "backgroundType": 2, "backgroundImageAlias": b"alias"}
        window = {"ShowToolbar": False, "ShowSidebar": False, "WindowBounds": "{{100, 100}, {640, 320}}"}
        store.DSStore.open.return_value.__enter__.return_value = {
            ".": {"icvp": view, "bwsp": window},
            "Itinavis.app": {"Iloc": (140, 120)}, "Applications": {"Iloc": (500, 120)},
        }

        with (
            patch("native.subprocess.run", side_effect=run) as commands,
            patch.dict("sys.modules", {"dmgbuild": builder, "ds_store": store}),
            patch("native.applications_bookmark", return_value=b"bookmark"),
            patch("native.check_cli", side_effect=ValueError("test launch")),
        ):
            with self.assertRaisesRegex(ValueError, "test launch"):
                native.dmg(self.package, self.root / "fixture.dmg", modules)
            commands.assert_any_call(["/usr/bin/osascript", "-l", "JavaScript", native.HERE / "dmg.js",
                                      "shortcut", volume / "Applications"], check=True)
            window["WindowBounds"] = "{{100, 100}, {640, 240}}"
            with self.assertRaisesRegex(ValueError, "Finder layout"):
                native.verify_finder_layout(mounted)
            window["WindowBounds"] = "{{100, 100}, {640, 320}}"
            view["arrangeBy"] = "name"
            with self.assertRaisesRegex(ValueError, "Finder layout"):
                native.verify_finder_layout(mounted)
        commands.assert_any_call(["codesign", "--verify", "--deep", "--strict", mounted / "Itinavis.app"],
                                 check=True)
        commands.assert_called_with(["hdiutil", "detach", mounted], check=True)
        self.assertEqual({p.name for p in volume.iterdir()}, {"Applications", "Itinavis.app", ".background.tiff"})
        resources = volume / "Itinavis.app/Contents/Resources"
        commands.assert_any_call(["/usr/bin/osascript", "-l", "JavaScript", native.HERE / "dmg.js",
                                  "verify", mounted / "Applications"], check=True)
        self.assertEqual((resources / "ThirdPartyNotices.txt").read_bytes(),
                         (self.package / "ThirdPartyNotices.txt").read_bytes())
        self.assertEqual({p.name for p in resources.iterdir()}, {*native.NOTICES, "Itinavis.icns"})

    def release_packages(self, version="1.2.3"):
        self.enterContext(patch("signing.PUBLIC", self.root / "update.pub"))
        self.enterContext(patch("signing.PRIVATE", self.root / "update.key"))
        self.enterContext(patch.dict(os.environ, ITINAVIS_UPDATE_KEY=""))
        signing.initialize()
        out = self.root / "downloads"
        out.mkdir()
        windows, linux, mac = release.TARGETS
        msi, portable = native.filenames(windows, version, "stable")
        (out / msi).write_bytes(bytes.fromhex("D0CF11E0A1B11AE1"))
        with zipfile.ZipFile(out / portable, "w") as archive:
            for name in native.portable_files(build.catalog("dll")).values():
                archive.writestr(name, "fixture")
        dmg, = native.filenames(mac, version, "stable")
        (out / dmg).write_bytes(b"koly" + bytes(508))
        image, = native.filenames(linux, version, "stable")
        runtime = bytes(native.RUNTIME_SIZE)
        (out / image).write_bytes(runtime + b"hsqs")
        self.enterContext(patch("release.RUNTIME_SHA256", hashlib.sha256(runtime).hexdigest()))
        return out

    def test_website_rejects_moved_tag_before_staging(self):
        with (
            patch("distribute.ROOT", self.root),
            patch("distribute.tag_info", return_value=("abc", "1.2.3", "stable")),
            patch.object(sys, "argv", ["distribute.py", "website", "v1.2.3", "--commit", "def"]),
            self.assertRaisesRegex(ValueError, "tag moved"),
        ):
            distribute.main()
        self.assertFalse((self.root / "target/releases").exists())

    def test_website_index_is_signed_stable_and_preserves_previous_versions(self):
        source = self.release_packages("1.2.9")
        names = website.packages("1.2.9")
        web = self.root / "updates"
        notes = website.release_notes(
            "Changes since v1.2.8\n--------------------\n\n- One\n- Two\n\n"
            "Изменения с v1.2.8\n------------------\n\n- Один\n- Два\n")
        self.assertEqual(notes, {"en": "- One\n- Two", "ru": "- Один\n- Два"})
        self.assertEqual(website.release_notes(
            "Changes since v1.2.8\n--------------------\n\n- One\n\n"
            "Изменения с v1.2.8\n------------------\n\n- Один\n\n"
            "自 v1.2.8 以来的更改\n--------------\n\n- 一\n"),
            {"en": "- One", "ru": "- Один", "zh": "- 一"})
        website.prepare(source, "1.2.9", web, notes)
        website.prepare(source, "1.2.9", web, notes)
        for name in names:
            (source / name).rename(source / name.replace("1.2.9", "1.2.10"))
        website.prepare(source, "1.2.10", web)
        index = web / "index.json"
        signing.verify_signature(index)
        original = index.read_bytes()
        data = json.loads(original)
        self.assertEqual(data["schema"], 2)
        self.assertEqual([v["version"] for v in data["versions"]], ["1.2.10", "1.2.9"])
        for entry in data["versions"]:
            self.assertEqual(entry, {"version": entry["version"], "branch": "1.2.x"})
            path = web / ("v" + entry["version"]) / "metadata.json"
            signing.verify_signature(path)
            metadata = json.loads(path.read_bytes())
            self.assertEqual(metadata["version"], entry["version"])
            self.assertEqual(metadata["notes"], notes if entry["version"] == "1.2.9" else {})
            self.assertEqual(len(metadata["assets"]), 4)
            for asset in metadata["assets"]:
                path = web / ("v" + entry["version"]) / asset["name"]
                signing.verify_signature(path)
                self.assertEqual(asset["size"], path.stat().st_size)
                self.assertEqual(asset["sha256"], install.digest(path))
        with self.assertRaisesRegex(ValueError, "stable"):
            website.prepare(source, "1.2.11-rc.1", web)
        previous = web / "v1.2.9/metadata.json"
        signed = previous.read_bytes()
        previous.write_bytes(signed + b" ")
        with self.assertRaisesRegex(ValueError, "Invalid update signature"):
            website.prepare(source, "1.2.10", web)
        self.assertEqual(index.read_bytes(), original)
        previous.write_bytes(signed)
        with (source / names[0].replace("1.2.9", "1.2.10")).open("ab") as file:
            file.write(b"changed")
        with self.assertRaisesRegex(ValueError, "different bytes"):
            website.prepare(source, "1.2.10", web)
        self.assertEqual(index.read_bytes(), original)
        index.write_bytes(original + b" ")
        with self.assertRaisesRegex(ValueError, "Invalid update signature"):
            signing.verify_signature(index)

    def run_verify(self, *args):
        with (
            patch("distribute.ROOT", self.root),
            patch("distribute.tag_info", return_value=("abc", "1.2.3", "stable")),
            patch.object(sys, "argv", ["distribute.py", "verify", "v1.2.3", *args]),
            patch("distribute.subprocess.run", side_effect=AssertionError("verify must stay offline")),
        ):
            distribute.main()

    def test_verify_signs_and_checks_all_four_packages_offline(self):
        packages = self.release_packages()
        names = {path.name for path in packages.iterdir()}
        for name in names:
            (packages / (name + ".sha256")).write_text(f"{install.digest(packages / name)}  {name}\n")
        out = self.root / "target/releases/v1.2.3"
        out.mkdir(parents=True)
        for target in release.TARGETS:
            distribute.bundle(out / f"v1.2.3-{target}.zip", packages, "abc", "1.2.3", "stable", target)
        before = {path.name: install.digest(path) for path in out.iterdir()}
        with patch("signing.verify_signature", wraps=signing.verify_signature) as verify:
            self.run_verify()
            self.assertEqual({call.args[0].name for call in verify.call_args_list}, names)
        self.assertEqual({path.name: install.digest(path) for path in out.iterdir()}, before)
        signing.PUBLIC.write_bytes(bytes(32))
        with self.assertRaisesRegex(ValueError, "does not match"):
            self.run_verify()
        signing.PRIVATE.unlink()
        with self.assertRaisesRegex(ValueError, "ITINAVIS_UPDATE_KEY"):
            self.run_verify()

    def test_verify_accepts_the_release_secret_without_a_private_key_file(self):
        packages = self.release_packages()
        paths = list(packages.iterdir())
        os.environ["ITINAVIS_UPDATE_KEY"] = signing.PRIVATE.read_text("ascii")
        signing.PRIVATE.unlink()
        with patch("signing.verify_signature", wraps=signing.verify_signature) as verify:
            self.run_verify("--packages", str(packages))
            self.assertEqual({call.args[0] for call in verify.call_args_list}, set(paths))
        self.assertEqual(set(packages.iterdir()), set(paths))

    def test_verify_checks_existing_signatures_without_replacing_them(self):
        packages = self.release_packages()
        paths = list(packages.iterdir())
        with self.assertRaisesRegex(ValueError, "Missing"):
            self.run_verify("--signed-packages", str(packages))
        signing.sign_packages(paths)
        signing.PRIVATE.unlink()
        self.run_verify("--signed-packages", str(packages))
        sig = next(packages.glob("*.sig"))
        sig.write_bytes(bytes(64))
        with self.assertRaisesRegex(ValueError, "Invalid update signature"):
            self.run_verify("--signed-packages", str(packages))
        self.assertEqual(sig.read_bytes(), bytes(64))
        sig.unlink()
        with self.assertRaisesRegex(ValueError, "Missing"):
            self.run_verify("--signed-packages", str(packages))

    def test_publish_checks_the_downloaded_draft_before_making_it_public(self):
        packages = self.release_packages()
        actions = []
        uploaded = {}

        def output(*args):
            return "true" if args[:3] == ("gh", "release", "view") else "tag"

        def gh(command, **kwargs):
            self.assertEqual(command[:2], ["gh", "release"])
            actions.append(command[2])
            if command[2] == "upload":
                for path in command[command.index("--clobber") + 1:]:
                    uploaded[path.name] = path.read_bytes()
            elif command[2] == "download":
                dest = Path(command[-1])
                for name, data in uploaded.items():
                    (dest / name).write_bytes(data)
                if corrupt:
                    next(dest.glob("*.dmg.sig")).write_bytes(bytes(64))
            elif command[2] == "edit":
                self.assertIn("--draft=false", command)

        with (
            patch("distribute.output", side_effect=output),
            patch("distribute.tag_info", return_value=("abc", "1.2.3", "stable")),
            patch("distribute.subprocess.run", side_effect=gh),
        ):
            corrupt = True
            with self.assertRaisesRegex(ValueError, "Invalid update signature"):
                distribute.publish(packages, "abc", "1.2.3", "stable")
            self.assertEqual(actions, ["upload", "download"])
            actions.clear()
            corrupt = False
            distribute.publish(packages, "abc", "1.2.3", "stable")
            self.assertEqual(actions, ["upload", "download", "edit"])

    def test_draft_requires_all_four_signatures_bound_to_the_asset_names(self):
        out = self.release_packages()
        names = [path.name for path in out.iterdir()]
        signing.sign_packages(list(out.iterdir()))
        reference = self.root / "original"
        shutil.copytree(out, reference)

        def verify():
            release.verify_assets(out, "1.2.3", "stable", reference=reference, checksums=False, signed=True)

        verify()
        for name in names:
            sig = out / (name + ".sig")
            original = sig.read_bytes()
            sig.unlink()
            with self.assertRaisesRegex(ValueError, "Missing"):
                verify()
            sig.write_bytes(bytes(64))
            with self.assertRaisesRegex(ValueError, "Invalid update signature"):
                verify()
            sig.write_bytes(original)
        msi = next(out.glob("*.msi")).name
        renamed = self.root / msi.replace("1.2.3", "1.2.4")
        shutil.copy(out / msi, renamed)
        shutil.copy(out / (msi + ".sig"), str(renamed) + ".sig")
        with self.assertRaisesRegex(ValueError, "Invalid update signature"):
            signing.verify_signature(renamed)
        (reference / msi).write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "differs"):
            verify()

    def test_release_matrix(self):
        rows = distribute.matrix("all")["include"]
        self.assertEqual(len(rows), 3)
        self.assertEqual({row["target"] for row in rows}, set(release.TARGETS))
        self.assertEqual(distribute.matrix("macos")["include"],
                         [{"os": "macos-15", "target": "aarch64-apple-darwin"}])

    def test_transfer_one_bundle_and_require_exact_commit(self):
        self.stage(mac=True)
        args = ("1.2.3", "stable", distribute.MACOS)
        name, = native.filenames(distribute.MACOS, *args[:2])
        self.assertTrue(name.endswith(".dmg"))
        (self.root / name).write_bytes(b"koly" + bytes(508))
        (self.root / (name + ".sha256")).write_text(f"{install.digest(self.root/name)}  {name}")
        path = self.root / "transfer.zip"
        distribute.bundle(path, self.root, "abc", *args)
        dest = self.root / "collected"
        dest.mkdir()
        with self.assertRaisesRegex(ValueError, "commit"):
            distribute.collect(path, dest, "def", *args)
        distribute.collect(path, dest, "abc", *args)
        release.verify_assets(dest, *args[:2], [distribute.MACOS])

    def test_do_not_modify_a_published_release(self):
        with patch("distribute.output", side_effect=["tag", "tag", "false"]), \
                patch("distribute.tag_info", return_value=("abc", "1.2.3", "stable")), \
                patch("distribute.subprocess.run") as run:
            with self.assertRaisesRegex(ValueError, "already published"):
                distribute.publish(self.root, "abc", "1.2.3", "stable")
            run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
