[English](BUILD.md) | Русский

# Сборка и тестирование Itinavis

[Itinavis](../README.ru.md) · [Руководство пользователя](USER_GUIDE.ru.md) · [Плагины](../PLUGINS.ru.md)

## Запуск

Подготовьте [Windows](#windows), [macOS](#macos) или [Linux](#linux). Один раз соберите отладочные плагины из корня репозитория.

- Windows (PowerShell 7) - `./packaging/Build-Plugins.ps1`
- macOS и Linux (терминал) - `uv run packaging/build.py plugins`

Запустите приложение командой `cargo run --locked -p itinavis-ui`.

Чтобы выбрать начальную папку, добавьте к команде Cargo `-- "путь/к/папке"`. После правок интерфейса достаточно повторить команду Cargo. В разделе [Локальная сборка](#локальная-сборка) описаны релизная сборка, обновление отдельных плагинов и создание пакетов.

## Локальная сборка

Установите [Rust с Cargo](https://rust-lang.org/tools/install/) 1.100 или новее и [uv](https://docs.astral.sh/uv/getting-started/installation/). Выполняйте команды из каталога с корневым `Cargo.toml`. На всех трёх ОС `uv run` подбирает версию Python и зависимости из блока в начале каждого скрипта. Создавать или активировать виртуальное окружение вручную не нужно.

```sh
rustc -vV
cargo --version
uv --version
```

### Windows

Установите [PowerShell 7](https://learn.microsoft.com/en-us/powershell/scripting/install/install-powershell-on-windows), Visual Studio Build Tools с компонентом **Разработка классических приложений на C++**, Windows SDK и CMake. Проверьте, что `cmake --version` работает, а строка `host` у Rust заканчивается на `windows-msvc`. Если запускается старая версия Rust, проверьте пути командой `Get-Command rustc,cargo -All`. При использовании rustup поставьте `$HOME\.cargo\bin` в начало `PATH` и выберите актуальную версию Rust для MSVC.

### macOS

По [требованиям GPUI Kit](https://gpui-kit.com/docs/installation/) нужна macOS 15 или новее. При необходимости выполните `xcode-select --install`. Проверьте инструменты разработчика командой `xcode-select -p`.

В Терминале проверьте строку `host` в выводе `rustc -vV`. На Apple Silicon нужна `aarch64-apple-darwin`. Собирайте приложение и плагины в одной оболочке для одной архитектуры. Скрипт упаковки берёт архитектуру из строки `host`, поэтому при обычной сборке пропустите параметр `--target`. Команды ниже можно выполнять прямо в zsh.

### Linux

В Ubuntu 24.04 установите пакеты из списка ниже. В других дистрибутивах установите соответствующие пакеты для разработки. Для запуска интерфейса нужен графический сеанс X11 или Wayland с работающим драйвером Vulkan.

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config libasound2-dev libfontconfig1-dev \
  libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libvulkan-dev libssl-dev \
  libzstd-dev libxcb1-dev libxcb-shape0-dev libxcb-xfixes0-dev libx11-xcb-dev \
  libclang-dev libudev-dev xdg-utils
```

### Релизная сборка и запуск

На любой из трёх платформ закройте копию, которую собираетесь обновить. Соберите интерфейс, CLI и нативные плагины, затем проверьте список модулей.

**macOS и Linux**

```sh
cargo build --locked --release -p itinavis-ui -p itinavis-cli
uv run packaging/build.py plugins --release
./target/release/itinavis-cli plugins
./target/release/itinavis-ui
```

**Windows**

```powershell
cargo build --locked --release -p itinavis-ui -p itinavis-cli
./packaging/Build-Plugins.ps1 -Release
./target/release/itinavis-cli.exe plugins
./target/release/itinavis-ui.exe
```

В Windows у исполняемых файлов есть расширение `.exe`. Скрипт помещает библиотеки `.dll` (Windows), `.dylib` (macOS) или `.so` (Linux) в `target/release/plugins/`. Обычная сборка Cargo не раскладывает библиотеки по этому каталогу. Плагины `pdf` и `compat` доступны только в Windows. Проверить загруженные модули также можно в **Настройки > Плагины**.

### Что пересобирать

| Что изменилось | Команда для релизной сборки |
| --- | --- |
| Интерфейс или встроенный модуль, включая файлы, терминал и групповое переименование | `cargo build --locked --release -p itinavis-ui` |
| CLI | `cargo build --locked --release -p itinavis-cli` |
| Плагин SSH | macOS/Linux - `uv run packaging/build.py plugins --release --name ssh`. Windows - `./packaging/Build-Plugins.ps1 -Release -Name ssh`. |
| SFTP и необходимый ему плагин SSH | macOS/Linux - `uv run packaging/build.py plugins --release --name sftp`. Windows - `./packaging/Build-Plugins.ps1 -Release -Name sftp`. |
| Общий SDK плагинов или интерфейс взаимодействия с приложением | Повторите полную релизную сборку выше. |

Для разработки уберите `--release` и `-Release`. Отладочная версия загружает плагины из `target/debug/plugins/`. Соберите их один раз, затем запускайте `itinavis-ui` из IDE или воспользуйтесь [командой запуска](#запуск). После обновления плагинов перезапустите приложение.

### Пакеты для установки

После релизной сборки выполните `uv run packaging/build.py package`. Скрипт сверит плагины с результатами сборки Cargo и сохранит пакеты и суммы SHA-256 в `target/packages/`. Для проверки скриптов упаковки на любой ОС выполните `uv run packaging/test_packages.py -v`.

- **Windows x64** - установите .NET SDK 8 или новее и проверьте его командой `dotnet --list-sdks`. При первом запуске скрипт загрузит WiX 5.0.2, расширения и библиотеки DTF для встроенного мастера из NuGet в `target/release/wix/`. При повторной сборке он использует локальную копию. Для сборки мастера также нужен компилятор C# из .NET Framework 4.x для Windows. Для переносного ZIP файл `vcruntime140.dll` берётся из каталога распространяемых компонентов Visual Studio x64. Вместо автоматического поиска через `vswhere` можно задать `VCToolsRedistDir`. Мастер MSI при необходимости предлагает загрузить компонент x64 от Microsoft. Команда `./packaging/Package.ps1` запускает ту же упаковку через uv. Скрипт проверяет содержимое MSI без установки и запускает CLI из переносного ZIP для проверки профиля.
- **macOS ARM64** - uv подготовит `dmgbuild`, `ds-store` и `mac-alias` по списку в `packaging/build.py`. Скрипт подписывает приложение локально и создаёт один DMG для всех языков. AppKit рисует стрелку и назначает ярлыку **Applications** системный значок папки. Скрипт подключает образ и проверяет подпись, плагины, расположение объектов в окне Finder, имя и значок ярлыка, а также путь назначения (`/Applications`). Для публикации с Developer ID потребуется отдельное подписание и нотариальное заверение Apple.
- **Linux x64** - на Debian или Ubuntu установите `squashfs-tools` и `patchelf`. Выполните `uv run packaging/build.py package`. Скрипт загружает [среду запуска AppImage](https://github.com/AppImage/type2-runtime/releases/tag/20251108), проверяет SHA-256 и запускает готовый образ без FUSE. Для автономной сборки укажите путь к файлу `runtime-x86_64` в переменной `ITINAVIS_APPIMAGE_RUNTIME`.

Чтобы собрать приложение без дополнительных плагинов, добавьте `-CoreOnly` в PowerShell или `--core-only` при запуске через `uv run`. В релиз входят полные версии с плагинами.

### Подпись пакетов

1. В Windows перед расчётом SHA-256 скрипт подписывает MSI самоподписанным сертификатом Itinavis для текущей сборки. Чтобы повторно использовать сертификат подписи кода с закрытым ключом из `CurrentUser\My`, задайте его отпечаток в `ITINAVIS_CERT_THUMBPRINT`. Проверьте **Свойства > Цифровые подписи**. У самоподписанного сертификата нет общедоступной цепочки доверия.
2. Собирайте все версии с одним 32-байтовым ключом `packaging/update.pub`. Закрытый ключ Ed25519 нужен только на узле публикации. Храните защищённую резервную копию `private/update.key` или передайте его содержимое в Base64 через `ITINAVIS_UPDATE_KEY`. Для Actions задайте этот секрет для задания публикации. Не включайте его в сборку, архив или коммит. Для независимого выпуска удалите открытый ключ в своём форке и один раз перед сборкой выполните `uv run packaging/signing.py init`. Установленные клиенты принимают только исходный ключ.
3. При публикации скрипт подписывает строку SHA-256 каждого готового файла (строчные шестнадцатеричные цифры, два пробела, точное имя файла, LF). Затем скачивает черновик и проверяет четыре пакета и их двоичные файлы `.sig`. Для локальной проверки положите подпись рядом с пакетом и выполните `uv run packaging/signing.py verify ПУТЬ_К_ПАКЕТУ`. При изменении имени, содержимого или подписи проверка должна завершиться ошибкой.

## Выпуск по тегу

Тег должен совпадать с версией проекта, например `v0.5.0`. Для описания релиза используйте аннотированный тег с текстом изменений. При отправке нового тега `v*` GitHub запускает [workflow](../.github/workflows/ci.yml) из отмеченного коммита. Отправка ветки и pull request его не запускают.

### Как приложение выбирает выпуск

1. Для стабильного выпуска используйте тег `vX.Y.Z` без суффиксов и заголовок `Itinavis X.Y.Z`, который создаёт скрипт публикации. Список изменений поместите в описание. Приложение также принимает пустой заголовок или совпадающий номер версии с необязательными префиксами `Itinavis `, `v` и пометкой ` Stable` или ` (Stable)`. Другие заголовки, черновики, предварительные выпуски и выпуски только с предварительными сборками пропускаются.
2. Приложение проверяет [опубликованные выпуски](https://github.com/Vitalick/itinavis/releases) всех веток и выбирает наибольшую стабильную версию новее установленной. Более поздняя публикация исправления для старой ветки не заменит новую версию. При ошибке или неполном ответе проверка останавливается.
3. Сохраняйте точное имя `Itinavis-X.Y.Z-stable-<платформа>.<расширение>` и подпись с тем же именем и суффиксом `.sig`. Для переносной версии Windows имя архива оканчивается на `.portable.zip`. До выбора источника приложение проверяет подпись по SHA-256 и имени файла. Перед установкой оно ещё раз проверяет содержимое скачанного пакета.

### Подготовка основного сервера обновлений

1. На компьютере для публикации соберите три архива платформ для аннотированного тега стабильной версии. Настройте ключ подписи, как описано выше. Запустите `uv run packaging/distribute.py website v0.5.0`, указав фактический тег. Команда только готовит локальные файлы.
2. Сохраняйте папки предыдущих версий в `target/releases/updates/`. Команда проверит их подписи, добавит папку `v0.5.0/` с четырьмя пакетами и подписями и подпишет список `index.json`. Заменить существующую версию другой сборкой нельзя. Проверьте список командой `uv run packaging/signing.py verify target/releases/updates/index.json`.
3. Разместите содержимое каталога по пути `/updates/` через HTTPS. Сначала загрузите папки версий, затем одновременно замените `index.json` и `index.json.sig`. Сервер должен отдавать файлы без изменений и поддерживать запросы GET и HEAD. Показывать список папок в браузере не требуется.
4. Проверьте обновления в предыдущей версии приложения. Itinavis сравнивает самые новые стабильные версии из двух источников. Для выбора источника нужны ответы HTTP 2xx, подходящий пакет и действительная подпись. Для основного сервера нужен также подписанный непустой список версий. При равенстве версий приоритет у основного сервера. При сбое загрузки GitHub может предоставить пакет с теми же версией, размером и подписью.

### Ручной запуск сборки на GitHub

Не задавайте переменную `TAG_APPROVAL_ENABLED`. При отправке тега GitHub пропустит все задачи без выделения машины. У пропущенного запуска нет кнопки подтверждения. Когда будете готовы к сборке, создайте отдельный запуск.

1. Откройте [Actions > Build and verify Itinavis](https://github.com/Vitalick/itinavis/actions/workflows/ci.yml) и нажмите **Run workflow** над списком запусков.
2. Для workflow оставьте основную ветку (`master`). В поле **Existing release tag (e.g. v0.5.0)** введите тег, уже отправленный на GitHub.
3. В **Build target** выберите `windows`, `linux`, `macos` или `all` (по умолчанию).
4. Для сборки без публикации оставьте флажок **Publish after all three builds pass** снятым. Для публикации выберите `all` и установите этот флажок. Нажмите **Run workflow**.

Если кнопки нет, проверьте, включены ли Actions, есть ли у вас права на запись и указан ли [`workflow_dispatch`](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/manually-run-a-workflow) в основной ветке. Ручной запуск использует окружение `manual-build`. Настраивать `tag-approval` для него не требуется.

Для сборки используются стандартные машины GitHub. [В публичных репозиториях их работа бесплатна](https://docs.github.com/en/billing/concepts/product-billing/github-actions). В приватных репозиториях она расходует квоту владельца, а сверх неё возможна плата.

### Подтверждение сборки на GitHub

Этот режим нужен, если после отправки тега вы хотите одним нажатием разрешить **сборку для всех трёх платформ и публикацию**.

В приватном репозитории на GitHub Free недоступны **Environments**. На Pro и Team окружения есть, но **Required reviewers** доступны [только в публичных репозиториях](https://docs.github.com/en/actions/how-tos/deploy/configure-and-manage-deployments/manage-environments). Если этого пункта нет, не задавайте `TAG_APPROVAL_ENABLED` и используйте ручной запуск выше.

1. В настройках репозитория откройте **Settings > Environments**. Потребуются права администратора. Выберите `tag-approval` или нажмите **New environment**, введите `tag-approval` и нажмите **Configure environment**.
2. Включите **Required reviewers** и добавьте свою учётную запись. Чтобы подтверждать собственные запуски, оставьте флажок **Prevent self-review** снятым. Нажмите **Save protection rules**.
3. Только после сохранения правила откройте **Settings > Secrets and variables > Actions > Variables**. Нажмите [**New repository variable**](https://docs.github.com/en/actions/how-tos/write-workflows/choose-what-workflows-do/use-variables#creating-configuration-variables-for-a-repository), в поле **Name** введите `TAG_APPROVAL_ENABLED`, в **Value** укажите `true` и нажмите **Add variable**.
4. Отправьте новый тег. В **Actions > Build and verify Itinavis** откройте запуск, ожидающий подтверждения. Нажмите [**Review deployments**](https://docs.github.com/en/actions/how-tos/deploy/configure-and-manage-deployments/review-deployments), выберите `tag-approval` и нажмите **Approve and deploy**. Первая задача ждёт подтверждения до выделения машины. После успешных сборок и проверок релиз публикуется автоматически.

**Удалите переменную до отключения правила или удаления окружения.** При значении `true` без защиты окружения отправка тега может автоматически запустить сборки и публикацию.

### Локальная сборка без расхода минут GitHub

Установите инструменты из разделов выше и Docker Desktop в режиме Linux-контейнеров на Windows. Не задавайте `TAG_APPROVAL_ENABLED`. Если уже настроили подтверждение по тегу, оставьте запуск без подтверждения. Получите один и тот же доверенный тег на обоих компьютерах. Скрипт собирает приложение с плагинами из отдельной копии кода по тегу. Локальные правки в неё не попадут.

На Windows соберите Windows x64 через MSVC и Linux x64 через Docker.

```powershell
git fetch origin tag v0.5.0
uv run packaging/distribute.py build v0.5.0 --platform windows-linux
```

На Mac с Apple Silicon выполните сборку для macOS. Зависимости для [упаковки DMG](#пакеты-для-установки) загрузит uv.

```sh
git fetch origin tag v0.5.0
uv run packaging/distribute.py build v0.5.0 --platform macos
```

Перенесите с Mac файл `target/releases/v0.5.0/v0.5.0-aarch64-apple-darwin.zip` в такую же папку на Windows без распаковки. Для пересборки отдельной платформы выберите `--platform windows`, `linux` или `macos`. На Linux x64 сборка Linux проходит напрямую.

```powershell
uv run packaging/distribute.py verify v0.5.0
gh auth login
uv run packaging/distribute.py publish v0.5.0
```

Проверка работает без сети. Для публикации нужны существующий тег на сервере и GitHub CLI с правами на запись. Если архив Mac лежит в другом месте, добавьте к обеим командам скрипта `--macos ПУТЬ`. Скрипт сверяет коммит, форматы пакетов и SHA-256. При публикации он создаёт или обновляет черновик, скачивает четыре пакета с подписями и публикует релиз только после сверки. Готовые релизы сохраняются без изменений. Для тега вида `v0.5.0-rc.1` получится предварительный выпуск.

## Компоненты и тесты

Основное приложение находится в `crates/`, SDK - в `sdk/`, встроенные плагины - в `internal_plugins/`, подключаемые - в `plugins/`. Метаданные, переводы, параметры и зависимости описаны в [руководстве по плагинам](../PLUGINS.ru.md).

| Крейт | Назначение |
| --- | --- |
| `itinavis-ui` | Окно GPUI Kit, клавиатурные команды, панель передач, настройки и отображение терминала. |
| `itinavis` | Рекурсивная раскладка панелей и переводы. |
| `itinavis-config` | Файлы настроек, атомарная запись и закладки папок. |
| `itinavis-files` / `itinavis-files-ui` | Источники файлов, файловые операции, виртуализированные списки, фильтры и навигация. |
| `itinavis-ssh-client` / `itinavis-ssh-api` | Адаптер клиента и общие типы SSH. |
| `itinavis-ssh-plugin` / `itinavis-ssh` | Аутентификация SSH, команды и каналы интерактивного PTY. |
| `itinavis-sftp-plugin` | Доступ к удалённым файлам через SSH. |
| `itinavis-s3-plugin` / `itinavis-s3` | Подписанные запросы S3 и представление ключей в файловой панели. |
| `itinavis-import-plugin` / `itinavis-sql-plugin` | Импорт настроек из INI и профилей из XML, запросы к базам данных в режиме чтения. |
| `itinavis-ftp` / `itinavis-webdav` / `itinavis-rclone` | FTP, FTPS, WebDAV, HTTP и подключаемые хранилища. |
| `itinavis-terminal-local` | Локальные оболочки, каналы, сетевые и последовательные подключения. |
| `itinavis-cli` | Командная строка, планы синхронизации, наблюдение и задания. |
| `itinavis-plugins` / `itinavis-plugin-sdk` | Загрузка модулей при запуске и SDK внешних программ. |
| `itinavis-table-plugin` / `itinavis-web-plugin` | Таблицы CSV, TSV, JSON Lines и форматирование JS и CSS. |
| `itinavis-terminal` | Цветовые схемы терминала и стили текста на экране. |
| `itinavis-viewer-sdk` / `itinavis-markdown-plugin` | Протокол просмотра и оглавление Markdown. |
| `itinavis-viewer` / `itinavis-viewer-ui` | Просмотр потоков, внешние программы, хост плагинов Windows и панель просмотра. |
| `itinavis-analysis` | Интерфейс анализатора, ход и отмена работы, подсчёт размеров папок. |

У каждого модуля в [каталоге переводов](../crates/itinavis/locales/) есть пара файлов `en.yml` и `ru.yml`. В обоих используйте одинаковую вложенность ключей YAML. Например, `label("search.content.regex")` читает `search` → `content` → `regex` в модуле `search/`. Путь к переводу задают только ключи YAML. Храните идентификаторы настроек отдельно от ключей перевода. Для проверки каталога запустите `cargo test -p itinavis --test locales`.

Для подключения хранилища реализуйте `FileSource`, для добавления потокового формата - `PreviewHandler` с регистрацией через `Viewer::register`, для добавления сканера - `Analyzer`. Перед запуском тестов соберите нативные библиотеки. Если в кеше Cargo уже есть все зависимости, для скрипта сборки можно указать `--offline` в macOS и Linux или `-Offline` в Windows.

**macOS и Linux**

```sh
uv run packaging/build.py plugins
uv run packaging/check_dependencies.py
cargo test --locked --workspace --all-features
```

Чтобы проверить учёт каталогов на APFS, выполните `cargo build --locked -p itinavis-cli`, затем `uv run testing/check_disk_usage.py /`. Скрипт сравнит итог CLI с независимым обходом, который учитывает каждую пару идентификатора устройства и номера inode каталога один раз. Логический размер в байтах, число файлов и число папок должны совпасть. Проверьте число пропусков и учтите возможные изменения файлов между обходами. В Linux вместо `/` укажите тестовое дерево, в которое одна папка смонтирована дважды через bind mount.

**Windows**

```powershell
./packaging/Build-Plugins.ps1
./packaging/Test-PluginBoundary.ps1
cargo test --locked --workspace --all-features
```

Для локальных проверок протоколов в Windows нужны PowerShell 7.3 или новее, Docker с Linux-контейнерами и загруженные зависимости Cargo. Для Azure и GCS нужен также rclone в PATH. При первом запуске скачиваются образы, некоторые тестовые серверы устанавливают пакеты Debian. Скрипты используют временные реквизиты, открывают порты только на локальном интерфейсе и удаляют тестовые контейнеры после работы.

```powershell
./testing/docker/Test-Protocols.ps1
./testing/docker/Test-Protocols.ps1 -Service S3,OpenSSH
./testing/docker/Test-OpenSSH.ps1 -WithUI
```

В Windows параметр `-WithUI` также включает проверку прокрутки истории в локальном Windows PowerShell через ConPTY и в SSH-сеансе. После вывода 200 пронумерованных строк тест ждёт приглашения оболочки, воспроизводит события колеса и трекпада в обе стороны и сверяет видимые строки при системной скорости, 50%, 150% и после сброса. Прокрутку физическими устройствами сравните с Windows Terminal отдельно.

Проверка S3 включает маршрут с диска через S3 и SFTP обратно на диск со сверкой SHA-256. Эмуляторы позволяют проверить поведение протоколов. Облачные политики IAM, внешние сертификаты и сетевые маршруты требуют отдельных проверок.
