English | [Русский](README.ru.md)

<div align="center">

<img src="docs/images/itinavis.png" width="92" alt="">

# Itinavis

**A dual-pane file manager and SSH client for Windows, macOS and Linux**

[Download Itinavis](https://github.com/Vitalick/itinavis/releases) · [Features](#features) · [Install](docs/USER_GUIDE.md#profiles-portable-use-and-installation) · [User guide](docs/USER_GUIDE.md) · [Command line](crates/itinavis-cli/README.md)

<img src="docs/images/overview-en.png" width="100%" alt="Itinavis in dark and light themes, with the SSH terminal showing status.txt beside its SFTP folder">

</div>

Work with local folders, SFTP and S3 side by side in a Commander-style orthodox file manager (OFM). Open several SSH terminals in the same window and send a command to just the servers you choose. [Plugins](PLUGINS.md) add file viewers and connections to other storage systems.

Thanks to the [GPUI Kit](https://gpui-kit.com/) team, Itinavis runs with a fully native interface, without an embedded browser engine.

## Copy a file to a server

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/copy-en.png">
  <img src="docs/images/copy-demo-en.png" alt="Selecting website.zip in Outbox, confirming the SFTP destination and checking the transfer in Operations">
</picture>

`website.zip` goes from the left pane to the server on the right. **Operations** shows the transfer progress.

[Copy a file over SFTP step by step](docs/USER_GUIDE.md#copy-a-file-to-a-server)

## Run a command on several servers

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/hostname-en.png">
  <img src="docs/images/hostname-demo-en.png" alt="Choosing two SSH terminals and sending hostname from the shared command bar">
</picture>

Send `hostname` once. Each underlined terminal shows its own answer, `web-01` or `build-02`.

[Choose recipients and send a command](docs/USER_GUIDE.md#run-a-command-on-several-servers)

## Features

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
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.md#switch-between-ssh-and-sftp-in-the-same-folder">From SSH to SFTP and back</a></strong>
    <p>Open the shell’s folder in SFTP. Browse to another folder and confirm <code>cd</code> to switch the shell to it.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/linked-en.png">
      <img src="docs/images/linked-demo-en.png" width="100%" alt="Opening the archive folder from SSH in SFTP, then switching the shell to its parent folder">
    </picture>
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.md#preview-files-over-sftp">Quick preview over SFTP</a></strong>
    <p>Press <kbd>Ctrl</kbd>+<kbd>Q</kbd> and move through the list. The next pane shows the selected file.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/preview-en.png">
      <img src="docs/images/preview-demo-en.png" width="100%" alt="The preview changes from a release checklist to a build report as the selection moves to status.txt">
    </picture>
  </td>
</tr>
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.md#use-direct-input">Type in several terminals at once</a></strong><br>
    Each selected terminal receives your keystrokes. Click inside one terminal to pause broadcasting.
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.md#run-and-pin-a-command">Commands with parameters</a></strong><br>
    Pin a command to the toolbar. Enter a new value for <code>{{value}}</code> each time you run it.
  </td>
</tr>
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.md#copy-and-inspect-s3-objects">File versions in S3</a></strong><br>
    Browse a bucket like a folder. With versioning enabled, check the history of a selected file.
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.md#reorder-jobs-and-limit-transfer-speed">Transfer queue</a></strong><br>
    Move an urgent transfer up the queue and set a shared speed limit across all windows.
  </td>
</tr>
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.md#rename-several-files">Batch rename with undo</a></strong><br>
    Add dates and sequence numbers to filenames. Preview the changes or undo them before closing the tab.
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.md#map-disk-usage">Disk usage map</a></strong><br>
    Spot the largest folders by their area on the map. Double-click one to see what’s inside.
  </td>
</tr>
</table>

---

[Build from source](docs/BUILD.md) · [Roadmap](ROADMAP.md)

## License

Copyright © 2026 Vitalii Neumoin and Itinavis contributors.

Itinavis is licensed under the GNU General Public License v3.0 only.

This license also applies to all previous versions of Itinavis,
including v0.1.0 and v0.2.0, and the project's entire Git history,
except for third-party components governed by their own licenses.

See [LICENSE](LICENSE) for details.

## Support development

If you find Itinavis useful, you can [donate any amount](https://app.lava.top/vitum). Donations are optional and do not include paid services.
