<div align="center">

<img src="docs/images/itinavis.png" width="112" alt="">

[English](README.md) | [Русский](README.ru.md) | 简体中文

# Itinavis

**集双窗格文件管理与本地、远程终端于一体**

[![版本](https://img.shields.io/github/v/release/Vitalick/itinavis?label=%E7%89%88%E6%9C%AC&color=5962ed)](https://github.com/Vitalick/itinavis/releases/latest)
[![下载量](https://img.shields.io/github/downloads/Vitalick/itinavis/total?label=%E4%B8%8B%E8%BD%BD%E9%87%8F&color=248351)](https://github.com/Vitalick/itinavis/releases)
[![平台 Windows | macOS | Linux](https://img.shields.io/static/v1?label=%E5%B9%B3%E5%8F%B0&message=Windows%20%7C%20macOS%20%7C%20Linux&color=0078d4)](https://github.com/Vitalick/itinavis/releases)
[![许可证 GPL-3.0-only](https://img.shields.io/static/v1?label=%E8%AE%B8%E5%8F%AF%E8%AF%81&message=GPL-3.0-only&color=14766f)](LICENSE)

[📦 下载 Itinavis](https://github.com/Vitalick/itinavis/releases) · [✨ 功能](#功能) · [🔧 安装](docs/USER_GUIDE.zh.md#配置便携模式和安装) · [📖 用户指南](docs/USER_GUIDE.zh.md) · [⌨ 命令行](crates/itinavis-cli/README.zh.md)

<img src="docs/images/overview-zh.png" width="100%" alt="Itinavis 深色和浅色界面对比，SSH 终端中显示 status.txt 的内容，旁边是对应的 SFTP 目录">

</div>

Itinavis 是一款双窗格文件管理器。将本地目录和服务器目录并排打开，即可在两者之间传输文件，在同一窗口中执行命令。每次发送命令时，都可以选择接收命令的终端。通过[插件](PLUGINS.zh.md)可以预览更多文件类型，连接其他存储服务。

感谢 [GPUI Kit](https://gpui-kit.com/) 团队，Itinavis 可以使用原生界面，无需嵌入浏览器引擎。

<a name="功能"></a>

## ✨ 功能

[终端](#终端) · [文件与传输](#文件与传输) · [标签页、窗格与窗口](#标签页窗格与窗口)

<a name="终端"></a>

### 💻 终端

打开本地 shell，或者使用 SSH、Telnet（可选 TLS）或原始 TCP 连接远程主机。还可以使用串口、本地管道和套接字。

<table>
<tr>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.zh.md#在多台服务器上运行命令">向多个终端发送命令</a></strong>
    <p>选择两个 SSH 终端，在底部命令栏中输入 <code>hostname</code>，按 <kbd>Enter</kbd> 即可看到两台服务器的名称。</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/hostname-en.png">
      <img src="docs/images/hostname-demo-en.png" width="100%" alt="两个终端分别返回 web-01 和 build-02">
    </picture>
  </td>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.zh.md#使用直接输入">同时在多个终端中输入</a></strong>
    <p>在命令栏中启用直接输入。每次按键都会发送到两个终端。点击任一标签页即可暂停。</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/direct-en.png">
      <img src="docs/images/direct-demo-en.png" width="100%" alt="两个终端同时显示输入的 pwd，随后暂停同步输入">
    </picture>
  </td>
</tr>
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.zh.md#运行和固定命令">运行带参数的命令</a></strong>
    <p>点击已固定的命令，为 <code>{{value}}</code> 输入 <code>status.txt</code>。终端会显示文件内容。</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/parameter-en.png">
      <img src="docs/images/parameter-demo-en.png" width="100%" alt="已固定的 Read file 命令接收参数 status.txt 并输出构建状态">
    </picture>
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.zh.md#在同一文件夹中切换-ssh-和-sftp">在 SSH 和 SFTP 之间切换</a></strong>
    <p>在 SFTP 中打开 shell 当前目录。浏览到另一个目录后，确认执行 <code>cd</code>，让 shell 切换到该目录。</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/linked-en.png">
      <img src="docs/images/linked-demo-en.png" width="100%" alt="从 SSH 在 SFTP 中打开 archive 目录，再将 shell 切换到上级目录">
    </picture>
  </td>
</tr>
</table>

<a name="文件与传输"></a>

### 📁 文件与传输

在相邻窗格中使用本地目录、SFTP、WebDAV 和 S3。FTP、FTPS、HTTPS 直链及已配置的 rclone 远程存储仅支持读取。明文 HTTP 仅可用于 localhost。

<table>
<tr>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.zh.md#将文件复制到服务器">通过 SFTP 复制文件</a></strong>
    <p>在左侧选择 <code>website.zip</code> 并按 <kbd>F5</kbd>。检查右侧的服务器目录，然后确认复制。</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/sftp-copy-en.png">
      <img src="docs/images/sftp-copy-demo-en.png" width="100%" alt="选择文件，确认目标目录，在操作列表中查看传输进度">
    </picture>
  </td>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.zh.md#通过-sftp-预览文件">快速预览 SFTP 文件</a></strong>
    <p>按 <kbd>Ctrl</kbd>+<kbd>Q</kbd>，在列表中移动光标。相邻窗格会预览选中的文件。</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/preview-en.png">
      <img src="docs/images/preview-demo-en.png" width="100%" alt="选中 status.txt 后，预览内容从发布检查清单变为构建报告">
    </picture>
  </td>
</tr>
<tr>
  <td colspan="2" valign="top">
    <strong><a href="docs/USER_GUIDE.zh.md#调整任务顺序和限制传输速度">传输队列和限速</a></strong>
    <p>按 <kbd>Ctrl</kbd>+<kbd>J</kbd> 打开队列。将紧急传输任务上移，并设置所有窗口共用的速度上限。</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/queue-en.png">
      <img src="docs/images/queue-demo-en.png" width="100%" alt="将 website.zip 移到 photos.zip 前面，并将速度上限设为 2048 KiB/s">
    </picture>
  </td>
</tr>
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.zh.md#批量重命名文件">批量重命名和撤销</a></strong>
    <p>为每张照片的文件名添加日期和序号。可以预览更改，也可以在关闭标签页前撤销操作。</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/batch-en.png">
      <img src="docs/images/batch-demo-en.png" width="100%" alt="预览命名规则，将其应用于六张照片，然后恢复原来的文件名">
    </picture>
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.zh.md#查看磁盘使用分布图">磁盘空间占用图</a></strong>
    <p>目录占用的空间越多，在图中所占的面积就越大。双击目录可查看各文件和子目录的大小。</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/space-en.png">
      <img src="docs/images/space-demo-en.png" width="100%" alt="在磁盘空间占用图中打开 Video，然后返回上级目录">
    </picture>
  </td>
</tr>
</table>

<a name="标签页窗格与窗口"></a>

### 🧩 标签页、窗格与窗口

将目录和终端并排放置，或分布在多个窗口中。移动标签页时，目录保持打开，终端会话也会继续运行。

<table>
<tr>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.zh.md#将标签页移到新窗格">将窗口一分为二</a></strong>
    <p>将标签页拖到窗格底部或侧边。会话保持连接，之前选中的命令接收端也会保留。</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/tab-drag-en.png">
      <img src="docs/images/tab-drag-demo-en.png" width="100%" alt="bash (1) 标签页移到下方窗格，两个接收端仍有下划线标记">
    </picture>
  </td>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.zh.md#将四个标签页分到四个窗格">将四个标签页排列成网格</a></strong>
    <p>把一个标签页拖到右侧边缘，再分别将一个标签页拖到每列底部，就可以同时查看四个目录。</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/four-panes-en.png">
      <img src="docs/images/four-panes-demo-en.png" width="100%" alt="从原标签栏移出三个标签页，排成两行两列">
    </picture>
  </td>
</tr>
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.zh.md#连同所有标签页一起移动窗格">移动整个窗格</a></strong>
    <p>将带编号的手柄拖到另一个窗格的中央。两个窗格会交换位置，各自的标签页依然放在一起。</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/move-pane-en.png">
      <img src="docs/images/move-pane-demo-en.png" width="100%" alt="包含三个标签页的窗格与右侧窗格互换位置">
    </picture>
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.zh.md#调整四个窗格的大小">只调整四个窗格中的两个</a></strong>
    <p>按住分隔线半秒，再拖动高亮的线段。其余窗格保持原位。</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/workspace-en.png">
      <img src="docs/images/workspace-demo-en.png" width="100%" alt="先调整下方两个窗格的宽度，再调整右侧两个窗格的高度，分隔线重新对齐">
    </picture>
  </td>
</tr>
<tr>
  <td colspan="2" valign="top">
    <strong><a href="docs/USER_GUIDE.zh.md#在窗口之间移动标签页">将标签页移到独立窗口再移回</a></strong>
    <p>把标签页拖到窗口外。将它拖回原来的标签栏，新增的窗口就会关闭。</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/detach-en.png">
      <img src="docs/images/detach-demo-en.png" width="100%" alt="Design 目录在独立窗口中打开，然后返回原来的标签栏">
    </picture>
  </td>
</tr>
</table>

---

[🛠 从源代码构建](docs/BUILD.zh.md) · [🗺 路线图（俄文）](ROADMAP.md)

<a name="许可证"></a>

## 📜 许可证

版权所有 © 2026 Vitalii Neumoin 和 Itinavis 贡献者。

Itinavis 仅采用 GNU 通用公共许可证第 3 版（GPL-3.0-only）。

此许可证也适用于 Itinavis 的所有早期版本，
包括 v0.1.0、v0.2.0 以及项目的全部 Git 历史记录。
适用各自许可证的第三方组件除外。

详情请参阅 [LICENSE](LICENSE)。

<a name="支持开发"></a>

## 💛 支持开发

如果喜欢 Itinavis，欢迎[在 GitHub 上为项目加星](https://github.com/Vitalick/itinavis)，帮助更多人发现它。

你也可以[自愿捐赠任意金额](https://app.lava.top/vitum)。捐赠不包含任何付费服务。
