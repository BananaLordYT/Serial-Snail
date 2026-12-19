# Serial Snail

*they are slow. they are patient. they will find you.*

Snails chase your cursor. If one touches it, you die and that game's save is deleted forever.
A new snail joins every minute, and every snail leaves a slime trail.

- **Killer mode:** unlocks after 10 minutes without cheats. Click snails to splat them.
- **Crowns:** survive an hour without cheats and the original snail crowns you. With cheats you get a clown hat.
- **Coins:** you earn one per snail you splat, paid out when you die or earn a crown. Spend them in Snaly's shop.
- **Cursors:** there are 34 to collect, from achievements, the shop, and a gift from Snaly if you annoy him enough.
- **Anticheat:** spam-clicking or camping in one spot suspends killer mode for 10 minutes.
- **Pausing:** the game pauses when you tab out, and resuming puts your cursor back where it was.
- **Extras:** a new message of the day for every day of the year.

## Install

- **Windows:** run `SerialSnailSetup.exe`. It installs just for you, with no admin rights needed. To uninstall, go to Settings > Apps.
- **Debian/Ubuntu:** `sudo apt install ./serial-snail_0.1.0_amd64.deb`

Saves are kept in `%APPDATA%\Serial Snail` on Windows and `~/.local/share/serial-snail` on Linux.

## Build

Written in Rust with [macroquad](https://github.com/not-fl3/macroquad).

```
cargo run --release
```

- **Windows setup:** `packaging\build_setup.ps1` writes `dist\SerialSnailSetup.exe`.
- **Linux package:** `packaging/build_deb.sh` writes `dist/serial-snail_<version>_amd64.deb`. Install its build dependencies first:

  ```
  sudo apt install build-essential pkg-config libasound2-dev libx11-dev libxi-dev libgl1-mesa-dev
  ```
