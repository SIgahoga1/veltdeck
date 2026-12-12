<div align="center">

# ⚡ VeltDeck

**Тактильный Stream Deck + Саундборд нового поколения на Rust + GPUI (120 FPS) для Windows и Android**

[![Rust](https://img.shields.io/badge/Rust-1.100%2B-orange?style=for-the-badge&logo=rust)](https://www.rust-lang.org/)
[![GPUI Kit](https://img.shields.io/badge/UI-GPUI%20Kit%200.13%20%C2%B7%20120%20FPS-7C3AED?style=for-the-badge)](https://gpui-kit.com)
[![Platform](https://img.shields.io/badge/Platform-Windows%20%2B%20Android-10B981?style=for-the-badge)](#быстрый-старт)
[![License](https://img.shields.io/badge/License-MIT-38BDF8?style=for-the-badge)](LICENSE)

<br />

![VeltDeck Hero Showcase](docs/hero-banner.jpg)

</div>

---

## ✨ Что такое VeltDeck?

**VeltDeck** превращает твой Android-смартфон в ультра-отзывчивый OLED-пульт управления ПК (Stream Deck + макропад + саундборд) без подписок, Electron и лагов.

- **Нативная студия на ПК (Rust + GPUI Kit):** рендерится напрямую на GPU через DirectX в **120 FPS**, мгновенно открывается, редактирует кнопки, профили и цвета LED-подсветки в реальном времени.
- **Один бинарник — всё внутри:** HTTP/WebSocket-сервер, исполнитель макросов, саундборд, OBS-контроллер, QR-генератор и мост USB (`adb reverse`) вшиты в один `veltdeck.exe`.
- **OLED-пульт на Android:** чистый `#050507` фон, тактильные «аппаратные» клавиши с LED-подсветкой, тактильная вибрация, портретный и альбомный режим (для подставки под монитором).
- **Два режима связи:**
  - **USB (`< 1 мс`)** — проводное подключение через `adb reverse` (одной кнопкой из студии), ноль задержки + зарядка телефона.
  - **Wi-Fi (QR-код)** — сканируешь QR-код прямо с экрана студии, работает в локальной сети.
- **Режим «Всегда экран» (Keep Screen On):** экран смартфона не гаснет во время игры или стрима (нативный `FLAG_KEEP_SCREEN_ON` / Screen Wake Lock API + автоматический Wi-Fi fallback и мягкая OLED-защита от выгорания).

---

## 🎨 Три фирменные темы (синхронизируются live на ПК и Android)

![VeltDeck Themes Showcase](docs/themes-showcase.jpg)

| Тема | Настроение | Особенности |
| :--- | :--- | :--- |
| **Tactile Obsidian** | Чистый OLED-чёрный + фиолетово-изумрудные LED | Сливается с рамками AMOLED-экрана |
| **Cyber Amber** | Глубокий карбон + тёплые янтарные студийные индикаторы | Эстетика железных синтезаторов |
| **Arctic Glass** | Полночный сланец + холодное неоново-голубое свечение | Высокая читаемость днём |

---

## 🎛 Поддерживаемые действия («мегафункции»)

- **APP** — запуск программ (`discord`, игры, любые `.exe` с аргументами).
- **WEB** — мгновенное открытие YouTube, Twitch, Telegram Web и любых ссылок.
- **KEY** — эмуляция любых хоткеев (`Alt+F10` для мгновенного клипа NVIDIA App, `Alt+F9` запись экрана, `Ctrl+Shift+M` mute в Discord, `Win+Shift+S` скриншот).
- **OBS** — прямая интеграция с OBS WebSocket v5: `Toggle Record` (с пульсирующим красным индикатором `● REC` на телефоне!), `Save Replay Buffer` (клип), `Toggle Stream`, переключение сцен.
- **MEDIA** — Play/Pause, следующий/предыдущий трек, громкость, Mute.
- **SFX (Саундборд)** — мгновенное воспроизведение `.wav`, `.mp3`, `.ogg`, `.flac` звуков на ПК (многослойное наложение нажатий через `rodio`).
- **CMD** — произвольные системные команды и скрипты.

---

## 🏗 Архитектура

```mermaid
flowchart LR
    subgraph PC["ПК (Windows) — 1 бинарник veltdeck.exe"]
        UI["VeltDeck Studio (GPUI Kit · 120 FPS)"]
        Srv["Axum HTTP + WebSocket Сервер"]
        USB["USB Bridge (ADB reverse)"]
        Exec["Движок: App / URL / Hotkey / OBS / Rodio SFX"]
        Cfg["deck.toml"]
    end

    subgraph Phone["Android-смартфон"]
        Client["OLED-пульт (Android APK или PWA · Wake Lock · Haptics)"]
    end

    UI <--> Cfg
    UI <--> Srv
    UI --> USB
    Srv --> Exec
    Client <-->|"USB (<1ms) или Wi-Fi (LAN)"| Srv
```

---

## 🚀 Быстрый старт

### 1. Запуск на ПК (Windows)
- **Из GitHub Releases:** скачай готовый `VeltDeck-Windows-x64.exe` и запусти.
- **Или сборка из исходников:**
  ```powershell
  cargo run --release
  ```

### 2. Подключение Android

#### Способ A — Без установки APK (PWA за 5 секунд)
- **По USB (< 1 мс + зарядка):** подключи телефон по кабелю (включи *«Отладку по USB»*) и нажми в студии **«Открыть на Android (USB)»**.
- **По Wi-Fi:** нажми **«QR / USB Android»** в правом верхнем углу студии → отсканируй QR-код → в Chrome нажми `⋮` → **«Добавить на главный экран»**.

#### Способ B — Установка нативного `VeltDeck-Android.apk`
- Скачай `VeltDeck-Android.apk` из раздела **Releases** (собирается автоматически через GitHub Actions).
- Поддерживает системный флаг **`FLAG_KEEP_SCREEN_ON`** (экран гарантированно не гаснет ни по Wi-Fi, ни по USB) и настоящий полноэкранный Immersive-режим.

---

## 🛠 Стек

- **Ядро и UI студии:** Rust (Edition 2024), [`gpui-kit 0.13`](https://gpui-kit.com)
- **Сеть и real-time:** `tokio`, `axum` (HTTP + WebSocket)
- **Автоматизация и медиа:** `enigo`, `obws` (OBS WebSocket v5), `rodio`, `open`
- **Подключение:** `qrcode`, `local-ip-address`, `adb reverse`
