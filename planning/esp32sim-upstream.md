# esp32sim: issue and pull request

**Published on 23 October 2026** from the account `ldicocco`: the issue as
[mikroverk/esp32sim#280](https://github.com/mikroverk/esp32sim/issues/280), the pull
request as [#281](https://github.com/mikroverk/esp32sim/pull/281) (branch
`esp-hal-firmware` of `ldicocco/esp32sim`, three commits). The texts below are the
drafts they were made from; on GitHub, paragraphs are unwrapped, the issue names #281
and the pull request #280. The code comments were brought in line with the contribution
guide before the commits (ESP-IDF v5.5.4 headers cited, NRX's range from `0x6001_CC00`).

**Status on 23 October, 18:30 UTC:** the pull request's checks ran and pass (`test`,
`native-aarch64`); no review or comment yet on either. Upstream `main` moved to
`a6e0b60e` (#270, which also touches `esp32s3/src/bus.rs`); the branch merged onto it
locally passes clippy with `-D warnings` and 1,056 tests, so it needs no update.

**Review on 24 October, 07:47 UTC** by `joakimeriksson` (collaborator, who merges the
project's pull requests): verdict "merge". Every register fact checked against IDF
v5.5.4's headers; 1,046 tests pass on the head and 1,060 on a merge with `main`
`b97fdc7c` (#270, #277), so no rebase is needed. They ran an esp-hal 1.2.2 firmware on the
C6 that hangs on `main` and runs on the branch. Two low points, not blocking, and one
taken over:

- On the C6 the alarms fire at half their time by SYSTIMER (1000 µs for 2000 µs), the
  clock-source point left out of #280. "Worth a line in the body or an issue so it stays
  findable."
- The immediate fire is one-shot only, so an auto-reload alarm armed behind the counter
  still waits for the wrap; "a comment saying that it is deliberate would save the next
  reader a question".
- Item 5 of #280 (CPENABLE 0xff at the application's entry) they take on their side, with
  the test `repeated_reset_clock_hold_and_stall_release`.

**Item 3 in someone else's pull request.** #282 by `aljamund` (first-time contributor,
23 October, 22:18 UTC), "I2C `SR.RESP_REC` reads 1 when the slave acknowledges", is the
book's I²C fix: `!nack` on the S3, C3 and C6, the classic ESP32 unchanged, with a test on
the C3 and a reading from a C3 (rev v0.4) silicon, `RESP_REC` 1 after an acknowledged
read and 0 after a NACK. The same collaborator reviewed it "merge" (07:47 UTC), noting
that `!nack` reads 1 from reset where silicon reads 0 until a first ACK. So the second
pull request planned above is no longer needed; what #282 lacks is a reading on an S3,
which a board with the SHT40 could add as a comment there.

### Follow-up (24 October), published

**Published on 24 October, 09:55 UTC**, with the author's approval, from `ldicocco`: the
commit `e308655f` pushed to `esp-hal-firmware` (now the pull request's head), the body's
C6 item, and the reply
([#281, comment 6382814183](https://github.com/mikroverk/esp32sim/pull/281#issuecomment-6382814183)).
The reply's last bullet was changed before posting, with the author's approval, to name
#282. `gh pr edit` fails with this token (it lacks `read:org`); the body was changed
through the REST API instead (`gh api -X PATCH repos/mikroverk/esp32sim/pulls/281 -F
body=@FILE`), and the reply posted as an issue comment the same way.

**A fourth commit** on `esp-hal-firmware`, a comment only (no test or golden changes),
in `esp-periph/src/timg.rs` after the quote on the one-shot alarm:

```rust
        // One-shot only, on purpose: an auto-reload alarm armed at or behind the counter still
        // waits for the wrap, because firing it at once would also mean modelling the reload that
        // follows. Nothing arms one there: esp-hal 1.2.2's `PeriodicTimer::start` resets the
        // counter to 0 and arms one period ahead, and IDF's gptimer arms ahead too.
```

Commit message: `esp-periph: say why only a one-shot alarm behind the counter fires at
once`. `PeriodicTimer::start` checked in esp-hal 1.2.2 (`src/timer/mod.rs`: `reset`, then
`enable_auto_reload(true)`, `load_value(period)`, `start`, which resets the counter).

**The pull request's body**, in "Not covered", the C6 item becomes:

> the C6's timer-group clock source: the model's timer groups tick at the 80 MHz APB
> clock, and esp-hal selects XTAL (40 MHz), so on the C6 an alarm fires after half its
> time by SYSTIMER (1000 µs for a 2000 µs one, as the review below measured);

**A reply** on the pull request, as posted:

> Thanks for the careful review, and for running a firmware of your own on the C6.
>
> - The C6's clock source is now in the description's "Not covered" list, with your
>   numbers.
> - The one-shot restriction is deliberate; the new commit says so in `timg.rs`, next to
>   the quote, and why nothing arms an auto-reload alarm behind the counter today. It
>   changes a comment only.
> - Thanks for taking item 5. Item 3 (I2C) is now in #282, which makes the same change
>   the firmware here needed; I can add a reading from an S3 there once an SHT40 is
>   wired.

### Merged (24 and 25 October)

`joakimeriksson` merged #282 on 24 October, 21:31 UTC, and #281 on 25 October, 08:19
UTC; upstream `main` is at `f1b5c5d5`, the merge of #281. Every fix the book carried is
there (the I²C one as #282 wrote it), so on 25 October the book moved its `rev` to
`f1b5c5d5` and removed `volume-2/code/vendor/esp32sim/` and the `[patch]` section. No
release includes the fixes yet (`v0.3.0` is older). Issue #280 is still open: #281
"addresses items 1, 2 and 4", #282 does not name it, and item 5 (CPENABLE) is not in
`main` (the core still resets it to 0), so the book still sets it from the host.

**A comment on #280**, posted with the author's approval on 25 October, 12:28 UTC, from
`ldicocco`, paragraphs unwrapped
([comment 6397641529](https://github.com/mikroverk/esp32sim/issues/280#issuecomment-6397641529));
the issue stays open for item 5, the only place upstream that tracks it:

> #281 and #282 are merged, which covers items 1 to 4:
>
> - 1 (SYSTIMER) and 2 (timer-group alarms): #281
> - 3 (I2C `SR.resp_rec`): #282
> - 4 (S3 byte access to the radio's analog registers): #281
>
> The firmware from the report now runs on `main` (`f1b5c5d5`) with no patched crates,
> CPENABLE still set from the host. That leaves item 5, which was taken on in the review
> of #281, so I'll leave this open for it, unless you'd rather track it in an issue of
> its own and close this one.

### Since then (27 October to 23 December)

- **27 October:** `mfiumara` closed #280 ("Everything seems resolved here"), although
  CPENABLE still resets to 0 on `main`. Whether to reopen it was the author's call.
- **9 November:** another user, `frozenprocess`, opened #349, "esp32s3 (and esp32)
  CPENABLE should not reset to 0", with an `esp-rtos` firmware that faults in
  `rur.fcr`; item 5 is tracked upstream again without the author's doing. No reply by 18
  November.
- **15 November: release 0.4.0** (tag `v0.4.0`, `357b0e54`), the first after 0.3.0; it
  contains #281 and #282, and its notes name both. On 18 November the book's workspace
  moved from `rev = "f1b5c5d5…"` to `tag = "v0.4.0"`; the emulated runs print what they
  did, except the boot after a reset (7146 µs instead of 7218), from #323, which
  restarts CCOUNT on a CPU reset. CPENABLE still resets to 0 in 0.4.0, so the book
  still sets it from the host.
- **23 November:** #373, "The value for `cpenable` in a real board is 0xff", merged; it
  closed #349, and with it item 5 of #280. Nothing from the author's side was needed.
- **23 December, 11:44 UTC: release 0.5.0** (tag `v0.5.0`, `df873fe5`), the first with
  #373; its notes name it ("`cpenable` resets to 0xff"). The book moved to `tag =
  "v0.5.0"` the same day and removed `emu::Esp32s3::enable_fpu`, so it no longer patches
  or sets anything of the emulator's. With the firmware rebuilt on that day's lock, the
  emulated runs tell the same story: the node is up at 7171 µs (7117 before), the boot
  ROM and the bootloader write 25 log lines (33 before), and two runs print the same
  lines. Every item of #280 is now upstream and released.

Drafts for <https://github.com/mikroverk/esp32sim>, read before anything was
published. They report what Volume 2, Chapter 14 needed to run its `esp-hal` firmware in
esp32sim; the book carries the same fixes in `volume-2/code/vendor/esp32sim/` until they
are released.

**What goes where.** The pull request carries the three fixes that Espressif's
documentation states and a board is consistent with (SYSTIMER, the timer groups, the
S3's byte access to the radio registers). The issue reports all five items. The I²C fix
waits: it contradicts the register field's documented meaning and has not been checked
on silicon, so the issue asks about it, and a second pull request follows once a board
with an I²C device (the chapter's SHT40) confirms it. The book keeps all four fixes in
its vendored copy meanwhile.

**The branch.** `volume-2/code/vendor/esp32sim/esp32sim.patch` is the book's whole
change against upstream commit `20117b0813ad3e9a1a6e5379794e1ad89290bda1`: the fixes,
their tests and the regenerated goldens. The pull request is that patch without the
I²C fix, which lives entirely in `esp-periph/src/i2c.rs`. Upstream moves fast, so the
branch is made on its `main` of the day the pull request is opened, and the checks are
run again there:

```sh
gh repo fork mikroverk/esp32sim --clone
cd esp32sim && git switch -c esp-hal-firmware
git apply --3way ../bevy-beyond-games/volume-2/code/vendor/esp32sim/esp32sim.patch
git checkout -- esp-periph/src/i2c.rs      # the I2C fix waits for its own pull request
```

Commits, one per item (the contribution guide asks for one topic per pull request; the
three are one topic, "esp-hal firmware boots and runs", and the description offers to
split them):

1. `esp-periph: SYSTIMER resets with unit 0 counting; comparator t is enabled by bit 24 - t`
   (with the S3 goldens it changes)
2. `esp-periph: timer group resets to divider 1, which divides by 2; a one-shot alarm at or behind the counter fires at once`
3. `esp32s3: byte and half-word access to the radio's analog registers`

Later, in a pull request of its own: `esp-periph: I2C SR.resp_rec reads 1 after an
acknowledged transfer`, with its test, once confirmed.

No `Co-authored-by` trailer and no tool attribution, in the commits or on GitHub.

---

## The issue

**Title:** esp-hal (Embassy) firmware on the S3 and C6: timer, I2C and bus behaviour
that ESP-IDF firmware never exercised

**Body:**

I am running firmware built with `esp-hal` 1.2.2, `esp-rtos` 0.4.0 and Embassy, without
ESP-IDF, on the S3 and the C6: images from `espflash save-image --merge`, booted from the
mask ROM through the image's bootloader. ESP-IDF firmware never takes some of the paths
this firmware takes, and five things stopped it. The pull request #… fixes items 1, 2
and 4; item 3 is a question, and item 5 comes with a reading from a board.

Setup: esp32sim at `20117b08`, macOS arm64, Rust 1.99.1. Firmware: `esp-hal` 1.2.2,
`esp-rtos` 0.4.0, `esp-println` 0.18.0, built with Espressif's toolchain 1.98.1.0 (S3) or
stable 1.99.1 (C6). ROMs from esp-rom-elfs 20260528. The firmware: an Embassy node with a
2 ms scan task, COBS frames on USB-Serial-JTAG, a GPIO input and output, and an SHT40
on I2C through a `BoardModel` device; and a controller that takes its inputs over
USB-Serial-JTAG only.

**1. SYSTIMER does not count until the firmware enables it.** `Systimer::new()` resets
`CONF` to 0, so unit 0 stands still. Silicon resets it to `0x4600_0000`, with
`TIMER_UNIT0_WORK_EN` set (IDF v5.5.4
`components/soc/esp32s3/register/soc/systimer_reg.h`, and the C3's and C6's; the
`esp32s3` 0.36, `esp32c6` 0.25 and `esp32c3` 0.34 PACs agree, `src/systimer/conf.rs`,
`RESET_VALUE`). ESP-IDF enables the counter itself; `esp-hal`
relies on the reset value: `Instant::now` reads unit 0 (`esp-hal` 1.2.2,
`src/time.rs` and `src/timer/systimer.rs`), so the firmware's time stays 0 and every
timer wait lasts for ever. In the same register, comparator *t* is enabled by bit
`24 - t` (`TARGET0/1/2_WORK_EN` at bits 24, 23 and 22, same headers); the model reads
`24 + t`, which only comparator 0 survives. Bits 25 and 26 of the reset value are unit
1's stall bits, which `24 + t` would read as comparators 1 and 2.

**2. Timer group alarms.** `esp-rtos` 0.4.0 drives TIMG0's timer 0 as a one-shot timer
(`esp-hal`'s `OneShotTimer::schedule`: stop, reset the counter through `LOAD`, set the
alarm, start), and three things in the model combine:

- `TnCONFIG` resets to 0 in the model and to `0x6000_2000` on silicon: counting up,
  autoreload, divider 1 (IDF v5.5.4
  `components/soc/esp32s3/register/soc/timer_group_reg.h`, and the C3's and C6's). `esp-hal` keeps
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
not read the register on a board with an I2C device: could someone with one confirm? I
have the change ready (bit 0 reads 1 after an acknowledged transfer on the 8-command
controllers, the classic controller unchanged, with a test) and will send it once the
direction is confirmed.

**4. S3: byte access to the radio's analog registers.** `esp-hal`'s sleep setup, run
from `esp_hal::init`, clears bits of `NRXPD_CTRL` (NRX + 0xd4, `0x6001_ccd4`) with
`l8ui`/`s8i`, next to FE, FE2 and BB (IDF v5.5.4
`components/soc/esp32s3/include/soc/nrx_reg.h` and `register/soc/reg_base.h`);
Espressif's SVD declares the register 8 bits wide (`esp32s3` PAC 0.36,
`src/nrx/nrxpd_ctrl.rs`, `type Ux = u8`). The S3 bus rejects every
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

With items 1 to 4 changed in my copy and CPENABLE set to 0xff, both firmwares run
unchanged on the S3 (the C6 needs 1 to 3): the node for 16 emulated seconds, the same on every run, and the
controller for 90 s against a host simulation over a pseudo-terminal.

**On a board.** The same firmware runs on an ESP32-S3 (revision v0.2, 8 MB in-package
flash), where it shows what the fixes assume: its clock advances from power-on,
although `esp-hal` never enables SYSTIMER's counter (item 1); its timers wake its tasks
every 2 ms (item 2); the byte writes to NRX in `esp_hal::init` go through (item 4); and
CPENABLE reads 0xff at `main` (item 5). The controller, in the loop of a host simulation
for 90 s, printed the same results on the board as in the patched emulator, to the
hundredth of a second. Item 3 is not checked: that board has no I2C device, and on it
a write to an absent address is reported as a NACK, as expected.

Two things I noticed and left alone: on the C6, the timer groups tick in the model's APB
domain (80 MHz), while `esp-hal` selects and assumes XTAL (40 MHz, PCR
`TG0_TIMER_CLK_SEL`), so TIMG alarms fire twice too early there (`esp-rtos` copes once
item 2 is fixed); and the timer groups' watchdogs remain stubs.

---

## The pull request

**Title:** esp-periph, esp32s3: what esp-hal firmware needs from SYSTIMER, the timer
groups and the S3 bus

**Body:**

Fixes items 1, 2 and 4 of #…: firmware built with `esp-hal` 1.2.2 and `esp-rtos` 0.4.0
stopped on the S3 and the C6, at boot or at its first timer wait. One commit per item;
happy to split them into separate pull requests.

- **SYSTIMER** (`esp-periph/src/systimer.rs`): `CONF` resets to `0x4600_0000`, so unit 0
  counts from power-on, and comparator *t* is enabled by bit `24 - t`.
- **Timer group** (`esp-periph/src/timg.rs`): `TnCONFIG` resets to `0x6000_2000`; a
  divider of 1 divides by 2; a one-shot alarm armed at or behind the counter fires at
  once, and `alarm_gap` and `deadline` report it as due now.
- **S3 bus** (`esp32s3/src/bus.rs`): byte and half-word accesses to the radio's analog
  blocks, FE2, FE, NRX and BB (the 4 KB at `0x6000_5000`, `0x6000_6000` and
  `0x6001_D000`, and from `0x6001_CC00` to `0x6001_D000`), become a read-modify-write of their word;
  every other peripheral keeps the 32-bit rule. It also edits `esp32s3/src/bus.rs` and
  `esp32s3/src/bus/tests.rs`, which #258, #270 and #276 touch too, in other functions.

The register facts and their sources are in #… and in the code comments: ESP-IDF
v5.5.4's register headers (the PAC crates, built from Espressif's SVD, agree), the
ESP32 TRM's prescaler rule as `esp-hal` quotes it, IDF v5.5.1's GPTimer guide and
`timer_ll.h`. On an ESP32-S3 board, the same firmware shows the behaviour each fix
assumes, as far as it exercises it (#…, "On a board"); no register was compared with
silicon one by one.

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
(`esp-periph/tests/devices.rs`); `radio_analog_registers_take_byte_and_half_word_access`
(`esp32s3/src/bus/tests.rs`). Changed: `systimer_periodic_repeats` enabled comparator 1
with bit 25, which is `TIMER_UNIT1_CORE1_STALL_EN`, now bit 23;
`reboot_keeps_what_silicon_keeps` expects `CONF` at its reset value after a reboot;
`read_flush_reports_timer_and_rmt_threshold_sources` enables comparator *t* with
`24 - t`.

**Checks** (Rust 1.99.1, macOS arm64):

- `cargo clippy --workspace --all-targets -- -D warnings`: clean
- `cargo clippy --release --target wasm32-unknown-unknown -p esp32sim-wasm --features jit-tests -- -D warnings`: clean
- `ESP32SIM_ROM_DIR=<esp-rom-elfs 20260528> cargo test --release --workspace -- --include-ignored --skip external_`:
  1046 passed, 0 failed
- `tools/wasm-build.sh && node tools/wasm-test.mjs hello c3-hello c6-hello c6-energy-scan c6-contiki c6-contiki-net c6-rpl-net panel`: all ok
- `node tools/check-evidence-privacy.mjs`: pass
- CPU time against `main`, median `user` of five alternating runs, `--max-seconds 30`:
  S3 `hello` 0.29 s and 0.29 s, `c3-hello` 2.85 s and 2.85 s, `c6-hello` 2.05 s and
  2.07 s (main, branch; the C6's runs spread over 2.04 to 2.06 s and 2.05 to 2.09 s);
  the C3's and C6's instruction counts are identical, the S3's 196 lower (item 1)
- Firmware: the controller of #… runs unchanged on the emulated S3, with CPENABLE set
  to 0xff from the host, and its 90 s run printed the same results there as on an
  ESP32-S3 board (rev v0.2); the node runs too, but reads its I2C sensor only with item
  3 of #…

**Not covered:** item 3 of #… (I2C `SR.resp_rec`), which waits for a confirmation from
silicon; item 5 (CPENABLE when the application starts: 0xff on silicon; the model's
reset value of 0 is left for a maintainer, since changing it fails
`repeated_reset_clock_hold_and_stall_release`); the C6's timer-group clock source; the
timer groups' watchdogs.

---

## Not for esp32sim

- **`esp` toolchain 1.99.0.0** cannot link `esp-hal` 1.2 firmware for the S3, including
  `esp-generate` 1.4.0's unmodified template, in debug and release: "dangerous
  relocation: l32r: literal placed after use: (.literal+0x28)" in `__pre_init`
  (`.rwtext`). 1.98.1.0 links the same code. 1.100.0.0 (10 November) fails the same way
  for all six of the book's builds (checked 12 November). A report would go to
  `esp-rs/rust` (or `esp-rs/esp-hal`); no existing issue was found, again on 12 November.
- **The twin's in-the-loop driver** (`twin2-protocols/src/node/hil.rs`) takes a node's
  first `Hello` at `connect` and ends the session on any later one. A node that boots
  while the driver connects sends two, its boot `Hello` and its answer to `Describe`,
  and the second ends the session. A `Hello` whose `uptime_us` is not lower than the
  last one's is no restart. Seen first while the emulated node's clock was stalled.
  **Fixed on 23 October** (evening), with tests (`twin2-protocols/tests/hil.rs`): on a
  board, it was hidden by the lost zero below, and it would hit every first connection
  after a boot on Linux once the zero is fixed (the plan's Appendix C, "the first frame
  on the S3's USB port").
- **`esp-hal`'s asynchronous USB-Serial-JTAG write loses bytes** written while the IN
  FIFO is full: the firmware's leading zero, when the bootloader's text still fills it.
  Worked around in the book's three firmwares (`flush` before the zero). **Filed on 23
  October** with the author's approval, from `ldicocco`, as
  [esp-rs/esp-hal#6587](https://github.com/esp-rs/esp-hal/issues/6587), in the bug
  template (description, reproducer, expected behavior, environment). No existing issue
  was found. Before filing, a minimal reproducer, an `esp-generate` project that writes
  `<first>` and then `<second>` once at boot (its files are in the issue), showed it on the board:
  `<first>` missing after `espflash reset` and `cat` on the port, in three resets out of
  three, on esp-hal 1.2.2 and on `main` at `fad4e449`; with `flush` first, present in three
  out of three on both. The board was then flashed back to `twin2-cell` (`loop`). The
  draft the issue grew from:

  > **Title:** usb_serial_jtag: write_async drops bytes written while the IN FIFO is full
  >
  > `UsbSerialJtagTx::write_async` (esp-hal 1.2.2, and `main` on 23 October 2026)
  > writes each chunk of up to 64 bytes to `EP1` and only then waits for
  > `SERIAL_IN_EP_DATA_FREE`. If the FIFO is already full when a write starts, the
  > bytes of that chunk are dropped without an error. The blocking `write` has the same
  > order.
  >
  > This happens on the first write after a reset when no host has the port open: the
  > ROM and the second-stage bootloader print to USB-Serial-JTAG, and up to 64 bytes of
  > their text stay in the FIFO until a host reads it. An application that starts with
  > a delimiter (a zero before COBS frames) loses the delimiter, and its first frame
  > arrives joined to the bootloader's last line.
  >
  > Seen on an ESP32-S3 (rev v0.2) with esp-hal 1.2.2 and Embassy: a task writes `[0]`
  > and then COBS frames with `embedded_io_async::Write::write_all` on the `Tx` half of
  > `UsbSerialJtag::new(usb).into_async().split()`. After `espflash reset`, opening the
  > port shows `I (99) esp_image: segment 2: paddr=00015c24 vaddr=40378000 size=`
  > directly followed by the first frame, without the zero, in three resets out of
  > three. With `tx.flush().await` before the first write (WR_DONE, then wait until the
  > FIFO has room), the zero arrived in three resets out of three.
  >
  > Waiting for `serial_in_ep_data_free` before writing, as `write_byte_nb` checks it,
  > would avoid the loss.
