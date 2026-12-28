<div align="center">

<img src="docs/images/itinavis.png" width="112" alt="">

[English](README.md) | Русский | [简体中文](README.zh.md)

# Itinavis

**Двухпанельный файловый менеджер с локальными и удалёнными терминалами**

[![Релиз](https://img.shields.io/github/v/release/Vitalick/itinavis?label=%D0%A0%D0%B5%D0%BB%D0%B8%D0%B7&color=5962ed)](https://github.com/Vitalick/itinavis/releases/latest)
[![Скачивания](https://img.shields.io/github/downloads/Vitalick/itinavis/total?label=%D0%A1%D0%BA%D0%B0%D1%87%D0%B8%D0%B2%D0%B0%D0%BD%D0%B8%D1%8F&color=248351)](https://github.com/Vitalick/itinavis/releases)
[![Платформы Windows | macOS | Linux](https://img.shields.io/static/v1?label=%D0%9F%D0%BB%D0%B0%D1%82%D1%84%D0%BE%D1%80%D0%BC%D1%8B&message=Windows%20%7C%20macOS%20%7C%20Linux&color=0078d4)](https://github.com/Vitalick/itinavis/releases)
[![Лицензия GPL-3.0-only](https://img.shields.io/static/v1?label=%D0%9B%D0%B8%D1%86%D0%B5%D0%BD%D0%B7%D0%B8%D1%8F&message=GPL-3.0-only&color=14766f)](LICENSE)

[📦 Скачать Itinavis](https://github.com/Vitalick/itinavis/releases) · [✨ Возможности](#возможности) · [🔧 Установка](docs/USER_GUIDE.ru.md#профили-переносной-запуск-и-установка) · [📖 Руководство](docs/USER_GUIDE.ru.md) · [⌨ Командная строка](crates/itinavis-cli/README.ru.md)

<img src="docs/images/overview-ru.png" width="100%" alt="Itinavis в тёмной и светлой темах. В SSH-терминале открыт status.txt, рядом его папка на SFTP">

</div>

Itinavis - двухпанельный файловый менеджер в стиле Commander. Откройте рядом папку на компьютере и папку на сервере, переносите файлы между ними и запускайте команды в том же окне. Для каждой команды можно выбрать, в какие терминалы её отправить. [Плагины](PLUGINS.ru.md) добавляют просмотрщики файлов и поддержку других хранилищ.

Спасибо команде [GPUI Kit](https://gpui-kit.com/) за возможность сделать полностью нативный интерфейс без встроенного браузерного движка.

<a name="возможности"></a>

## ✨ Возможности

[Терминалы](#терминалы) · [Файлы и передачи](#файлы-и-передачи) · [Вкладки, панели и окна](#вкладки-панели-и-окна)

<a name="терминалы"></a>

### 💻 Терминалы

Откройте локальную оболочку или подключитесь по SSH, Telnet (с TLS или без него) или TCP. Также доступны последовательные порты, локальные каналы и сокеты.

<table>
<tr>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-выполнить-команду-на-нескольких-серверах">Одна команда в нескольких терминалах</a></strong>
    <p>Выберите два SSH-терминала. Введите <code>hostname</code> в строке внизу и нажмите <kbd>Enter</kbd>, чтобы узнать имена обоих серверов.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/hostname-en.png">
      <img src="docs/images/hostname-demo-en.png" width="100%" alt="На одну команду серверы отвечают web-01 и build-02">
    </picture>
  </td>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-включить-прямой-ввод">Прямой ввод в несколько терминалов</a></strong>
    <p>Включите прямой ввод в строке команд. Каждый символ сразу появится в обоих терминалах. Щелчок по вкладке приостановит рассылку.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/direct-en.png">
      <img src="docs/images/direct-demo-en.png" width="100%" alt="Буквы pwd появляются одновременно в обоих терминалах, затем рассылка приостанавливается">
    </picture>
  </td>
</tr>
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-запустить-и-закрепить-команду">Команда с параметром</a></strong>
    <p>Нажмите закреплённую команду и подставьте <code>status.txt</code> вместо <code>{{value}}</code>. В терминале появится содержимое файла.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/parameter-en.png">
      <img src="docs/images/parameter-demo-en.png" width="100%" alt="Команда «Прочитать» принимает status.txt и выводит статус сборки">
    </picture>
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-перейти-между-ssh-и-sftp-в-одной-папке">Из SSH в SFTP и обратно</a></strong>
    <p>Откройте в SFTP текущую папку терминала. Выберите другую папку и подтвердите <code>cd</code> в SSH.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/linked-en.png">
      <img src="docs/images/linked-demo-en.png" width="100%" alt="Переход из терминала в папку archive по SFTP и возврат в родительскую папку по SSH">
    </picture>
  </td>
</tr>
</table>

<a name="файлы-и-передачи"></a>

### 📁 Файлы и передачи

Работайте с локальными папками, SFTP, WebDAV и S3 в соседних панелях. FTP, FTPS, файлы по прямым ссылкам HTTPS и настроенные подключения rclone доступны только для чтения. Обычный HTTP работает только на localhost.

<table>
<tr>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-скопировать-файл-на-сервер">Копирование на сервер по SFTP</a></strong>
    <p>Выберите <code>website.zip</code> слева и нажмите <kbd>F5</kbd>. Проверьте папку на сервере справа и подтвердите копирование.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/sftp-copy-en.png">
      <img src="docs/images/sftp-copy-demo-en.png" width="100%" alt="Выбор файла, подтверждение папки и ход передачи в окне «Операции»">
    </picture>
  </td>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-быстро-просмотреть-файлы-по-sftp">Быстрый просмотр по SFTP</a></strong>
    <p>Нажмите <kbd>Ctrl</kbd>+<kbd>Q</kbd> и листайте файлы. Содержимое меняется в соседней панели.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/preview-en.png">
      <img src="docs/images/preview-demo-en.png" width="100%" alt="При переходе с release.txt на status.txt вместо списка задач появляется статус сборки">
    </picture>
  </td>
</tr>
<tr>
  <td colspan="2" valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#очередь-и-ограничение-скорости">Очередь и скорость передач</a></strong>
    <p>Откройте очередь сочетанием <kbd>Ctrl</kbd>+<kbd>J</kbd>. Поднимите срочную задачу выше и задайте общий лимит скорости для всех окон.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/queue-en.png">
      <img src="docs/images/queue-demo-en.png" width="100%" alt="Передача website.zip перемещается перед photos.zip, а лимит меняется на 2048 КиБ/с">
    </picture>
  </td>
</tr>
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#групповое-переименование">Переименование с откатом</a></strong>
    <p>Добавьте дату и номер к именам фотографий. Проверьте результат заранее или верните исходные имена до закрытия вкладки.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/batch-en.png">
      <img src="docs/images/batch-demo-en.png" width="100%" alt="Предпросмотр новых имён шести фотографий, применение маски и откат">
    </picture>
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#карта-занятого-места">Карта занятого места</a></strong>
    <p>Чем больше места занимает папка, тем крупнее её область на карте. Дважды щёлкните по папке, чтобы заглянуть внутрь.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/space-en.png">
      <img src="docs/images/space-demo-en.png" width="100%" alt="Открытие папки Video на карте занятого места и возврат к общей картине">
    </picture>
  </td>
</tr>
</table>

<a name="вкладки-панели-и-окна"></a>

### 🧩 Вкладки, панели и окна

Разместите папки и терминалы рядом или разнесите их по разным окнам. При переносе вкладок открытые папки и сеансы сохраняются.

<table>
<tr>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-перенести-вкладку-в-новую-панель">Разделите окно пополам</a></strong>
    <p>Перетащите вкладку к нижнему или боковому краю. Сеанс останется открытым, а получатели команд сохранятся.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/tab-drag-en.png">
      <img src="docs/images/tab-drag-demo-en.png" width="100%" alt="Вкладка bash (1) становится нижней панелью. Оба получателя остаются подчёркнутыми.">
    </picture>
  </td>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-разложить-четыре-вкладки-по-четырём-панелям">Из четырёх вкладок в четыре панели</a></strong>
    <p>Перетащите одну вкладку к правому краю, а затем ещё по одной к нижнему краю каждого столбца.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/four-panes-en.png">
      <img src="docs/images/four-panes-demo-en.png" width="100%" alt="Три перетаскивания превращают четыре вкладки в сетку из четырёх панелей">
    </picture>
  </td>
</tr>
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-перенести-панель-со-всеми-вкладками">Перенос целой панели</a></strong>
    <p>Потяните за ручку с номером в центр соседней панели. Панели поменяются местами вместе со всеми вкладками.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/move-pane-en.png">
      <img src="docs/images/move-pane-demo-en.png" width="100%" alt="Панель с тремя вкладками меняется местами с правой панелью">
    </picture>
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-изменить-размеры-четырёх-панелей">Измените размер двух панелей из четырёх</a></strong>
    <p>Удерживайте левую кнопку мыши полсекунды. Потяните подсвеченную часть разделителя. Остальные панели останутся на месте.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/workspace-en.png">
      <img src="docs/images/workspace-demo-en.png" width="100%" alt="Сначала меняется ширина нижних панелей, затем высота правых. При сближении границы выравниваются.">
    </picture>
  </td>
</tr>
<tr>
  <td colspan="2" valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#перенос-вкладок-между-окнами">Вкладка в отдельном окне и обратно</a></strong>
    <p>Вынесите вкладку за край окна, а затем верните на исходную полосу вкладок. Пустое окно закроется само.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/detach-en.png">
      <img src="docs/images/detach-demo-en.png" width="100%" alt="Папка «Дизайн» открывается в отдельном окне и возвращается на исходную полосу вкладок">
    </picture>
  </td>
</tr>
</table>

---

[🛠 Сборка из исходников](docs/BUILD.ru.md) · [🗺 Дорожная карта](ROADMAP.md)

<a name="лицензия"></a>

## 📜 Лицензия

Copyright © 2026 Vitalii Neumoin и участники проекта Itinavis.

Itinavis распространяется на условиях GNU General Public License только версии 3.0.

Лицензия также распространяется на все предыдущие версии Itinavis,
включая v0.1.0 и v0.2.0, и на всю историю Git проекта,
за исключением сторонних компонентов, на которые действуют собственные лицензии.

Подробности см. в файле [LICENSE](LICENSE).

<a name="поддержать-разработку"></a>

## 💛 Поддержать разработку

Если вам понравился Itinavis, вы можете [поставить звезду на GitHub](https://github.com/Vitalick/itinavis). Так вы поддержите разработку и поможете другим найти проект.

Можно также [пожертвовать любую удобную сумму](https://app.lava.top/vitum). Пожертвования добровольны и не предполагают платных услуг.
