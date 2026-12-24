<p align="center">
  <img src="assets/rustify_logo.png" width="104" alt="Логотип Rustify">
</p>

<h1 align="center">Rustify</h1>

<p align="center">
  <a href="README.md">English</a>
  &nbsp;·&nbsp;
  <strong>Русский</strong>
</p>

<p align="center">
  <strong>Независимый нативный клиент Spotify на Rust — с собственным движком воспроизведения, каталогом и интерфейсом Liquid Glass.</strong>
</p>

<p align="center">
  <a href="https://github.com/Davidonchik/rustify/releases/latest"><img src="https://img.shields.io/github/v/release/Davidonchik/rustify?style=flat-square&label=release" alt="Последний релиз"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-5A67D8?style=flat-square" alt="Платформы: Windows, Linux, macOS">
  <img src="https://img.shields.io/badge/Rust-2021-000000?style=flat-square&logo=rust&logoColor=white" alt="Rust 2021">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/Davidonchik/rustify?style=flat-square" alt="Лицензия MIT"></a>
  <a href="https://buymeacoffee.com/Davidonchik"><img src="https://img.shields.io/badge/Buy%20Me%20a%20Coffee-FFDD00?style=flat-square&amp;logo=buymeacoffee&amp;logoColor=black" alt="Buy Me a Coffee"></a>
  <a href="https://t.me/rustify_official"><img src="https://img.shields.io/badge/Telegram-@rustify__official-26A5E4?style=flat-square&amp;logo=telegram&amp;logoColor=white" alt="Telegram: @rustify_official"></a>
</p>

<p align="center">
  <a href="#скачать"><strong>Скачать</strong></a>
  &nbsp;·&nbsp;
  <a href="https://buymeacoffee.com/Davidonchik"><strong>Угостить кофе</strong></a>
  &nbsp;·&nbsp;
  <a href="https://t.me/rustify_official">Telegram</a>
  &nbsp;·&nbsp;
  <a href="LINUX.md">Заметки для Linux</a>
  &nbsp;·&nbsp;
  <a href="MACOS.md">Заметки для macOS</a>
</p>

<p align="center">
  <img src="docs/screenshots/home.png" alt="Главный экран Rustify" width="100%">
</p>

Rustify не связан со Spotify AB. Воспроизведение, вход, каталог, кэширование и обработка звука реализованы внутри этого проекта; приложению не нужен установленный официальный клиент Spotify.

## Скриншоты

<table>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/don-toliver.png" alt="Страница исполнителя — Don Toliver">
      <br>
      <sub><b>Страницы исполнителей</b> — популярные треки, альбомы, синглы, биография и значки верификации</sub>
    </td>
    <td width="50%">
      <img src="docs/screenshots/equalizer.png" alt="Эквалайзер — 6-полосный Basic с эффектом Underwater">
      <br>
      <sub><b>Эквалайзер и эффекты</b> — 6/12 полос, пресеты, автопредусиление, лимитер, спектр и эффекты</sub>
    </td>
  </tr>
</table>

## Скачать

<!-- downloads:start -->
<table align="center">
  <tr>
    <td align="center" valign="top" width="30%">
      <br>
      <img src="docs/downloads/windows.svg" width="60" alt=""><br>
      <strong>Windows</strong><br>
      <sub>x64 · Установщик</sub><br><br>
      <a href="https://github.com/Davidonchik/rustify/releases/download/v0.1.8/Rustify-0.1.8-windows-x86_64-Setup.exe"><img src="docs/downloads/download.svg" width="154" alt="Скачать Rustify для Windows"></a>
      <br><br>
      <a href="#установка-в-windows">Как установить</a>
    </td>
    <td align="center" valign="top" width="30%">
      <br>
      <img src="docs/downloads/macos.svg" width="60" alt=""><br>
      <strong>macOS</strong><br>
      <sub>Apple silicon и Intel · 12+</sub><br><br>
      <a href="https://github.com/Davidonchik/rustify/releases/download/v0.1.8/Rustify-0.1.8-macos-universal.dmg"><img src="docs/downloads/download.svg" width="154" alt="Скачать Rustify для macOS (DMG)"></a>
      <br><br>
      <a href="MACOS.md#running-on-a-mac">Первый запуск</a>
    </td>
    <td align="center" valign="top" width="40%">
      <br>
      <img src="docs/downloads/linux.svg" width="60" alt=""><br>
      <strong>Linux</strong><br>
      <sub>x86_64 · glibc 2.39+</sub><br><br>
      <a href="https://github.com/Davidonchik/rustify/releases/download/v0.1.8/rustify_0.1.8_amd64.deb"><b>Ubuntu / Debian</b> · DEB</a><br>
      <a href="https://github.com/Davidonchik/rustify/releases/download/v0.1.8/rustify-0.1.8-1.x86_64.rpm"><b>Fedora</b> · RPM</a><br>
      <a href="https://github.com/Davidonchik/rustify/releases/download/v0.1.8/rustify-0.1.8-1-x86_64.pkg.tar.zst"><b>Arch / Manjaro</b> · PKG</a><br>
      <a href="https://github.com/Davidonchik/rustify/releases/download/v0.1.8/Rustify-0.1.8-x86_64.AppImage"><b>Другие дистрибутивы</b> · AppImage</a>
    </td>
  </tr>
</table>

<p align="center">
  <a href="https://github.com/Davidonchik/rustify/releases/tag/v0.1.8">Rustify 0.1.8</a>
  &nbsp;·&nbsp; <a href="https://github.com/Davidonchik/rustify/releases/download/v0.1.8/Rustify-0.1.8-windows-x86_64.exe">Портативная версия для Windows</a>
  &nbsp;·&nbsp; <a href="https://github.com/Davidonchik/rustify/releases/download/v0.1.8/Rustify-0.1.8-macos-universal.zip">ZIP для macOS</a>
  &nbsp;·&nbsp; <a href="https://github.com/Davidonchik/rustify/releases/download/v0.1.8/rustify-0.1.8-linux-x86_64.tar.gz">tar.gz для Linux</a>
  &nbsp;·&nbsp; <a href="https://github.com/Davidonchik/rustify/releases/download/v0.1.8/SHA256SUMS.txt">Контрольные суммы SHA-256</a>
</p>

<details>
<summary><strong>Команды терминала для Linux</strong> · Скачивание и установка по дистрибутивам</summary>

Выберите один из блоков. Пакеты добавят Rustify в меню приложений. AppImage запускается из папки, в которую вы его сохранили.

**Ubuntu 24.04+ / Debian 13+**

```sh
curl -fLO https://github.com/Davidonchik/rustify/releases/download/v0.1.8/rustify_0.1.8_amd64.deb &&
sudo apt install ./rustify_0.1.8_amd64.deb
```

**Fedora**

```sh
curl -fLO https://github.com/Davidonchik/rustify/releases/download/v0.1.8/rustify-0.1.8-1.x86_64.rpm &&
sudo dnf install ./rustify-0.1.8-1.x86_64.rpm
```

**Arch Linux / Manjaro**

```sh
curl -fLO https://github.com/Davidonchik/rustify/releases/download/v0.1.8/rustify-0.1.8-1-x86_64.pkg.tar.zst &&
sudo pacman -U ./rustify-0.1.8-1-x86_64.pkg.tar.zst
```

**AppImage** · Права root не нужны

```sh
curl -fLo Rustify.AppImage https://github.com/Davidonchik/rustify/releases/download/v0.1.8/Rustify-0.1.8-x86_64.AppImage &&
chmod +x Rustify.AppImage &&
./Rustify.AppImage
```

Для установки только для текущего пользователя распакуйте архив Linux tar.gz и запустите `./install.sh` внутри распакованной папки. Зависимости времени выполнения и инструкции по сборке смотрите в [руководстве для Linux](LINUX.md).

</details>
<!-- downloads:end -->

### NixOS / Nix (flake)

Пользователи NixOS и Nix могут собрать или запустить Rustify напрямую из ветки `main` при включённых flakes:

```sh
nix run github:Davidonchik/rustify
```

Установить в свой профиль:

```sh
nix profile install github:Davidonchik/rustify
```

Или добавить как flake input:

```nix
inputs.rustify.url = "github:Davidonchik/rustify";
# ...
environment.systemPackages = [ inputs.rustify.packages.${pkgs.system}.default ];
```

Пакеты `.deb`, `.rpm`, Arch, AppImage и `.tar.gz` остаются стандартными вариантами загрузки для остальных дистрибутивов Linux.

Rustify также подготовлен для публикации в Linux-репозиториях и магазинах: AUR (`rustify`), Flatpak/Flathub (`io.github.davidonchik.Rustify`), Snap Store (`rustify`) и Nix/NixOS flake. Пакеты `.flatpak` и `.snap` прикладываются к релизам на GitHub; автоматическая публикация в AUR и Snap Store включается секретами `AUR_SSH_PRIVATE_KEY` и `SNAPCRAFT_STORE_CREDENTIALS`, а первичная отправка в Flathub выполняется вручную. Подробности, команды установки и настройка — в [LINUX.md](LINUX.md#package-repositories-and-stores).

## Возможности

- вход через OAuth Device Flow;
- главная страница с фильтрами, поиск, медиатека, плейлисты, альбомы, исполнители и подкасты;
- очередь воспроизведения, перемешивание, повтор, автовоспроизведение и плавные переходы между треками;
- поточное воспроизведение Ogg Vorbis, FLAC и локальных файлов с небольшим аудиобуфером и дисковым кэшем;
- выбор качества потока: Auto, Lossless, High (320 kbps), Normal (160 kbps) и Low (96 kbps);
- эквалайзер Basic/Pro (6/12 полос), пресеты, автопредусиление, лимитер, анализатор спектра и эффекты: Underwater, Underwater Wave, Lo-Fi, Telephone, Echo, Chorus, Reverb;
- две версии интерфейса, Spotify и Liquid Glass: выбор при первом запуске и в настройках;
- микс: песни плейлиста переходят друг в друга в такт, с темпом, тональностью и редактором каждого перехода;
- тексты песен из Spotify и LRCLIB с подсветкой по словам, по строкам или заливкой;
- Canvas и Discord Rich Presence со встроенным приложением;
- системные мультимедийные клавиши и управление с гарнитуры: SMTC в Windows, MPRIS2 в Linux, Now Playing в macOS;
- Spotify DJ для подходящих аккаунтов Premium: откройте DJ рядом с ползунком громкости, затем введите запрос, выберите подсказку или позвольте DJ выбрать самому. Голосовые вставки DJ идут в обход музыкального эквалайзера. Используйте **Skip speech**, чтобы пропустить одну вставку, или **Auto-skip voice**, чтобы пропускать их все автоматически;
- [Spotify Connect (бета)](#spotify-connect-бета) для двустороннего управления воспроизведением и переключения устройств;
- автообновления из GitHub Releases в панели в стиле iOS: **Update Now / Not Now**, прогресс загрузки/пауза и проверка контрольной суммы SHA-256;
- единственный запущенный экземпляр: повторный запуск Rustify выводит открытое окно на передний план, а переустановка автоматически закрывает его;
- Windows: установщик для текущего пользователя и портативный `.exe`; Linux: `.deb`, `.rpm`, `.pkg.tar.zst`, AppImage, `.tar.gz`, Flatpak, Snap, AUR и NixOS/Nix flake; macOS: универсальные `.dmg` и `.zip`.

## Discord Rich Presence

Откройте десктопное приложение Discord и включите **Settings → Discord Rich Presence → Share listening activity** в Rustify. Rustify использует собственное зарегистрированное приложение Discord (`1583970475883626640`) через [настольный RPC Discord](https://docs.discord.com/developers/discord-social-sdk/development-guides/setting-rich-presence#rich-presence-without-authentication). Токен бота или отдельный лаунчер не нужны.

Активность показывает название трека, исполнителя и прогресс воспроизведения. Для публичных треков и эпизодов Spotify нажатие на название или обложку открывает их в Spotify. Кнопка **GitHub** открывает [репозиторий Rustify](https://github.com/Davidonchik/rustify). Discord показывает эту кнопку только другим пользователям. При паузе таймер скрывается, при остановке воспроизведения активность очищается. Кто её видит, зависит от настроек Activity Privacy в Discord.

Spotify Connect сообщает о воспроизведении как об обычной сессии, поэтому прослушивания могут попадать в историю Spotify, Last.fm, Wrapped и интеграцию Discord от Spotify. Discord Rich Presence в Rustify показывает активность Rustify.

## Spotify Connect (бета)

Войдите в один и тот же аккаунт Spotify на обоих устройствах и включите **Settings → Playback → Spotify Connect (beta)** в Rustify.

- Чтобы управлять Rustify с телефона, выберите **Rustify** в списке устройств Spotify.
- Чтобы управлять другим устройством из Rustify, запустите воспроизведение на нём и используйте панель плеера Rustify.
- Чтобы перенести воспроизведение, нажмите **Connect** в панели плеера и выберите устройство.

Удалённое управление громкостью зависит от устройства. Если ползунок неактивен, изменяйте громкость на устройстве, которое воспроизводит музыку.

## Прокси

Прокси выбирается в **Settings → Proxy** или кнопкой **Proxy settings** на экране входа:

- **Auto** (по умолчанию) берёт системный прокси в Windows и macOS, а также переменные `HTTPS_PROXY` и `ALL_PROXY` в любой системе. PAC-скрипты и системный прокси, где указан только SOCKS, не читаются.
- **No proxy** всегда подключается напрямую.
- **HTTP**, **SOCKS4** и **SOCKS5** требуют хост и порт. Для HTTP и SOCKS5 можно указать имя пользователя и пароль. SOCKS5-прокси сам определяет адреса по именам, при SOCKS4 это делает ваша система.

**Apply and reconnect** останавливает воспроизведение и текущие загрузки и заново подключается к Spotify. Выбор действует на всё, что загружает Rustify, включая Spotify Connect и обновления. Пароль хранится так же, как вход в аккаунт: в Windows и macOS зашифрован, в Linux лежит в файле, доступном только вам.

## Установка в Windows

Запустите портативный `.exe` напрямую или установите Rustify в свой аккаунт Windows через **Setup**.

Откройте **Setup** или выберите **Settings → Install Rustify** в портативной копии. Папка по умолчанию — `%LOCALAPPDATA%\Programs\Rustify`. Нажмите на индикатор свободного места, чтобы выбрать другой диск, или **Browse**, чтобы указать папку. Полоса показывает, сколько места занято. Setup добавляет ярлык в меню «Пуск» и по умолчанию ярлык на рабочем столе. После установки Rustify запускается автоматически. Скачанный установщик можно удалить.

Обновления заменяют `Rustify.exe` на месте и один раз показывают краткий список изменений на главной странице. Переустановка закрывает все открытые окна Rustify перед заменой приложения, а повторный запуск уже открытого Rustify выводит его окно на передний план. Чтобы удалить приложение, откройте **Settings → Apps → Installed apps** в Windows. Удаление сохраняет локальные данные и вход в аккаунт. Если нужно удалить и сохранённую сессию Rustify, сначала выйдите из аккаунта.

## Платформы

| ОС | Сборка / запуск |
| --- | --- |
| Windows | `cargo build --locked --release --workspace`, затем запустите `target\release\Rustify.exe`. Команда `.\scripts\package-windows.ps1` создаёт оба файла для скачивания в `dist\windows`. |
| Linux | Соберите из исходников командой `cargo build --release --workspace`; зависимости и инструкции — в [LINUX.md](LINUX.md) |
| macOS | Workflow `.github/workflows/release.yml` собирает универсальные бандлы `.app`/`.dmg`/`.zip`; см. [MACOS.md](MACOS.md) |

## Сборка из исходников

Нужны Rust (edition 2021) и системные библиотеки для звука и графики:

- Linux: `libasound2-dev`, `libxkbcommon-dev`, `libwayland-dev`, `libx11-dev`, `libvulkan-dev`, `libssl-dev`, `build-essential`, `pkg-config`;
- macOS: Xcode Command Line Tools (CI использует `macos-15-intel`);
- Windows: инструменты MSVC и Windows SDK.

```sh
cargo build --release --workspace
cargo test --offline --workspace
```

## Поддержка

Rustify — бесплатный независимый проект. Если он вам полезен, поддержите разработку на [Buy Me a Coffee](https://buymeacoffee.com/Davidonchik).

## Сообщество

Обновления и обсуждение: [Telegram — @rustify_official](https://t.me/rustify_official).

## Данные и конфиденциальность

Spotify Connect включён по умолчанию. Он регистрирует эту установку в Spotify и передаёт состояние воспроизведения: текущий трек Spotify, позицию, громкость и следующие треки. Локальные файлы исключены. Отключить его можно в **Settings → Playback**.

При включённом Connect Rustify также отправляет в Spotify сведения о завершённых прослушиваниях (недавно прослушанное / историю, сводки потоков и присутствие в listening-activity), чтобы разделы Recents, Last.fm и статистика совпадали с официальным клиентом. Он отправляет два события воспроизведения, а также обновления точки возобновления и присутствия за одно прослушивание, а не полный поток телеметрии десктопного клиента.

Для диагностики Rustify хранит локальный `connect.log` в папке данных. В нём записываются метки времени, события подключения и воспроизведения, коды статусов и задержки повторов. Файл сбрасывается при размере 64 KiB и не содержит токенов, ID устройств и сведений о треках.

Токены и настройки хранятся локально:

- Windows: `%LOCALAPPDATA%\rustify`
- Linux: `~/.local/share/rustify` (`$XDG_DATA_HOME/rustify`)
- macOS: `~/Library/Application Support/rustify`

Токены, ключи и `session.json` никогда не коммитятся в репозиторий.

## Ограничения

- Widevine / MP4-видеодорожки (клипы, видеоподкасты) не поддерживаются;
- аудиокниги на бесплатном аккаунте могут требовать Premium (PlayPlay license 403);
- Connect экспериментальный. Удалённое изменение очереди, локальное сетевое сопряжение и Jam недоступны;
- Spotify DJ проигрывает голосовые вставки между треками.

## Лицензия и сторонние ресурсы

Код проекта распространяется по лицензии [MIT](LICENSE). Бинарник содержит clean-room PlayPlay-ресурсы из [SpotiRip-Lossless](https://github.com/mcbabel/SpotiRip-Lossless) под лицензией CC BY-NC-SA 4.0; подробности — в `crates/rustify-core/src/playplay/data/NOTICE.md`.
