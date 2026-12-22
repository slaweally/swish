<p align="center"><img src="assets/mascot/hero.png" alt="Swish, the cleaning rabbit" width="200"></p>

# Swish: a free, open-source CCleaner alternative for Windows

[![Latest release](https://img.shields.io/github/v/release/slaweally/swish?color=2ec27e)](https://github.com/slaweally/swish/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/slaweally/swish/total?color=2ec27e)](https://github.com/slaweally/swish/releases)
[![CI](https://github.com/slaweally/swish/actions/workflows/ci.yml/badge.svg)](https://github.com/slaweally/swish/actions/workflows/ci.yml)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)

**Swish. Light. Fast. Spotless.** :)

Swish is a Windows cleaner, registry cleaner and uninstaller in one small program. It removes junk files and browser traces, fixes dead registry entries, uninstalls programs together with the folders and keys they leave behind, manages what starts with Windows, strips Windows 10 and 11 of preinstalled apps and telemetry, and deletes stubborn files from the right-click menu. Everything is free: no Pro edition, no ads, no bundled software, no tracking.

Nothing is deleted until you have seen the list. Registry keys are saved to `.reg` backups first, leftover folders go to the Recycle Bin, and open programs are skipped instead of killed. The cleaning rules are plain XML files you can read. Swish is written in Rust, ships as a single portable `swish.exe` (about 19 MB), and only contacts GitHub to look for updates, which you can turn off.

[Türkçe](README.tr.md) · [Report a problem](https://github.com/slaweally/swish/issues) · [Add a language](CONTRIBUTING.md)

## Download

Get the latest build from the [Releases page](https://github.com/slaweally/swish/releases/latest):

- **`swish.exe`** is the portable version. Download it and run it, nothing to install.
- **`swish-…-x64.msi`** installs Swish with a Start menu entry and an uninstaller.

The exe is not code-signed yet, so Windows SmartScreen may warn you the first time. Each file has a `.sha256` next to it if you want to check the download.

![Swish dashboard](docs/screenshot-dashboard.png)

![Swish cleaner](docs/screenshot-cleaner.png)

![Swish fine-tuning](docs/screenshot-finetuning.png)

## Credits

Cleaning rules are adapted from [BleachBit](https://github.com/bleachbit/bleachbit), uninstall leftover detection follows the ideas of [Bulk Crap Uninstaller](https://github.com/BCUninstaller/Bulk-Crap-Uninstaller), and the fine-tuning page uses the data of [Win11Debloat](https://github.com/Raphire/Win11Debloat). See [NOTICE.md](NOTICE.md). Swish is licensed under GPL-3.0-or-later.

Developed by [@Slaweally](https://comez.dev). Sponsored by [Megabre](https://megabre.com).
