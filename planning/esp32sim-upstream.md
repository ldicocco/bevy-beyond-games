# esp32sim: issue and pull request (drafts)

Drafts for <https://github.com/mikroverk/esp32sim>, to be read before anything is
published. They report what Volume 2, Chapter 14 needed to run its `esp-hal` firmware in
esp32sim; the book carries the same fixes in `volume-2/code/vendor/esp32sim/` until they
are released.

**The branch.** `volume-2/code/vendor/esp32sim/esp32sim.patch` is the whole change
against upstream commit `20117b0813ad3e9a1a6e5379794e1ad89290bda1`: the fixes, their
tests and the regenerated goldens. Upstream moves fast, so the branch is made on its
`main` of the day the pull request is opened, and the checks are run again there:

```sh
gh repo fork mikroverk/esp32sim --clone
cd esp32sim && git switch -c esp-hal-firmware
git apply --3way ../bevy-beyond-games/volume-2/code/vendor/esp32sim/esp32sim.patch
```

Commits, one per item (the contribution guide asks for one topic per pull request; the
four are one topic, "esp-hal firmware boots and runs", and the description offers to
split them):

1. `esp-periph: SYSTIMER resets with unit 0 counting; comparator t is enabled by bit 24 - t`
   (with the S3 goldens it changes)
2. `esp-periph: timer group resets to divider 1, which divides by 2; a one-shot alarm at or behind the counter fires at once`
3. `esp-periph: I2C SR.resp_rec reads 1 after an acknowledged transfer`
4. `esp32s3: byte and half-word access to the radio's analog registers`

No `Co-authored-by` trailer and no tool attribution, in the commits or on GitHub.

---

## The issue

**Title:** esp-hal (Embassy) firmware on the S3 and C6: timer, I2C and bus behaviour
that ESP-IDF firmware never exercised

**Body:**

I am running firmware built with `esp-hal` 1.2.2, `esp-rtos` 0.4.0 and Embassy, without
ESP-IDF, on the S3 and the C6: images from `espflash save-image --merge`, booted from the
mask ROM through the image's bootloader. ESP-IDF firmware never takes some of the paths
this firmware takes, and five things stopped it. The pull request #… fixes the first
four; the fifth comes with a reading from a board.

Setup: esp32sim at `20117b08`, macOS arm64, Rust 1.99.1. Firmware: `esp-hal` 1.2.2,
`esp-rtos` 0.4.0, `esp-println` 0.18.0, built with Espressif's toolchain 1.98.1.0 (S3) or
stable 1.99.1 (C6). ROMs from esp-rom-elfs 20260528. The firmware: an Embassy node with a
2 ms scan task, COBS frames on USB-Serial-JTAG, a GPIO input and output, and an SHT40
on I2C through a `BoardModel` device; and a controller that takes its inputs over
USB-Serial-JTAG only.

**1. SYSTIMER does not count until the firmware enables it.** `Systimer::new()` resets
`CONF` to 0, so unit 0 stands still. Silicon resets it to `0x4600_0000`, with
`TIMER_UNIT0_WORK_EN` set (`esp32s3` PAC 0.36, `esp32c6` 0.25 and `esp32c3` 0.34,
`src/systimer/conf.rs`, `RESET_VALUE`). ESP-IDF enables the counter itself; `esp-hal`
relies on the reset value: `Instant::now` reads unit 0 (`esp-hal` 1.2.2,
`src/time.rs` and `src/timer/systimer.rs`), so the firmware's time stays 0 and every
timer wait lasts for ever. In the same register, comparator *t* is enabled by bit
`24 - t` (`TARGET0/1/2_WORK_EN` at bits 24, 23 and 22, same PAC files); the model reads
`24 + t`, which only comparator 0 survives. Bits 25 and 26 of the reset value are unit
1's stall bits, which `24 + t` would read as comparators 1 and 2.

**2. Timer group alarms.** `esp-rtos` 0.4.0 drives TIMG0's timer 0 as a one-shot timer
(`esp-hal`'s `OneShotTimer::schedule`: stop, reset the counter through `LOAD`, set the
alarm, start), and three things in the model combine:

- `TnCONFIG` resets to 0 in the model and to `0x6000_2000` on silicon: counting up,
  autoreload, divider 1 (`esp32s3` PAC 0.36, `src/timg0/t/config.rs`). `esp-hal` keeps
  the divider it finds, so the model's divisor of 65536 turned every alarm shorter than
  1.6 ms into 0 ticks.
- A divider of 1 divides by 2: "when TIMGn_Tx_DIVIDER is either 1 or 2, the clock
  divisor is 2; when TIMGn_Tx_DIVIDER is 0, the clock divisor is 65536" (the ESP32 TRM,
  11.2.1, as `esp-hal` 1.2.2 quotes it in `src/timer/timg.rs`, `divider()`, and computes
  its ticks; ESP-IDF never writes 1, IDF v5.5.1
  `components/hal/esp32s3/include/hal/timer_ll.h`). The model divides by 1, so every
  alarm fired twice too early.
- A one-shot alarm armed at or behind the counter never fires in the model. `esp-rtos`
  re-arms with the remaining time after an early alarm and, once a wakeup is due, arms
  0 ticks on the counter it has just reset to 0: the firmware stops for good, the
  moment depending on the code's timing. ESP-IDF's GPTimer guide: "If the current count
  value has exceeded the alarm value, the alarm event will be triggered immediately"
  (IDF v5.5.1, `docs/en/api-reference/peripherals/gptimer.rst`).

**3. I2C `SR.resp_rec`.** `esp-hal` (I2C master version 2 and later, not the classic
ESP32's) reports a data NACK when `TRANS_COMPLETE` is set and `SR.resp_rec` is clear
(`esp-hal` 1.2.2, `src/i2c/master/low_level/mod.rs`, `check_errors`). The model sets
bit 0 only after a NACK, so every write fails with `AcknowledgeCheckFailed(Data)` and no
read follows. As `esp-hal` works on boards, silicon must read 1 after an acknowledged
transfer, which is the opposite of the field's description ("0: ACK, 1: NACK"). I have
not read the register on a board: could someone with one confirm?

**4. S3: byte access to the radio's analog registers.** `esp-hal`'s sleep setup, run
from `esp_hal::init`, clears bits of `NRXPD_CTRL` (NRX + 0xd4, `0x6001_ccd4`) with
`l8ui`/`s8i`, next to FE, FE2 and BB; Espressif's SVD declares the register 8 bits wide
(`esp32s3` PAC 0.36, `src/nrx/nrxpd_ctrl.rs`, `type Ux = u8`). The S3 bus rejects every
sub-word MMIO access, so the firmware faults at boot and loops in its double-exception
handler until the RTC watchdog resets the chip.

**5. S3: CPENABLE when the application starts.** `xtensa-lx-rt` 0.23.0 with
`float-save-restore`, which `esp-hal` enables by default, saves FCR, FSR and f0 to f15
on every interrupt (`src/exception/asm.rs`). The model resets CPENABLE to 0
(`xtensa-lx7/src/state.rs`), so the first interrupt raises Coprocessor0Disabled inside
the exception handler, and the firmware loops in its double-exception handler. On a
board, an ESP32-S3 rev v0.2, CPENABLE reads **0xff** at the entry of `main`, after a
power-on reset through EN (`rst:0x1 (POWERON)`) and after `espflash`'s USB-JTAG reset
alike: a test firmware from `esp-generate` 1.4.0's template, whose only CPENABLE
instructions are its two `rsr.cpenable`. Neither the mask ROM nor ESP-IDF 5.4.1's
2nd-stage bootloader contains a `wsr`/`xsr` to CPENABLE, so 0xff is most likely the
reset value, or the hardware's own doing during boot; ESP-IDF enables coprocessors
lazily and never noticed. Resetting the model's CPENABLE to 0xff makes one test fail,
`repeated_reset_clock_hold_and_stall_release` (`esp32s3/tests/irq_release.rs:101`), so
I left the model alone and set CPENABLE to 0xff from the host.

With 1 to 4 fixed and CPENABLE set to 0xff, both firmwares run unchanged on the S3 (the
C6 needs 1 to 3): the node for 16 emulated seconds, the same on every run, and the
controller for 90 s against a host simulation over a pseudo-terminal.

Two things I noticed and left alone: on the C6, the timer groups tick in the model's APB
domain (80 MHz), while `esp-hal` selects and assumes XTAL (40 MHz, PCR
`TG0_TIMER_CLK_SEL`), so TIMG alarms fire twice too early there (`esp-rtos` copes once
item 2 is fixed); and the timer groups' watchdogs remain stubs.

---

## The pull request

**Title:** esp-periph, esp32s3: what esp-hal firmware needs from SYSTIMER, the timer
groups, I2C and the S3 bus

**Body:**

Fixes items 1 to 4 of #…: firmware built with `esp-hal` 1.2.2 and `esp-rtos` 0.4.0
stopped on the S3 and the C6, at boot or at its first timer wait. One commit per item;
happy to split them into separate pull requests.

- **SYSTIMER** (`esp-periph/src/systimer.rs`): `CONF` resets to `0x4600_0000`, so unit 0
  counts from power-on, and comparator *t* is enabled by bit `24 - t`.
- **Timer group** (`esp-periph/src/timg.rs`): `TnCONFIG` resets to `0x6000_2000`; a
  divider of 1 divides by 2; a one-shot alarm armed at or behind the counter fires at
  once, and `alarm_gap` and `deadline` report it as due now.
- **I2C** (`esp-periph/src/i2c.rs`): `SR.resp_rec` reads 1 after an acknowledged
  transfer on the 8-command controllers; the classic ESP32's keeps 1 for a NACK, as its
  test expects and `esp-hal` does not check it there.
- **S3 bus** (`esp32s3/src/bus.rs`): byte and half-word accesses to the radio's analog
  blocks, FE2, FE, NRX and BB (the 4 KB at `0x6000_5000`, `0x6000_6000`, `0x6001_C000`
  and `0x6001_D000`), become a read-modify-write of their word; every other peripheral
  keeps the 32-bit rule.

The register facts and their sources are in #… and in the code comments: the PAC
crates' reset values and field positions (generated from Espressif's SVD), the ESP32
TRM's prescaler rule as `esp-hal` quotes it, IDF v5.5.1's GPTimer guide and
`timer_ll.h`. Nothing here was compared with silicon; the `resp_rec` reading in
particular is inferred from `esp-hal`'s behaviour on boards.

**Goldens.** Regenerated with `UPDATE_GOLDENS=1`, S3 only, all from item 1: unit 0
counts from power-on, before ESP-IDF enables it.

| Golden | Before | After |
|---|---|---|
| `hello-s3.insns` | 4,295,116 | 4,294,726 |
| `hello-s3-reboot.insns` | 10,307,131 | 10,306,747 |
| `hello-s3-reboot.console.txt` | `I (24858) esp_image: segment 5 ...`, `I (24869) cpu_start: ...` | `I (24859) ...`, `I (24870) ...` (after the reboot) |
| `atech-script1.insns`, `atech-sid.insns` | 319,618,108; 338,474,266 | 319,618,046; 338,474,204 |
| `panel-sid.insns`, `panel-sid.report.txt` | 398,637,113; 569,493 exceptions, 47,839 interrupts | 398,668,067; 569,599, 47,868 |
| `wifi-station-s3.insns`, `wifi-station-s3.report.txt` | 29,369,833; 52,647 exceptions | 29,371,317; 52,653 |

The C3 and C6 goldens are unchanged.

**Tests.** New: `systimer_unit0_counts_from_reset`,
`timer_group_resets_to_divider_one_which_divides_by_two` and
`timer_group_one_shot_alarm_at_the_counter_fires_at_once`
(`esp-periph/tests/devices.rs`); `resp_rec_is_set_after_an_acknowledged_write_and_clear_after_a_nack`
(`esp-periph/src/i2c.rs`); `radio_analog_registers_take_byte_and_half_word_access`
(`esp32s3/src/bus/tests.rs`). Changed: `systimer_periodic_repeats` enabled comparator 1
with bit 25, which is `TIMER_UNIT1_CORE1_STALL_EN`, now bit 23;
`reboot_keeps_what_silicon_keeps` expects `CONF` at its reset value after a reboot;
`read_flush_reports_timer_and_rmt_threshold_sources` enables comparator *t* with
`24 - t`.

**Checks** (Rust 1.99.1, macOS arm64):

- `cargo clippy --workspace --all-targets -- -D warnings`: clean
- `cargo clippy --release --target wasm32-unknown-unknown -p esp32sim-wasm --features jit-tests -- -D warnings`: clean
- `ESP32SIM_ROM_DIR=<esp-rom-elfs 20260528> cargo test --release --workspace -- --include-ignored --skip external_`:
  1047 passed, 0 failed
- `tools/wasm-build.sh && node tools/wasm-test.mjs hello c3-hello c6-hello c6-energy-scan c6-contiki c6-contiki-net c6-rpl-net panel`: all ok
- `node tools/check-evidence-privacy.mjs`: pass
- CPU time against `main`, median `user` of five alternating runs, `--max-seconds 30`:
  S3 `hello` 0.29 s and 0.29 s, `c3-hello` 2.85 s and 2.83 s, `c6-hello` 2.04 s and
  2.05 s (main, branch); the C3's and C6's instruction counts are identical, the S3's
  196 lower (item 1)
- Firmware: the two `esp-hal` firmwares of #… run unchanged on the S3, with CPENABLE set
  to 0xff from the host

**Not covered:** item 5 of #… (CPENABLE when the application starts: 0xff on silicon;
the model's reset value of 0 is left for a maintainer, since changing it fails
`repeated_reset_clock_hold_and_stall_release`); the C6's timer-group clock source; the
timer groups' watchdogs.

---

## Not for esp32sim

- **`esp` toolchain 1.99.0.0** cannot link `esp-hal` 1.2 firmware for the S3, including
  `esp-generate` 1.4.0's unmodified template, in debug and release: "dangerous
  relocation: l32r: literal placed after use: (.literal+0x28)" in `__pre_init`
  (`.rwtext`). 1.98.1.0 links the same code. A report would go to `esp-rs/rust` (or
  `esp-rs/esp-hal`); no existing issue was found.
- **The twin's in-the-loop driver** (`twin2-protocols/src/node/hil.rs`) takes a node's
  first `Hello` at `connect` and ends the session on any later one. A node that boots
  while the driver connects sends two, its boot `Hello` and its answer to `Describe`,
  and the second ends the session. A `Hello` whose `uptime_us` is not lower than the
  last one's is no restart. Seen only while the emulated node's clock was stalled;
  book code, not changed yet.
