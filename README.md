<div align="center">

<img src="docs/images/itinavis.png" width="112" alt="">

English | [Русский](README.ru.md) | [简体中文](README.zh.md)

# Itinavis

**Dual-pane file manager with local and remote terminals**

[![Release](https://img.shields.io/github/v/release/Vitalick/itinavis?label=Release&color=5962ed)](https://github.com/Vitalick/itinavis/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Vitalick/itinavis/total?label=Downloads&color=248351)](https://github.com/Vitalick/itinavis/releases)
[![Platforms Windows | macOS | Linux](https://img.shields.io/static/v1?label=Platforms&message=Windows%20%7C%20macOS%20%7C%20Linux&color=0078d4)](https://github.com/Vitalick/itinavis/releases)
[![License GPL-3.0-only](https://img.shields.io/static/v1?label=License&message=GPL-3.0-only&color=14766f)](LICENSE)

[📦 Download Itinavis](https://github.com/Vitalick/itinavis/releases) · [✨ Features](#features) · [🔧 Install](docs/USER_GUIDE.md#profiles-portable-use-and-installation) · [📖 User guide](docs/USER_GUIDE.md) · [⌨ Command line](crates/itinavis-cli/README.md)

<img src="docs/images/overview-en.png" width="100%" alt="Itinavis in dark and light themes, with the SSH terminal showing status.txt beside its SFTP folder">

</div>

Itinavis is a Commander-style dual-pane file manager. Open a folder on your computer alongside one on a server, move files between them and run commands in the same window. Choose which terminals receive each command. [Plugins](PLUGINS.md) add file viewers and connections to other storage services.

Thanks to the [GPUI Kit](https://gpui-kit.com/) team, Itinavis runs with a fully native interface, without an embedded browser engine.

<a name="features"></a>

## ✨ Features

[Terminals](#terminals) · [Files and transfers](#files-and-transfers) · [Tabs, panes and windows](#tabs-panes-and-windows)

<a name="terminals"></a>

### 💻 Terminals

Open a local shell or connect over SSH, Telnet (with or without TLS) or raw TCP. You can also use serial ports, local pipes and sockets.

<table>
<tr>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.md#run-a-command-on-several-servers">Send a command to several terminals</a></strong>
    <p>Select two SSH terminals. Type <code>hostname</code> in the bottom command bar and press <kbd>Enter</kbd> to see both server names.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/hostname-en.png">
      <img src="docs/images/hostname-demo-en.png" width="100%" alt="The two terminals reply with web-01 and build-02">
    </picture>
  </td>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.md#use-direct-input">Type in several terminals at once</a></strong>
    <p>Turn on direct input in the command bar. Both terminals receive each keystroke. Click either tab to pause.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/direct-en.png">
      <img src="docs/images/direct-demo-en.png" width="100%" alt="The letters in pwd appear in both terminals before broadcasting pauses">
    </picture>
  </td>
</tr>
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.md#run-and-pin-a-command">Run a command with a parameter</a></strong>
    <p>Click a pinned command and enter <code>status.txt</code> for <code>{{value}}</code>. The terminal displays the contents of the file.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/parameter-en.png">
      <img src="docs/images/parameter-demo-en.png" width="100%" alt="The pinned Read file command takes status.txt as its argument and prints the build status">
    </picture>
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.md#switch-between-ssh-and-sftp-in-the-same-folder">From SSH to SFTP and back</a></strong>
    <p>Open the shell’s folder in SFTP. Browse to another folder and confirm <code>cd</code> to switch the shell to it.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/linked-en.png">
      <img src="docs/images/linked-demo-en.png" width="100%" alt="Opening the archive folder from SSH in SFTP, then switching the shell to its parent folder">
    </picture>
  </td>
</tr>
</table>

<a name="files-and-transfers"></a>

### 📁 Files and transfers

Work with local folders, SFTP, WebDAV and S3 side by side. FTP, FTPS, direct HTTPS links and configured rclone remotes are read-only. Plain HTTP works only on localhost.

<table>
<tr>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.md#copy-a-file-to-a-server">Copy a file over SFTP</a></strong>
    <p>Select <code>website.zip</code> on the left and press <kbd>F5</kbd>. Check the server folder on the right and confirm the copy.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/sftp-copy-en.png">
      <img src="docs/images/sftp-copy-demo-en.png" width="100%" alt="Selecting the file, confirming the destination and watching the transfer in Operations">
    </picture>
  </td>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.md#preview-files-over-sftp">Quick preview over SFTP</a></strong>
    <p>Press <kbd>Ctrl</kbd>+<kbd>Q</kbd> and move through the list. The next pane shows the selected file.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/preview-en.png">
      <img src="docs/images/preview-demo-en.png" width="100%" alt="The preview changes from a release checklist to a build report as the selection moves to status.txt">
    </picture>
  </td>
</tr>
<tr>
  <td colspan="2" valign="top">
    <strong><a href="docs/USER_GUIDE.md#reorder-jobs-and-limit-transfer-speed">Transfer queue and speed limit</a></strong>
    <p>Press <kbd>Ctrl</kbd>+<kbd>J</kbd> to open the queue. Move an urgent transfer up and set a shared speed limit for all windows.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/queue-en.png">
      <img src="docs/images/queue-demo-en.png" width="100%" alt="Moving website.zip ahead of photos.zip and setting a limit of 2048 KiB/s">
    </picture>
  </td>
</tr>
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.md#rename-several-files">Batch rename with undo</a></strong>
    <p>Add a date and a number to each photo name. Preview the changes or undo them before closing the tab.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/batch-en.png">
      <img src="docs/images/batch-demo-en.png" width="100%" alt="Previewing and applying a pattern to six photos, then restoring their original names">
    </picture>
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.md#map-disk-usage">Disk usage map</a></strong>
    <p>Larger folders take up more space on the map. Double-click one to see which files and subfolders account for its size.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/space-en.png">
      <img src="docs/images/space-demo-en.png" width="100%" alt="Opening Video in the disk usage map, then returning to the whole folder">
    </picture>
  </td>
</tr>
</table>

<a name="tabs-panes-and-windows"></a>

### 🧩 Tabs, panes and windows

Arrange folders and terminals side by side or spread them across windows. Moving a tab keeps its folder open or its terminal session running.

<table>
<tr>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.md#move-a-tab-into-a-new-pane">Split the window in two</a></strong>
    <p>Drag a tab to the bottom or side of a pane. The session stays open and your command recipients stay selected.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/tab-drag-en.png">
      <img src="docs/images/tab-drag-demo-en.png" width="100%" alt="The bash (1) tab becomes the lower pane. Both recipients stay underlined.">
    </picture>
  </td>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.md#turn-four-tabs-into-four-panes">Arrange four tabs in a grid</a></strong>
    <p>Drag one tab to the right edge. Drop another at the bottom of each column to see all four folders at once.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/four-panes-en.png">
      <img src="docs/images/four-panes-demo-en.png" width="100%" alt="Move three tabs out of the original strip to create a two-by-two grid">
    </picture>
  </td>
</tr>
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.md#move-a-pane-with-all-its-tabs">Move a whole pane</a></strong>
    <p>Drag the numbered handle to the center of another pane. The panes swap places, keeping their tabs together.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/move-pane-en.png">
      <img src="docs/images/move-pane-demo-en.png" width="100%" alt="A pane with three tabs trades places with the pane on the right">
    </picture>
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.md#resize-four-panes">Resize just two of four panes</a></strong>
    <p>Hold the left mouse button on a divider for half a second. Drag the highlighted segment. The other panes stay put.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/workspace-en.png">
      <img src="docs/images/workspace-demo-en.png" width="100%" alt="The bottom panes change width, then the right panes change height. The dividers snap back into line.">
    </picture>
  </td>
</tr>
<tr>
  <td colspan="2" valign="top">
    <strong><a href="docs/USER_GUIDE.md#move-tabs-between-windows">Take a tab out and bring it back</a></strong>
    <p>Drag a tab outside the window. Drop it back on the original tab strip to close the extra window.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/detach-en.png">
      <img src="docs/images/detach-demo-en.png" width="100%" alt="The Design folder opens in its own window, then returns to the original tab strip">
    </picture>
  </td>
</tr>
</table>

---

[🛠 Build from source](docs/BUILD.md) · [🗺 Roadmap (Russian)](ROADMAP.md)

<a name="license"></a>

## 📜 License

Copyright © 2026 Vitalii Neumoin and Itinavis contributors.

Itinavis is licensed under the GNU General Public License v3.0 only.

This license also applies to all previous versions of Itinavis,
including v0.1.0 and v0.2.0, and the project's entire Git history,
except for third-party components governed by their own licenses.

See [LICENSE](LICENSE) for details.

<a name="support-development"></a>

## 💛 Support development

If you like Itinavis, you can [give it a star on GitHub](https://github.com/Vitalick/itinavis). It’s a simple way to support the project and help others discover it.

You can also [donate any amount](https://app.lava.top/vitum). Donations are optional and do not include paid services.
