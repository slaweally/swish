<p align="center"><img src="assets/mascot/hero.png" alt="Swish, the cleaning rabbit" width="230"></p>

# Swish: the free, open-source CCleaner alternative for Windows

[![Latest release](https://img.shields.io/github/v/release/slaweally/swish?color=2ec27e)](https://github.com/slaweally/swish/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/slaweally/swish/total?color=2ec27e)](https://github.com/slaweally/swish/releases)
[![CI](https://github.com/slaweally/swish/actions/workflows/ci.yml/badge.svg)](https://github.com/slaweally/swish/actions/workflows/ci.yml)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)

Swish cleans junk files, repairs the registry, removes programs together with what they leave behind, controls what starts with Windows, strips Windows 10 and 11 of preinstalled apps and telemetry, and deletes files Windows refuses to delete. It is one 18 MB `swish.exe`. No ads, no upgrade prompts, no bundled software, no tracking, no paid tier.

[Türkçe](README.tr.md) · [Download](https://github.com/slaweally/swish/releases/latest) · [Report a problem](https://github.com/slaweally/swish/issues)

![Swish dashboard](docs/screenshot-dashboard.png)

## Why use Swish

- Every feature is in the download. There is no Pro edition holding the useful parts back.
- The code is open. Swish is GPL-3.0 and every cleaning rule is a plain XML file you can read, which matters for a tool that deletes files and registry keys on your PC.
- Actions start as a preview. Registry keys are saved to `.reg` files before they are touched, leftover folders go to the Recycle Bin, and programs that are open are skipped, not killed. See [Safety](#safety).
- One app does the work of several: cleaner, registry cleaner, uninstaller with leftover removal, startup manager, Windows debloater and an unlocker for stuck files.
- It is a single portable exe written in Rust. It contacts GitHub to look for updates and nothing else, and you can switch that off.

## How it compares

Based on each project's public feature lists. If something here is out of date, please open an issue.

| | **Swish** | CCleaner | BleachBit | Bulk Crap Uninstaller |
|---|---|---|---|---|
| Price | Free | Free edition, paid Pro | Free | Free |
| Open source | Yes (GPL-3.0) | No | Yes | Yes |
| Junk and browser cleaner | Yes | Yes | Yes | No |
| Registry cleaner | Yes, with `.reg` backups | Yes | No | No |
| Uninstaller that removes leftovers | Yes, with confidence levels | Basic uninstall | No | Yes |
| Startup manager (on/off) | Yes | Yes | No | Yes |
| Removes preinstalled Store apps | Yes, with a safe list | No | No | Manual |
| Telemetry, ads and Copilot switches | Yes, each one reversible | No | No | No |
| Delete locked files from the right-click menu | Yes | No | Shred only | No |
| `Windows.old` and upgrade leftovers | Yes | Yes | No | No |
| Upgrade prompts in the free edition | None | Yes | None | None |

## What it does

![Swish cleaner page](docs/screenshot-cleaner.png)

![Swish fine-tuning page](docs/screenshot-finetuning.png)

| Page | What you get |
|---|---|
| Dashboard | How much space Swish has freed on this PC, how many junk files and registry entries it removed, how many programs you uninstalled, and how full each drive is. The numbers are counted locally and never sent anywhere. The rabbit keeps you company. |
| Cleaner | Temp files, Windows Update downloads, error reports, thumbnail cache, the Recycle Bin, and cache, logs, history, cookies and crash reports of Chrome, Edge, Firefox, Brave, Opera, Vivaldi, Thunderbird, Office, Discord, Slack, Zoom, VS Code and about 40 more programs. Press Analyze to see exactly what would go, then Run Cleaner. |
| Windows deep clean | Optional items in the Cleaner: the old Windows installation (`Windows.old`), leftovers of feature updates (`$Windows.~BT`, `$Windows.~WS`, `Windows10Upgrade`), Windows Update history and logs, superseded components (WinSxS cleanup through the official DISM command), setup logs and Event Viewer logs. All off by default, all with a warning. |
| Registry | Finds uninstall entries, App Paths, startup entries, shared DLL counters, COM and type library entries, firewall rules, sound events and MUI cache entries that point to files that no longer exist. Every fix is exported to a `.reg` backup first. |
| Uninstall | Two lists with icons: programs you installed, and Windows and Microsoft Store apps. Tick one program or fifty. Swish runs each program's own uninstaller (silently if you ask and the installer is MSI, Inno Setup or NSIS), then searches for what was left behind: folders, registry keys and services. Each leftover gets a confidence level and only the likely ones are ticked. |
| Startup | Programs, shortcuts, scheduled tasks and third-party services that start with Windows, each with an on/off switch. Turning something off is reversible. |
| Fine-tuning | Removes preinstalled apps almost nobody opens (Bing news and weather, 3D apps, Cortana, Solitaire and similar). Switches off telemetry, ad tracking, suggestions, Copilot, Recall, Edge nags and more. Apps that may hold your data, such as notes, games, music and Teams, are never selected for you, and the Store, winget and Windows Security cannot be removed at all. Each switch remembers your old value and puts exactly that back when you turn it off. Built on the data of [Win11Debloat](https://github.com/Raphire/Win11Debloat). |
| Settings | Light, dark or follow-Windows theme, language, update check, your own folders to clean, and the Explorer right-click entry. |

### Swish - Deleter

When Windows will not delete a file or folder ("in use", "access denied", names Explorer cannot handle), turn on the right-click entry in Settings or run `swish context-menu add`. Then right-click the item and choose **Swish - Deleter**. Swish tries these steps in order: clear read-only flags, delete through the `\\?\` path, take ownership, close the programs that hold it open (it shows you which ones and never closes services or Explorer), and last, schedule the deletion for the next restart.

It refuses drive roots, `C:\Windows`, Program Files, your user profile, and the folders with your documents, desktop, downloads, pictures, music and videos. Deleted items do not go to the Recycle Bin.

## Download

Get the latest build from the [Releases](https://github.com/slaweally/swish/releases/latest) page:

| File | Use it when |
|---|---|
| `swish-X.Y.Z-x64.msi` | You want a normal install in Program Files with a Start menu shortcut |
| `swish.exe` | You want a portable copy. Put it anywhere and run it |
| `swish-X.Y.Z-windows-x64.zip` | The same exe plus the license files |

Every file has a `.sha256` file next to it. The exe is not code-signed yet, so Windows SmartScreen may warn the first time: choose **More info**, then **Run anyway**. Or [build it yourself](#build-it-yourself) from the source.

Swish checks GitHub for a new version when it starts, shows what changed, and installs it only if you say yes. The download is verified against its SHA-256 file first.

For the full effect use **Restart as administrator** in the bar at the top. Without it Swish still cleans everything your own account owns and skips system-wide items.

## Safety

A cleaner can destroy things, so the defaults are cautious.

- The recommended selection covers caches, temp files, logs and crash reports only. History, cookies, passwords, `Windows.old`, event logs and other personal or irreversible items are never selected unless you pick them.
- Nothing is deleted until you press Run Cleaner and confirm. The command line only previews unless you add `--apply`.
- Bookmarks are kept when browser history is cleaned.
- A program that is open, such as your browser, is skipped instead of forced.
- Temp files younger than 24 hours are left alone, because a running program may still use them.
- Registry keys are saved to `%LOCALAPPDATA%\swish\backups\<time>\*.reg` before they are removed. Double-click a `.reg` file to restore it. If the backup fails, the key stays.
- Leftover folders of uninstalled programs go to the Recycle Bin, so a settings or save folder you did not mean to lose can come back.
- Folder links and junctions are never followed, also when Swish changes permissions to delete `Windows.old`.
- Paths shallower than three levels, drive roots and Windows itself are never cleaned.
- The tests create their own scratch folders and registry keys. They never touch real user data.

## Command line

The same `swish.exe` works from a terminal. Everything is a preview unless you add `--apply`.

```
swish scan                              what would be cleaned (recommended options)
swish scan --all                        also include history, cookies, passwords
swish scan --only=firefox.cache,system.windows_old --apply
swish registry --apply                  back up and fix registry issues
swish list chrome                       installed programs
swish uninstall "Some App" --apply      uninstall, then remove leftovers
swish startup                           what starts with Windows
swish delete "C:\path\stuck.file" --kill
swish context-menu add                  add the right-click entry
```

## Languages

The window is translated through plain JSON files in [`locales/`](locales). English and Turkish ship with the app. To add a language, copy `locales/en.json` to `locales/<code>.json`, translate the values, and open a pull request. See [locales/README.md](locales/README.md). In Settings you can pick a language, load a file from disk, or download every language published in this repository.

## How the cleaning rules work

What Swish cleans is described in XML files in [`rules/`](rules). They use the format of [BleachBit](https://github.com/bleachbit/bleachbit) and most come from BleachBit unchanged. Adding a program means adding one XML file, no Rust needed. `rules/system.xml` is Swish's own and a short example.

The leftover search after an uninstall follows the scoring idea of [Bulk Crap Uninstaller](https://github.com/BCUninstaller/Bulk-Crap-Uninstaller): a folder or key is only suggested when its name, publisher and location tie it to the removed program. Swish contains no code from BCU.

## Network use

Swish contacts only `api.github.com` and `github.com`, to look for a new release and for language files. It sends no information about your computer. The check can be switched off in Settings. Cleaning, scanning and uninstalling work offline.

## Build it yourself

Install [Rust](https://rustup.rs) with the MSVC toolchain, then:

```
cargo test
cargo build --release      # target\release\swish.exe
```

The MSI is built in CI with WiX v4 from `wix/swish.wxs`.

## Not there yet

Swish is young. What CCleaner users may miss:

- A code-signed build.
- Scheduled and automatic cleaning, a free-space wiper, a duplicate finder and a disk analyzer.
- A software updater and a driver updater.
- An editor for custom rules in the window (add XML files to `rules/` and rebuild for now).

Tell us what you need in [Issues](https://github.com/slaweally/swish/issues).

## Contributing

New or corrected rule files and translations are the most useful contributions. See [CONTRIBUTING.md](CONTRIBUTING.md) and [SECURITY.md](SECURITY.md).

## License

GPL-3.0-or-later. See [LICENSE](LICENSE) and [NOTICE.md](NOTICE.md) for the projects Swish builds on: BleachBit, Bulk Crap Uninstaller and Win11Debloat.

<sub>Keywords: CCleaner alternative, free registry cleaner, Windows 10 and Windows 11 cleaner, junk file cleaner, disk cleanup, program uninstaller, remove leftovers, startup manager, Windows debloat, remove Windows.old, force delete locked file, BleachBit alternative.</sub>
