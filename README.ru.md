[English](README.md) | Русский

<div align="center">

<img src="docs/images/itinavis.png" width="92" alt="">

# Itinavis

**Двухпанельный файловый менеджер и SSH-клиент для Windows, macOS и Linux**

[Скачать Itinavis](https://github.com/Vitalick/itinavis/releases) · [Установка](docs/USER_GUIDE.ru.md#профили-переносной-запуск-и-установка) · [Руководство](docs/USER_GUIDE.ru.md) · [Командная строка](crates/itinavis-cli/README.ru.md)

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

**Ещё в руководстве**

[Перенос вкладки и разделение на панели](docs/USER_GUIDE.ru.md#как-перенести-вкладку-в-новую-панель) · [Переход между SSH и SFTP](docs/USER_GUIDE.ru.md#как-перейти-между-ssh-и-sftp-в-одной-папке) · [Быстрый просмотр SFTP](docs/USER_GUIDE.ru.md#как-быстро-просмотреть-файлы-по-sftp)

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
