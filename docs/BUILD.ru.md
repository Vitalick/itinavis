[English](BUILD.md) | Русский

# Сборка и тестирование Itinavis

[Itinavis](../README.ru.md) · [Руководство пользователя](USER_GUIDE.ru.md) · [Плагины](../PLUGINS.ru.md)

## Запуск

Подготовьте [Windows](#windows), [macOS](#macos) или [Linux](#linux). Один раз соберите отладочные плагины из корня репозитория.

- Windows (PowerShell 7) - `./packaging/Build-Plugins.ps1`
- macOS и Linux (терминал) - `python3 packaging/build.py plugins`

Запустите приложение командой `cargo run --locked -p itinavis-ui`.

Чтобы выбрать начальную папку, добавьте к команде Cargo `-- "путь/к/папке"`. После правок интерфейса достаточно повторить команду Cargo. В разделе [Локальная сборка](#локальная-сборка) описаны релизная сборка, обновление отдельных плагинов и создание архива.

## Локальная сборка

Установите [Rust с Cargo](https://rust-lang.org/tools/install/) 1.100 или новее. Выполняйте команды из каталога с корневым `Cargo.toml`. Для скриптов macOS и Linux нужен Python 3.9 или новее.

```sh
rustc -vV
cargo --version
```

### Windows

Установите [PowerShell 7](https://learn.microsoft.com/en-us/powershell/scripting/install/install-powershell-on-windows), Visual Studio Build Tools с компонентом **Разработка классических приложений на C++**, Windows SDK и CMake. Проверьте, что `cmake --version` работает, а строка `host` у Rust заканчивается на `windows-msvc`. Если запускается старая версия Rust, проверьте пути командой `Get-Command rustc,cargo -All`. При использовании rustup поставьте `$HOME\.cargo\bin` в начало `PATH` и выберите актуальную версию Rust для MSVC.

### macOS

По [требованиям GPUI Kit](https://gpui-kit.com/docs/installation/) нужна macOS 15 или новее. При необходимости выполните `xcode-select --install`. Проверьте инструменты разработчика командой `xcode-select -p`, версию Python командой `python3 --version`.

В Терминале проверьте строку `host` в выводе `rustc -vV`. На Apple Silicon нужна `aarch64-apple-darwin`. Собирайте приложение и плагины в одной оболочке для одной архитектуры. Скрипт упаковки берёт архитектуру из строки `host`, поэтому при обычной сборке пропустите параметр `--target`. Команды ниже можно выполнять прямо в zsh.

### Linux

В Ubuntu 24.04 установите пакеты из списка ниже. В других дистрибутивах установите соответствующие пакеты для разработки. Для запуска интерфейса нужен графический сеанс X11 или Wayland с работающим драйвером Vulkan.

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config libasound2-dev libfontconfig1-dev \
  libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libvulkan-dev libssl-dev \
  libzstd-dev libxcb1-dev libxcb-shape0-dev libxcb-xfixes0-dev libx11-xcb-dev \
  libclang-dev libudev-dev python3 xdg-utils
```

### Релизная сборка и запуск

На любой из трёх платформ закройте копию, которую собираетесь обновить. Соберите интерфейс, CLI и нативные плагины, затем проверьте список модулей.

**macOS и Linux**

```sh
cargo build --locked --release -p itinavis-ui -p itinavis-cli
python3 packaging/build.py plugins --release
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
| Плагин SSH | macOS/Linux - `python3 packaging/build.py plugins --release --name ssh`. Windows - `./packaging/Build-Plugins.ps1 -Release -Name ssh`. |
| SFTP и необходимый ему плагин SSH | macOS/Linux - `python3 packaging/build.py plugins --release --name sftp`. Windows - `./packaging/Build-Plugins.ps1 -Release -Name sftp`. |
| Общий SDK плагинов или интерфейс взаимодействия с приложением | Повторите полную релизную сборку выше. |

Для разработки уберите `--release` и `-Release`. Отладочная версия загружает плагины из `target/debug/plugins/`. Соберите их один раз, затем запускайте `itinavis-ui` из IDE или воспользуйтесь [командой запуска](#запуск). После обновления плагинов перезапустите приложение.

### Создание архива

Если нужен архив для переноса или установки, после релизной сборки выполните ещё одну команду.

- macOS и Linux - `python3 packaging/build.py package`. Для локальной сборки без дополнительных плагинов добавьте `--core-only`.
- Windows - `./packaging/Package.ps1`. Для сборки без дополнительных плагинов добавьте `-CoreOnly`.

Скрипты сверяют плагины с результатами сборки Cargo и записывают архив и файл `.sha256` в `target/packages/`. В релизы по тегу попадают полные комплекты плагинов для Windows x64, Linux x64 и macOS ARM64.

- **Windows** - распакуйте ZIP и запустите `itinavis-ui.exe`.
- **macOS** - распакуйте `.tar.gz` в Finder и откройте `Itinavis.app`. Оставьте плагины в `Itinavis.app/Contents/MacOS/plugins/`. Чтобы обновить эту копию после пересборки, заново создайте и распакуйте архив.
- **Linux** - распакуйте `.tar.gz` и выполните `./itinavis-ui` из распакованного каталога. Папка `plugins/` должна оставаться рядом с исполняемым файлом.

## Выпуск по тегу

Запрос на выпуск создаёт только новый тег `v*`. Отправка ветки и pull request не запускают сборку. Тег должен совпадать с версией проекта, например `v0.4.0`. Для описания релиза используйте аннотированный тег с текстом изменений. При отправке тега GitHub берёт workflow из соответствующего коммита.

### Подтверждение сборки на GitHub

1. В **Settings > Environments** создайте окружение `tag-approval`. Добавьте себя в **Required reviewers**, разрешите подтверждать собственные запуски и сохраните правило.
2. Только после сохранения правила в **Settings > Secrets and variables > Actions > Variables** создайте переменную репозитория `TAG_APPROVAL_ENABLED` со значением `true`. Перед удалением правила уберите переменную. Без защиты окружение пропустит запуск автоматически.
3. Отправьте тег. В **Actions > Build and verify Itinavis > Review deployments** подтвердите сборку для трёх платформ и публикацию. Первая задача ждёт подтверждения до выделения машины.

Без переменной GitHub пропустит задачи по тегу. Если обязательное подтверждение недоступно, оставьте переменную пустой. В основной ветке откройте **Actions > Build and verify Itinavis > Run workflow**, введите существующий тег и выберите одну платформу или **all**. Такой ручной запуск расходует минуты GitHub. Для публикации нужно выбрать **all** и отметить **Publish**.

### Локальная сборка без расхода минут GitHub

Установите инструменты из разделов выше, Python 3.11.4+ и Docker Desktop в режиме Linux-контейнеров на Windows. Оставьте переменную подтверждения пустой или не подтверждайте запуск по тегу. Получите один и тот же доверенный тег на обоих компьютерах. Скрипт собирает приложение с плагинами из отдельной копии кода по тегу. Локальные правки в неё не попадут.

На Windows соберите Windows x64 через MSVC и Linux x64 через Docker.

```powershell
git fetch origin tag v0.4.0
python packaging/distribute.py build v0.4.0 --platform windows-linux
```

На Mac с Apple Silicon используйте штатные инструменты сборки macOS.

```sh
git fetch origin tag v0.4.0
python3 packaging/distribute.py build v0.4.0 --platform macos
```

Перенесите с Mac файл `target/releases/v0.4.0/v0.4.0-aarch64-apple-darwin.zip` в такую же папку на Windows без распаковки. Для пересборки отдельной платформы выберите `--platform windows`, `linux` или `macos`. На Linux x64 сборка Linux проходит напрямую.

```powershell
python packaging/distribute.py verify v0.4.0
gh auth login
python packaging/distribute.py publish v0.4.0
```

Проверка работает без сети. Для публикации нужны существующий тег на сервере и GitHub CLI с правами на запись. Если архив Mac лежит в другом месте, добавьте к обеим командам скрипта `--macos ПУТЬ`. Скрипт сверяет коммит, состав плагинов и SHA-256. При публикации он создаёт или обновляет черновик, скачивает шесть файлов и публикует релиз только после сверки. Готовые релизы сохраняются без изменений. Для тега вида `v0.4.0-rc.1` получится предварительный выпуск.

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

Для подключения хранилища реализуйте `FileSource`, для добавления потокового формата - `PreviewHandler` с регистрацией через `Viewer::register`, для добавления сканера - `Analyzer`. Перед запуском тестов соберите нативные библиотеки. Если в кеше Cargo уже есть все зависимости, для скрипта сборки можно указать `--offline` в macOS и Linux или `-Offline` в Windows.

**macOS и Linux**

```sh
python3 packaging/build.py plugins
python3 packaging/check_dependencies.py
cargo test --locked --workspace --all-features
```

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

Проверка S3 включает маршрут с диска через S3 и SFTP обратно на диск со сверкой SHA-256. Эмуляторы позволяют проверить поведение протоколов. Облачные политики IAM, внешние сертификаты и сетевые маршруты требуют отдельных проверок.
