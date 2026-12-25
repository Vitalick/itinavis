English | [Русский](README.ru.md)

<div align="center">

<img src="docs/images/itinavis.png" width="92" alt="">

# Itinavis

**A dual-pane file manager and SSH client for Windows, macOS and Linux**

[Download Itinavis](https://github.com/Vitalick/itinavis/releases) · [Install](docs/USER_GUIDE.md#profiles-portable-use-and-installation) · [User guide](docs/USER_GUIDE.md) · [Command line](crates/itinavis-cli/README.md)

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

**More in the guide**

[Drag a tab to split a pane](docs/USER_GUIDE.md#move-a-tab-into-a-new-pane) · [Switch between SSH and SFTP](docs/USER_GUIDE.md#switch-between-ssh-and-sftp-in-the-same-folder) · [Quick preview over SFTP](docs/USER_GUIDE.md#preview-files-over-sftp)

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
