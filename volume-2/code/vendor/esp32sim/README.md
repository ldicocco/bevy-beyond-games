# esp32sim, patched

Volume 2, Chapter 14 runs the book's ESP32-S3 firmware in
[esp32sim](https://github.com/mikroverk/esp32sim), an ESP32 emulator written in Rust
(MIT, see `LICENSE`). The book uses its crates from GitHub at commit
`20117b0813ad3e9a1a6e5379794e1ad89290bda1` (23 October 2026), except for two crates
that need fixes before firmware built with `esp-hal` runs. Those two are copied here,
with the fixes applied, and the workspace's `[patch]` section (in `../../Cargo.toml`)
puts them in place of the upstream ones:

| Crate | Fix |
|---|---|
| `esp-periph` | SYSTIMER: `CONF` resets to `0x4600_0000`, so unit 0 counts from power-on (`esp-hal`'s `Instant::now` reads it); comparator *t* is enabled by bit `24 - t`, not `24 + t` |
| `esp-periph` | Timer group: `TnCONFIG` resets to `0x6000_2000` (divider 1); with 0, a divisor of 65536 turned every `esp-hal` alarm shorter than 1.6 ms into 0 ticks, which never fired |
| `esp-periph` | Timer group: a divider of 1 divides by 2, as for silicon and `esp-hal`; a one-shot alarm armed at or behind the counter fires at once (`esp-rtos` arms 0 ticks for a wakeup already due), instead of never |
| `esp-periph` | I²C: `SR.resp_rec` reads 1 after an acknowledged transfer, on the controllers after the classic ESP32's; `esp-hal` reports a data NACK when it is clear |
| `esp32s3` | Byte and half-word accesses to the radio's analog blocks (FE2 and FE at `0x6000_5000` and `0x6000_6000`, NRX from `0x6001_CC00`, BB at `0x6001_D000`), whose registers Espressif's SVD declares 8 bits wide and `esp-hal` writes so; every other peripheral keeps the 32-bit-only rule |

`esp32sim.patch` is the whole change against the upstream commit, its tests
included; `esp-periph/LICENSE-ADC` is the Apache-2.0 license of the ADC calibration
data in `esp-periph/src/sar_adc.rs`. One more difference lives in the book's code,
not here: `ch14-esp32`'s emulator starts the S3 with `CPENABLE` at 0xff, every
coprocessor enabled, which the firmware needs for its FPU and which esp32sim's core
resets to 0. An ESP32-S3 (rev v0.2) reads 0xff at the application's entry, after a
power-on reset and after a USB reset.

Upstream: [mikroverk/esp32sim#281](https://github.com/mikroverk/esp32sim/pull/281) carries
the SYSTIMER, timer-group and S3 fixes; [#280](https://github.com/mikroverk/esp32sim/issues/280)
reports all five items, the I²C bit as a question until a board confirms it, and the
CPENABLE reading. Once the fixes are released upstream, delete this directory and the
`[patch]` section, and move the `rev` in `../../Cargo.toml` to the release.
