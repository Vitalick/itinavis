[English](README.md) | Русский

<div align="center">

<img src="docs/images/itinavis.png" width="92" alt="">

# Itinavis

**Двухпанельный файловый менеджер и SSH-клиент для Windows, macOS и Linux**

[Скачать Itinavis](https://github.com/Vitalick/itinavis/releases) · [Возможности](#возможности) · [Установка](docs/USER_GUIDE.ru.md#профили-переносной-запуск-и-установка) · [Руководство](docs/USER_GUIDE.ru.md) · [Командная строка](crates/itinavis-cli/README.ru.md)

<img src="docs/images/overview-ru.png" width="100%" alt="Itinavis в тёмной и светлой темах. В SSH-терминале открыт status.txt, рядом его папка на SFTP">

</div>

Открывайте локальные папки, SFTP и S3 рядом в файловом менеджере в стиле Commander (OFM). В том же окне можно открыть несколько SSH-терминалов и отправить команду только на выбранные серверы. [Плагины](PLUGINS.ru.md) добавляют просмотрщики файлов и поддержку других хранилищ.

Спасибо команде [GPUI Kit](https://gpui-kit.com/) за возможность сделать полностью нативный интерфейс без встроенного браузерного движка.

## Как скопировать файл на сервер

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/copy-ru.png">
  <img src="docs/images/copy-demo-ru.png" alt="Выбор website.zip в Outbox, проверка папки SFTP и ход копирования в окне операций">
</picture>

Файл `website.zip` копируется из левой панели на сервер справа. Ход передачи виден в окне **Операции**.

[Скопировать файл по SFTP за несколько шагов](docs/USER_GUIDE.ru.md#как-скопировать-файл-на-сервер)

## Как выполнить команду на нескольких серверах

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/hostname-ru.png">
  <img src="docs/images/hostname-demo-ru.png" alt="Выбор двух SSH-терминалов и отправка hostname из общей командной строки">
</picture>

Отправьте `hostname` один раз. В каждой подчёркнутой вкладке появится свой ответ - `web-01` или `build-02`.

[Выбрать получателей и отправить команду](docs/USER_GUIDE.ru.md#как-выполнить-команду-на-нескольких-серверах)

## Возможности

<table>
<tr>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-перенести-вкладку-в-новую-панель">Разделите окно пополам</a></strong>
    <p>Перетащите вкладку к нижнему или боковому краю. Сеанс останется открытым, а получатели команд сохранятся.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/tab-drag-ru.png">
      <img src="docs/images/tab-drag-demo-ru.png" width="100%" alt="Вкладка bash (1) становится нижней панелью. Оба получателя остаются подчёркнутыми.">
    </picture>
  </td>
  <td width="50%" valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-разложить-четыре-вкладки-по-четырём-панелям">Из четырёх вкладок в четыре панели</a></strong>
    <p>Перетащите одну вкладку к правому краю, а затем ещё по одной к нижнему краю каждого столбца.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/four-panes-ru.png">
      <img src="docs/images/four-panes-demo-ru.png" width="100%" alt="Три перетаскивания превращают четыре вкладки в сетку из четырёх панелей">
    </picture>
  </td>
</tr>
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-перенести-панель-со-всеми-вкладками">Перенос целой панели</a></strong>
    <p>Потяните за ручку с номером в центр соседней панели. Панели поменяются местами вместе со всеми вкладками.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/move-pane-ru.png">
      <img src="docs/images/move-pane-demo-ru.png" width="100%" alt="Панель с тремя вкладками меняется местами с правой панелью">
    </picture>
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-изменить-размеры-четырёх-панелей">Измените размер двух панелей из четырёх</a></strong>
    <p>Удерживайте левую кнопку мыши полсекунды. Потяните подсвеченную часть разделителя. Остальные панели останутся на месте.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/workspace-ru.png">
      <img src="docs/images/workspace-demo-ru.png" width="100%" alt="Сначала меняется ширина нижних панелей, затем высота правых. При сближении границы выравниваются.">
    </picture>
  </td>
</tr>
<tr>
  <td colspan="2" valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#перенос-вкладок-между-окнами">Вкладка в отдельном окне и обратно</a></strong>
    <p>Вынесите вкладку за край окна, а затем верните на исходную полосу вкладок. Пустое окно закроется само.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/detach-ru.png">
      <img src="docs/images/detach-demo-ru.png" width="100%" alt="Папка «Дизайн» открывается в отдельном окне и возвращается на исходную полосу вкладок">
    </picture>
  </td>
</tr>
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-перейти-между-ssh-и-sftp-в-одной-папке">Из SSH в SFTP и обратно</a></strong>
    <p>Откройте в SFTP текущую папку терминала. Выберите другую папку и подтвердите <code>cd</code> в SSH.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/linked-ru.png">
      <img src="docs/images/linked-demo-ru.png" width="100%" alt="Переход из терминала в папку archive по SFTP и возврат в родительскую папку по SSH">
    </picture>
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-быстро-просмотреть-файлы-по-sftp">Быстрый просмотр по SFTP</a></strong>
    <p>Нажмите <kbd>Ctrl</kbd>+<kbd>Q</kbd> и листайте файлы. Содержимое меняется в соседней панели.</p>
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/preview-ru.png">
      <img src="docs/images/preview-demo-ru.png" width="100%" alt="При переходе с release.txt на status.txt вместо списка задач появляется статус сборки">
    </picture>
  </td>
</tr>
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-включить-прямой-ввод">Прямой ввод в несколько терминалов</a></strong><br>
    Каждое нажатие получают отмеченные терминалы. Щёлкните в одном из них, чтобы приостановить рассылку.
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#как-запустить-и-закрепить-команду">Команды с параметрами</a></strong><br>
    Закрепите команду на панели и перед запуском подставляйте нужное значение вместо <code>{{value}}</code>.
  </td>
</tr>
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#копирование-и-версии-объектов-s3">Версии файлов в S3</a></strong><br>
    Откройте бакет как папку. Если включено версионирование, проверьте историю выбранного файла.
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#очередь-и-ограничение-скорости">Очередь передач</a></strong><br>
    Поднимите срочную задачу в очереди и ограничьте общую скорость передачи для всех окон.
  </td>
</tr>
<tr>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#групповое-переименование">Переименование с откатом</a></strong><br>
    Добавьте дату и номер к именам файлов. Проверьте результат заранее или отмените изменения до закрытия вкладки.
  </td>
  <td valign="top">
    <strong><a href="docs/USER_GUIDE.ru.md#карта-занятого-места">Карта занятого места</a></strong><br>
    Найдите самые большие папки по площади на карте и загляните внутрь двойным щелчком.
  </td>
</tr>
</table>

---

[Сборка из исходников](docs/BUILD.ru.md) · [Дорожная карта](ROADMAP.ru.md)

## Лицензия

Copyright © 2026 Vitalii Neumoin и участники проекта Itinavis.

Itinavis распространяется на условиях GNU General Public License только версии 3.0.

Лицензия также распространяется на все предыдущие версии Itinavis,
включая v0.1.0 и v0.2.0, и на всю историю Git проекта,
за исключением сторонних компонентов, на которые действуют собственные лицензии.

Подробности см. в файле [LICENSE](LICENSE).

## Поддержать разработку

Если Itinavis вам полезен, можно [поддержать разработку любой удобной суммой](https://app.lava.top/vitum). Поддержка добровольна и не предполагает платных услуг.
