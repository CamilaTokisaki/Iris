<div align="center">

<img src="assets/icon.png" width="112" alt="Iris">

# Iris

**Finds out what is broken in a computer, what is wearing out and what to do about it**

![Version](https://img.shields.io/badge/version-0.4.0-8f83ff)
![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-4ec38b)
![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon-4ec38b)
![Rust](https://img.shields.io/badge/Rust-2024-f4b23f)
![License](https://img.shields.io/badge/license-all%20rights%20reserved-lightgrey)

[Русский](READMErus.md) | **English**

<img src="assets/screens/summary-en.png" width="860" alt="Iris summary page">

</div>

## About the project

Iris began in 2021 as a tiny diagnostic tool that could not do much yet. "But it's temporary," said its first page. Five years later it has been rewritten from scratch: now it is a service center tool in a single file. Nothing to install, it runs straight from a USB stick.

## Features

| | |
|---|---|
| **Hardware passport** | Model, board, CPU, memory, graphics, display, ports, firmware |
| **Disks** | SMART: wear, spare, errors, temperature, data written |
| **Crashes** | Kernel panics, blue screens, app crashes, freezes |
| **Heat and power** | Temperature sensors, throttling, battery health |
| **Sleep and startup** | What drains the battery in sleep, which drivers and services fail |
| **Network** | Wi-Fi signal, packet loss, latency |
| **Monitoring** | Live charts for CPU, memory, temperature, disk and network, CSV recording |
| **Tests** | RAM, VRAM, CPU, USB-C ports (macOS) |
| **Fixes** | Tells you what to do about a problem and changes things only after you confirm |
| **Customer report** | Order, answer to the complaint, verdict for every component, before and after comparison |

What exactly is available depends on the system and the hardware.

<div align="center">
<img src="assets/screens/monitor-en.png" width="860" alt="Iris monitoring page">
</div>

## Installation

Well, that's easy:

**Windows**

1. Download the archive from [Releases](https://github.com/CamilaTokisaki/Iris/releases) and unpack it.
2. Right-click `Iris.exe` and choose "Run as administrator". Without it, disk wear and temperature are not shown.
3. If Windows shows a blue warning, click "More info", then "Run anyway". Iris has no digital signature yet.

**macOS** (Apple Silicon)

1. Download the archive from [Releases](https://github.com/CamilaTokisaki/Iris/releases), unpack it and move Iris to Applications.
2. Open Iris. macOS will say it cannot verify the program, click "Done". Iris has no Apple signature yet.
3. Go to System Settings - Privacy & Security and click "Open Anyway" next to Iris.

Iris sends nothing to the internet. To check the connection it pings the router and 1.1.1.1 and looks up apple.com.

## Languages

English, Russian, UwU English and UwU Russian. Switch at the bottom left: "More" - "Language". Customer reports always stay serious.

## Support

| System | Status |
|---|---|
| Windows 10, 11 | works, in testing |
| macOS, Apple Silicon | works |
| macOS, Intel | should work, not tested |
| Linux | partial |

<details>
<summary><b>Command line</b></summary>

<br>

| Command | What it does |
|---|---|
| `iris` | opens the window |
| `iris tui` | interface in the terminal |
| `iris report` | full report, add `--html` or `--json` with `-o file` to save it |
| `iris fulltest --order 1234 --quick` | diagnostics with tests and a customer report |
| `iris compare before.json after.json --html -o result.html` | before and after comparison |
| `iris memtest`, `gputest`, `cputest` | tests without the window |
| `iris ports --watch` | watch USB-C ports |
| `iris fix` | what can be fixed |
| `iris share` | anonymous report for the developer |

The language is set with `--lang ru`, `en`, `uwu-ru` or `uwu-en`.

</details>

<details>
<summary><b>Building from source</b></summary>

<br>

You need [Rust](https://rustup.rs).

```bash
cargo build --release
```

Windows version, built on a Mac or Linux with mingw-w64:

```bash
./scripts/bundle-windows.sh
```

Iris.app for macOS:

```bash
./scripts/bundle-macos.sh
```

</details>

## Versions

| Version | Update code name | Release date |
|---|:---:|---:|
| 0.4 | Long Time No See | December 10, 2026 |
| 0.2 | The lack of | December 22, 2021 |
| 0.1 | The Poet's Letter | December 8, 2021 |

## Tasks

- [x] Basic system information
- [x] SMART monitor
- [x] Graphical interface
- [x] Tests for RAM, VRAM and CPU
- [x] Windows version
- [x] English language
- [ ] Full Linux support
- [ ] SSD and HDD surface check
- [ ] SDK: write your own modules for Iris
- [ ] IrisOS, a bootable version
- [ ] Gathering device information for the Hackintosh build

## License

Copyright (C) 2021-2026 [CamilaTokisaki](https://github.com/CamilaTokisaki). All rights reserved.

Iris is free to use. Sharing, modifying or reusing its code requires the author's permission, see [LICENSE](LICENSE). The old Python version in `legacy/` stays under [GPL-2.0](legacy/LICENSE).
