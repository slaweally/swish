# Notice

Swish is licensed under GPL-3.0-or-later (see LICENSE).

The files in `rules/` (except `system.xml`) are cleaner definitions from
[BleachBit](https://github.com/bleachbit/bleachbit) (Copyright (c) 2008-2026 Andrew Ziem
and contributors, GPL-3.0-or-later), copied unchanged. Thank you to the BleachBit
authors for years of work collecting what each program leaves behind.

The mascot pictures and animations in `assets/mascot/` are original artwork made for Swish
and are released under the same license as the program (GPL-3.0-or-later). `examples/cutout.rs`
is the small tool that removed their backgrounds.

The way Swish scores leftovers of uninstalled programs, how it reads startup entries and
how it builds silent uninstall commands for MSI, Inno Setup and NSIS follows ideas studied in
[Bulk Crap Uninstaller](https://github.com/BCUninstaller/Bulk-Crap-Uninstaller)
(Apache License 2.0, Copyright Marcin Szeniak and contributors). Swish does not contain
BCU source code; the implementation is new.

The list of Store apps in `data/win11debloat_apps.json` and the registry values behind the
fine-tuning page (`src/tweaks.rs`) come from
[Win11Debloat](https://github.com/Raphire/Win11Debloat) (MIT License, Copyright (c) 2020 Raphire).
The license text is in `data/WIN11DEBLOAT-LICENSE.txt`. Swish rates the apps itself: only
preinstalled Microsoft apps that hold no user data are recommended, and apps Windows needs
(the Store, winget, Windows Security) can never be removed.
