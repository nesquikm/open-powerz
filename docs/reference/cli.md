# `powerz` CLI reference

`powerz [GLOBAL OPTIONS] <COMMAND> [OPTIONS]`. Run `powerz <COMMAND> --help` for
the built-in help.

## Commands

| command | what it does | options |
|---|---|---|
| `list` | One line per attached meter: model, serial, USB bus/address. With none attached it prints `no POWER-Z devices found` to stderr and still exits 0. | `--json` (array of `model`, `serial`, `bus`, `address`), `--include-demo` (also list the simulated demo device), `--hide-serial` (see [Hide serial numbers](#hide-serial-numbers)) |
| `info` | Model, mode (`application`, `bootloader`, `bootloader (old, 2.1-style; experimental CLI-only flash with --experimental-old-bootloader)` or `unknown`), application firmware and bootloader versions with their dates, hardware version, serial and UID, then one `Warning:` line per firmware warning: older than 1.7.0, or older than 2.0.7 (the newest version known). Outside application mode it prints only the mode and sends nothing. Each part (the bootloader block, the application block, HEAD, the OTP block, then the UID) that cannot be read costs only that part: the rest, the dated versions and the version warnings are still printed. When HEAD cannot be read it adds `Update check: unavailable (<reason>)`, with the reason and the raw reply. A HEAD field of 0 means the firmware is current; any other value (2.0.6 and 2.0.7 answer `0x00001000`) is reported the same way as an unrecognised reply naming the field and the raw bytes, never as "update required", because what that field means is not yet confirmed on a real meter. Each info block that cannot be read adds one `Firmware status: <problem>` line naming the block, its address and why; its version then prints as `unknown`. The OTP block and the UID are read last, once each: one that cannot be read adds the same line and leaves the serial or UID blank. If the meter cannot be reconnected after a failed step, the remaining steps are skipped and one `Firmware status:` line says so; `info` still succeeds. | `--json` (top level: `model`, `mode`, `firmware_version`, `hardware_version`, `update_required` (null when HEAD was not read or its field was not 0), `warnings` as codes `too_old` / `outdated`, `firmware_problems` (one line per part that could not be read, empty when all were read), `serial`, `uid` (a text field whose part was not read is empty); plus `application` and `bootloader`, each an object with `model`, `version` and `date`, or null), `--hide-serial` (see [Hide serial numbers](#hide-serial-numbers)) |
| `read` | One snapshot: VBUS (V), IBUS (A, signed), power (W), temperature (°C), D+, D−, CC1, CC2 (V). | `--json` (`vbus_v`, `ibus_a`, `power_w`, `temp_c` or null, `dp_v`, `dm_v`, `cc1_v`, `cc2_v`) |
| `settings` | The meter's settings block, read-only: language, brightness, dim timeout, startup logo, theme, auto-rotate, rotation, sample rate, and the voltage, current and offset calibration values as raw numbers. Each line ends with its confidence tag, `[confirmed]` (checked on a meter's screen) or `[inferred]`. It sends one GET_DATA read and never writes a setting (`settings set` does). A block whose CRC-32 check fails is reported as an error instead of being decoded: it exits 6 with the steps for a save in the meter's menu (a logo write leaves the block in that state until such a save), and `--raw` still prints the block and exits 0. Bulk pipe (or `sim`) only. | `--json` (`fields`: one object per field with `key`, `label`, `value`, `tag`), `--raw` (hex dump of the 180-byte block, 16 bytes per line with offsets, printed even when the CRC fails) |
| `settings set` | Writes `<field>=<value>` changes: `language=chinese\|english`, `brightness=1..100`, `dim_timeout=off\|15\|30\|60`, `startup_duration=off\|1\|3\|5` (seconds the startup screen, and so the logo, shows), `theme=blue\|green\|pink\|orange\|yellow\|dark-green\|cyan`, `rotation=0\|90\|180\|270`, `sample_rate=2\|10\|50\|1000`; fields left out keep their values. Calibration and auto-rotate are never written, nor the logo image itself (`logo write` does that). Without `--i-understand`, or with a value out of range, it exits 2 and sends nothing. It reads the settings, sends one settings write over the meter's CDC serial port (the meter ignores it over bulk), reads them back and prints them like `settings`, then says on stderr that the meter's screen shows the change after you change that value in its menu, one step and back. A read-back that differs exits 5 naming the field; nothing is retried. A field the meter holds out of range and you did not change is refused (exit 5, naming it): set that field too. A settings block that fails its CRC check (for example after a logo write, before the save in the meter's menu) is refused with exit 6 and the menu-save steps, and no settings write is sent. Bulk pipe (or `sim`). | `--i-understand`, `FIELD=VALUE`… |
| `records list` | The offline records stored on the meter, one table row each: number (1-based), name, sample interval, points, duration (`h:mm:ss`), charge (Ah), energy (Wh) and offset in the record area. Charge and energy are shown as magnitudes, as the meter's screen shows them (the meter stores them signed, negative for one current direction). Authenticates, then sends one GET_DATA read of the record list; never writes. With no records it prints `No offline records on the meter.` Bulk pipe (or `sim`) only. | `--json` (`records`: one object per record with `index`, `name`, `interval_s`, `points`, `capacity_points`, `duration_s`, `charge_ah` and `energy_wh` (magnitudes), `charge_raw_uah` and `energy_raw_uwh` (the stored signed values, µAh and µWh), `offset`) |
| `records get` | Downloads record `N` (as `records list` numbers it) or every record with samples (`--all`) as CSV files named `NN_<name>.csv` in the output directory, in the `stream` CSV layout (see [Output formats](#output-formats)); characters outside letters, digits, `-` and `_` in the name become `_`. An existing file of the same name is replaced. Reads the record list once, then each record as consecutive memory reads of at most 256 bytes (the most the meter returns per read); never writes to the meter. A number outside the list is refused with exit code 2 and nothing is read or written. Prints one line per written file with its row count. Bulk pipe (or `sim`) only. | `N` or `--all`, `--out DIR` (default `.`, must exist), `--json` (`written`: one object per file with `index`, `name`, `rows`, `path`) |
| `records delete` | Deletes record `N` (as `records list` numbers it) or every record (`--all`). Without `--i-understand` it exits 2 and touches nothing. Unless `--yes`, it asks you to type the record name (or `all`); anything else exits 2 and deletes nothing. It first backs the affected records up as `NN_<name>.csv` files in `--out` (the `records get` download); a failed backup exits 5 and deletes nothing. It then rewrites the meter's record list and reads it again: it prints `deleted "<name>"` and the number of records left, or, when the re-read does not match, exits 5 naming the backup folder without retrying. Bulk pipe (or `sim`) only. | `N` or `--all`, `--i-understand`, `--yes`, `--out DIR` (default `.`, must exist) |
| `watch` | The `read` view, refreshed until Ctrl-C. Redraws in place on a terminal, one line per refresh otherwise. If a snapshot times out, watch skips that refresh and retries at the next one. With `--source cdc` the values come from the ADCNEW stream the meter pushes on its CDC serial port: the meter's CDC port is opened whatever `--transport` says (not with `hid`), no CONNECT and no sign-in are sent, each refresh shows the latest pushed record in the same format (temperature `-`, the stream has none), and the stream is stopped when watch ends. If the meter keeps echoing the start (for example while another program streams over USB), watch falls back to ADC snapshots on the same port and prints one note on stderr. Over `--transport cdc` every request takes only the reply with its own id; stream frames, echoed starts and text lines the meter sends meanwhile are skipped. A watch that polls over CDC while the desktop app or the web edition streams the same meter pauses the app's queue stream; the app shows a notice while it lasts. | `--interval MS` (default 200, minimum 50), `--source poll\|cdc` (default `poll`) |
| `stream` | Records the ADC sample stream to CSV until Ctrl-C or `--duration`; prints the sample count and any gaps to stderr. With `--source cdc` it records the ADCNEW stream the meter pushes on its CDC serial port instead of the ADC queue: the CDC port is opened whatever `--transport` says (not with `hid`), no CONNECT and no sign-in are sent, `--rate` must be 50 or 1000, `TEMP` stays empty (the stream has none), and the stream is stopped at the end. If the meter echoes the start, as it does for some seconds after a bulk session, a notice is printed and the start is sent again after 12 s of quiet (giving up after 3 echoes). It then prints one line `<n> records, <g> gaps, <d> dropped frames, <c> CRC errors` (dropped frames: good frames not read in time; CRC errors: frames with a bad CRC or length), followed by one line per gap. | `--rate {2,10,50,1000}`, `--csv FILE` (created or overwritten), `--duration SECONDS` (device time, fractions allowed), `--source poll\|cdc` (default `poll`) |
| `pd` | Captures USB PD traffic (messages and events) until Ctrl-C and prints one line per record: elapsed ms, sender (`meter` or `line`), then for a message its SOP, PD header and data objects in hex and a one-line decoded summary that starts with the message name; for an event its name, with the CC line or a detail where it has one. Bulk pipe (or `sim`) only. | `--json` (one JSON object per record, JSON Lines), `--save FILE` (also save the capture as a [pdcap file](pdcap.md)) |
| `pd decode` | Prints the records of a saved [pdcap file](pdcap.md) as `pd` would; no meter needed. On a damaged file it prints every record before the damage, then the line number where reading stopped, and exits 2. A file it cannot open or read, or one that is not a pdcap file, also exits 2. | `--json`, `FILE` |
| `pd send` | Sends one custom PD message through the meter: a control message on SOP as `pd cmd=`, everything else as `pd data=`. See [Custom PD messages](#custom-pd-messages). | `HEX` or `--preset discover-identity-cable`, `--sop {sop,sop1,sop2}` (default `sop`), `--allow-high-voltage`, `--json` |
| `trigger` | Asks a charger for a voltage through the meter (protocol triggering). One subcommand per protocol; see [Protocol triggering](#protocol-triggering). | `pd`, `qc`, `qc3`, `fcp`, `afc`, `sfcp`, `scp`, `vfcp`, `tfcp`, `ufcs` |
| `detect` | Detects the charger's fast-charging protocols: BC1.2, Apple, and the automatic list on request. Never raises VBUS above 5 V. See [Detection](#detection). | `--list`, `--list-plus`, `--stall-secs N` (default 45), `--json` |
| `console` | Raw PDM text console: sends the command lines it reads from stdin and prints what was sent and received, with times. See [Console](#console). | `--allow-high-voltage` |
| `firmware info` | Reads a local firmware container file (`.mencrypt`) and prints its vendor, container version, model, version, date, CRC-32, size and English release notes. Needs no meter and never decrypts the file. A broken, oversized (over 8 MiB) or unreadable file is refused with exit code 2 and the reason, prefixed with the file name. | `FILE`, `--json` (`vendor`, `container_version`, `model`, `version`, `date`, `crc` as 8 hex digits, `size`, `release_notes_en`) |
| `firmware probe` | Read-only check for either mode: prints the meter's USB identity (vendor and product IDs, product string, mode, and each interface's class and string) without opening it, then each interface's endpoints (address, direction, transfer type, max packet size and polling interval, e.g. `endpoint 0x82: IN, interrupt, max packet 8, interval 10`) and string descriptors 1 to 4 (read in US English). Then over the bulk pipe it sends only CONNECT and HEAD and prints the results. A timed-out CONNECT or HEAD names the half that timed out: `(OUT write)` or `(IN read)`. When the meter is not in application mode and the standard CONNECT timed out, the probe retries CONNECT and HEAD in three read-only variants and prints one `variant <name>:` line each: `no-drain-no-clear-halt` (no drain and no clear-halt before the write), `in-before-out` (the IN read is posted before the OUT write) and `all-in-endpoints` (reads every IN endpoint of the vendor interface, bulk and interrupt, and takes the first reply). The variants send nothing but CONNECT and HEAD. A variant CONNECT reply that is neither ACCEPT nor REJECT prints as `raw <hex>`. A last line, `First variant to answer: <name>` (or `none`), names the first variant the meter replied to at all (ACCEPT, REJECT or any other reply to its CONNECT or HEAD). It always uses the bulk pipe, whatever `--transport` says (except `sim`). If the meter has no vendor-class interface, it prints the identity and sends nothing. A SYNC reply to CONNECT or HEAD means a bootloader left mid-download by an interrupted update: the probe sends nothing more and exits 5, asking you to unplug the meter and hold Back while plugging it back in. | `--json` (`vid`, `pid`, `product`, `mode`, `interfaces`, `connect`, `head`, `head_field`, `head_raw`, `connect_timeout`, `head_timeout`, `strings`, `variants`, `variant_answered`). `head_raw` holds the reply in hex when it did not decode, and also next to `head_field` when the meter answered with reply id 0 (as it does in application mode), so a run records exactly what it said. Each interface carries an `endpoints` array (`address`, `direction`, `transfer`, `max_packet_size`, `interval`); `strings` maps each string descriptor index (`1` to `4`) to its text, `null` when the device has no string there, or `{"unavailable": "<reason>"}` when it could not be read. `connect_timeout` and `head_timeout` are `out` or `in` (which half timed out), `null` otherwise. `variants` lists each variant's `name`, `connect` (`accepted`, `rejected`, `raw` or `timed out`), `connect_raw` (the CONNECT reply in hex when `connect` is `raw`, else `null`), `head`, `head_field` and `head_raw` (the raw or rejected HEAD reply in hex, else `null`); it is empty when none ran. `variant_answered` names the first variant the meter replied to at all, or `null` |
| `firmware flash` | Flashes a firmware container onto the meter's application area through its bootloader, over the bulk pipe only (`--transport bulk` or `sim`). Refused with exit code 2 and nothing sent unless `--i-understand` is given; the file is then inspected (as `firmware info` does) before any meter is chosen or opened, and a broken or truncated file is refused with exit code 2, prefixed with the file name. From application mode it checks that the file's model matches the meter, opens a session (CONNECT, the UID read and authentication at level 1) and sends the switch to its bootloader, prints the meter's reply to it and asks you to unplug the meter and plug it back in if it does not restart by itself, then waits up to 120 s for the bootloader. A failed authentication stops before the switch is sent. Without `--experimental-old-bootloader`, a meter on the old 2.1 bootloader is refused with exit code 5 before anything is sent to it (supported only experimentally, from the CLI; names the command `powerz firmware flash FILE --i-understand --experimental-old-bootloader`; replug to return; link to the firmware how-to's [old-bootloader section](../how-to/update-firmware.md#old-bootloader)), and a meter that comes back on that bootloader after the switch stops the wait at once with exit code 5 and a message saying it is now in its old bootloader, that it can be retried with the flag while it stays there, and that a replug returns it to the application. With `--experimental-old-bootloader`, a meter in the 2.1 bootloader, whether it was already there (hold Back while plugging it in) or the switch put it there, is flashed; before anything is sent to that bootloader the command prints that this path is experimental, that it was tested on one real meter with bootloader 2.1, started from the bootloader, that a start from the application and a retry after a failed run are not yet verified on a real meter, that open-powerz never sends a write below 0x4000, that bootloader 2.1 keeping that layout and a retry after a failed run are expected but not verified, and that a retry means holding Back while plugging in and running it again. The flag changes nothing on other meters. After the image is accepted it asks for a replug again on the way back to application mode. Prints each stage on its own line (switch, erase, write as bytes done / total about every tenth of the image, verify, finished, return to application mode), then the new version the meter reports, or asks you to unplug and replug the meter if it stays in its bootloader. A failed flash exits 5 with the vendor error number and how to recover. See [Firmware flashing](#firmware-flashing). | `FILE`, `--i-understand`, `--experimental-old-bootloader` |
| `firmware jump` | Switches the meter between modes with one write-only jump over the bulk pipe only (`--transport bulk` or `sim`): `--to bootloader` (from application mode) sends CONNECT, the UID read and authentication at level 1, then JUMP_DFU, and a failed authentication stops before JUMP_DFU; `--to application` (from bootloader mode) sends only JUMP_APROM. Both go through the same strict guard as `firmware flash`; no HEAD or info read is sent. Refused with exit code 2 and nothing sent unless `--i-understand` is given. A meter already in the target mode, in an unknown mode, or on the old 2.1 bootloader is refused with exit code 5 and nothing sent. Once the jump is sent it prints the mode the meter was in, the meter's reply to the jump (`ACCEPT`, `REJECT`, another type or `none`) and asks you to unplug the meter and plug it back in (no buttons) if it does not restart by itself. It then waits up to 120 s and prints the mode the meter is in now; if the meter does not come back in the target mode it exits 5 naming the mode seen (after `--to bootloader`, with the hold-Back hint). See [Firmware flashing](#firmware-flashing). | `--to bootloader\|application`, `--i-understand` |
| `logo preview` | Shows what an image file (PNG, JPEG, BMP or a raw `.bin` logo) becomes as a startup logo: input size, final size, mode, blob size, padded size and the number of 256-byte chunks. The image is scaled down to fit, at most 240×240 opaque (RGB565) or 200×200 with `--alpha` (RGB565 + alpha); a side below 48 pixels adds a warning on stderr. Needs no meter. A file it cannot read or encode exits 2. `--builtin surf` (the open-powerz mascot) or `--builtin surf-wordmark` (the mascot with the "open-powerz" lettering) takes a built-in logo in place of `IMG`: 200×200, always transparent, 469 chunks. Give exactly one of `IMG` or `--builtin`, else it exits 2; an unknown name exits 2 and lists both names. | `IMG` or `--builtin surf\|surf-wordmark`, `--alpha` (no effect with `--builtin`), `-o`/`--output PNG` (also write the logo as the meter would show it) |
| `logo read` | Shows what the meter's logo area holds: empty, a logo (its size and mode) or unrecognised data. Authenticates, then sends only memory reads; never writes. With `--dump ADDR LEN` it instead hex-dumps `LEN` bytes from `ADDR` (hex `0x…` or decimal) as `ADDRESS: bytes…` lines, 16 per line; `ADDR` and `ADDR + LEN` must lie inside the logo window 0x98300000–0x9831FFFF, and anything outside it exits 2 before anything is sent. The dump reads at most 256 bytes per read, at least 50 ms apart. Bulk pipe (or `sim`) only. | `-o`/`--output PNG` (read the whole logo and save it as a PNG), `--dump ADDR LEN` (raw hex dump of the logo window) |
| `logo write` | Uploads an image as the meter's startup logo, KM003C only. Without `--i-understand` it exits 2 and opens no meter. It encodes the image as `logo preview` does, authenticates, reads the settings and the model (a meter that is not a KM003C is refused with exit 5 and nothing is written), prints the startup duration now and what the upload does to it (`Startup: now off; the upload sets it to 3 s`, also with `--yes`), then, unless `--yes`, asks you to type `write`; anything else exits 2 and writes nothing. It then writes the logo area at 0x300000 in 256-byte chunks, sets the startup duration to 3 s (SET_DATA 0x1C) and reads the whole logo back to compare it. Progress (`chunk k/n`, then `read-back k/n`) goes to stderr, refreshed in place on a terminal and one line per update otherwise. It ends with `written and verified`, then reads the settings once more and prints the startup duration they hold (`Startup: 3 s`). The meter leaves its settings unsaved after the logo write: stderr then gives the steps for a save in the meter's menu (Settings, startup logo duration, pick a value, save; don't unplug the meter first) and the tool waits up to `--menu-save-timeout` seconds (default 300, 0 for no wait), checking with a read-only settings read every 2 s. Once you save it prints the startup duration and exits 0; a timeout or Ctrl-C during the wait exits 6 with the steps, and calibration bytes that changed exit 5. See [Exit codes](#exit-codes). A chunk the meter refuses or does not answer stops the write at once, exits 5 naming the chunk, and nothing is retried; a read-back that differs exits 5 naming the offset. Ctrl-C during the chunks does not stop the write: a note says the write finishes first, then powerz exits. A settings block already unsaved before the write is refused with exit 6 and nothing is written. `--builtin surf` or `--builtin surf-wordmark` writes a built-in logo in place of `IMG`, with the same guards, the same rules as `logo preview` for the name, and always transparent. See [Startup logo](#startup-logo). Bulk pipe (or `sim`) only. | `IMG` or `--builtin surf\|surf-wordmark`, `--alpha`, `--i-understand`, `--yes`, `--menu-save-timeout SECS` |
| `logo remove` | Removes the meter's startup logo, KM003C only, with the same rules as `logo write` (`--i-understand`, the model check, `remove` typed unless `--yes`). Before the prompt it prints the startup duration now and that the remove turns the startup screen off (`Startup: now 3 s; the remove turns the startup screen off`). It clears the first 16 bytes of the logo area, sets the startup duration to off (SET_DATA 0x1C), reads those bytes back and ends with `removed and verified`, then the startup duration from a fresh settings read. The same menu-save steps and wait as `logo write` follow (pick Disable in the menu to keep the startup screen off), with the same exit codes 0, 5 and 6. A failed step exits 5 naming it. Bulk pipe (or `sim`) only. | `--i-understand`, `--yes`, `--menu-save-timeout SECS` |

## Global options

| option | meaning |
|---|---|
| `--device SERIAL` | The meter to use. Required when several are attached. |
| `--transport bulk\|cdc\|hid\|sim` | The USB pipe. `bulk` (default) supports every measuring command. `cdc` and `hid` support only `read` and `watch` (and `pd decode`, which needs no meter). `sim` is the demo device. `trigger`, `detect`, `console` and `pd send` always talk to the meter's virtual serial port, with `bulk` or `cdc`; `hid` refuses them with exit 2. With `sim` they talk to a simulated meter and charger instead. `watch --source cdc` and `stream --source cdc` also open the serial port with any pipe but `hid`. For `detect`, the pipe also takes the one ADC snapshot behind the D+/D− hint. |
| `--scenario NAME` | What the demo device plays: `idle` (default), `load-5v-1a`, `pd-9v-2a`, `noisy-negative`. |
| `--trace` | Logs every frame to stderr as hex, one line each: a marker (`>` sent, `<` received, `x` refused by the safety guard before sending), the frame's length in bytes in brackets, then the bytes, for example `< [256] 63 eb …`. The length comes first so it survives cutting a line after its first bytes. A frame of up to 512 bytes is printed whole. A longer frame is shortened: the line keeps the marker and the full length, shows the first 64 bytes, then ends with `… (+M bytes)`, where M is the number of bytes left out. Covers the raw writes of `firmware jump` and `firmware flash` (the jumps, the descriptor and the payload blocks). |

## Protocol triggering

`powerz trigger <PROTOCOL> <ACTION>` opens the PDM text session on the
meter's virtual serial port, enters the protocol, does the action, and ends
the session. Read [Safety](#safety) first.

| command | what it does | options |
|---|---|---|
| `trigger pd list` | Enters PD and lists the charger's offers (SPR and EPR), decoded: position, type, voltage or range, maximum current or power, and whether EPR mode is on. | `--json` (`epr` and `offers`) |
| `trigger pd request POS` | Requests the offer at object position `POS` (see `trigger pd list`; EPR is 8 and up), holds it, then returns to 5 V. A PPS or AVS offer needs `--voltage-mv` and `--current-ma`. The request is checked against the offer before it is sent. Prints the command and the requested and delivered voltage and current. | `--voltage-mv MV`, `--current-ma MA` (required with `--voltage-mv`; for a fixed offer the default is its maximum), `--allow-high-voltage`, `--hold SECS`, `--json` |
| `trigger pd reset` | Sends a Hard Reset: the charger returns to 5 V and offers again. Lists the new offers and VBUS. | `--json` (adds `vbus_mv`, `vbus_ma`) |
| `trigger pd settings` | Shows the meter's PD settings, or changes them. A flag left out keeps the current value. Reserved e-marker codes are shown but never set. | `--type {auto,spr,epr,proprietary-pps}`, `--em {off,20v-5a,50v-240w-epr,la135}`, `--sink {pps-3a,pps-5a}`, `--json` (`type`, `em`, `sink`) |
| `trigger qc request VOLTS` | Quick Charge 2.0: 5, 9, 12 or 20 V. | `--allow-high-voltage`, `--hold SECS`, `--json` |
| `trigger qc3 request --voltage-mv MV` | Quick Charge 3.0: 3600 to 20000 mV in 200 mV steps. | `--allow-high-voltage`, `--hold SECS`, `--json` |
| `trigger qc3 inc N` / `trigger qc3 dec N` | Steps the QC 3.0 voltage up or down by `N` steps of 200 mV. Each run enters QC afresh, so steps count from the entry voltage. `inc` always needs `--allow-high-voltage`. | `--allow-high-voltage`, `--hold SECS`, `--json` |
| `trigger fcp request VOLTS`, `trigger afc request VOLTS`, `trigger sfcp request VOLTS` | Huawei FCP, Samsung AFC, Spreadtrum SFCP: 5, 9 or 12 V. | `--allow-high-voltage`, `--hold SECS`, `--json` |
| `trigger scp list`, `trigger vfcp list`, `trigger tfcp list` | Huawei SCP, vivo VFCP, Transsion TFCP: enters the protocol and shows the decoded limits of its capability block (voltage, current, maximum power). | `--json` (`protocol`, `limits`) |
| `trigger scp request`, `trigger vfcp request`, `trigger tfcp request` | Requests a voltage and current inside the limits, holds it, then returns to 5 V. | `--voltage-mv MV`, `--current-ma MA` (both required), `--allow-high-voltage`, `--hold SECS`, `--json` |
| `trigger ufcs list` | Enters UFCS and shows its output capabilities, numbered from 1. | `--json` |
| `trigger ufcs request N` | Requests a voltage and current inside capability `N`, holds it, then returns to 5 V. | `--voltage-mv MV`, `--current-ma MA` (both required), `--allow-high-voltage`, `--hold SECS`, `--json` |
| `trigger ufcs cmd N` | Sends UFCS control message `N` (its number in the UFCS spec), then returns to 5 V. | `--allow-high-voltage`, `--hold SECS`, `--json` |

`--hold SECS` is how long the voltage is held before the return to 5 V.
Without it, the voltage is held until Ctrl-C. When the charger does not
answer a protocol, the command says the charger does not support it and
exits 5; the meter stays at 5 V.

## Detection

`powerz detect` runs `entry bc` (BC1.2) and `entry apple`, prints a D+/D−
hint, and with `--list` (or `--list-plus`) also runs the meter's automatic
protocol list.

- `--list` runs `entry list`. Each protocol line is printed as it arrives,
  with its result and VBUS/IBUS.
- `--list-plus` runs `entry list+` instead. It adds VOOC and MTK PE and needs
  a dummy load.
- `--stall-secs N`: when the list is silent for `N` seconds (45 by default),
  it ends with `reset` and the result is marked incomplete.
- The hint maps the measured D+ and D− voltages to likely charging modes
  (for example Apple 2.4 A, Samsung 2 A, DCP). It is labelled as a hint, not
  a measurement.
- When BC1.2 or Apple and the list disagree, a `disagree` line names which
  check said what.
- `--json` prints one object instead of labelled lines.

Detection commands are rated 5 V or less and never need
`--allow-high-voltage`. The automatic list lets the meter probe protocols,
which can briefly raise VBUS above 5 V on some chargers, so `detect --list`
prints a note to keep the output empty.

## Custom PD messages

`powerz pd send [HEX]` sends one PD message through the meter's PDM session
(not the bulk pipe that `pd` captures on).

- `HEX` is the PD header, little-endian, then the data objects, little-endian.
  No SOP byte.
- `--sop` picks the target: `sop` (the charger, default), `sop1` (SOP', the
  near cable plug) or `sop2` (SOP'', the far plug).
- `--preset discover-identity-cable` sends a Discover Identity request to the
  cable (SOP') instead of `HEX`. When the cable answers, its e-marker details
  are decoded: VID, PID, passive or active, maximum voltage and current, and
  EPR capability. The cable answers only the VCONN source, so it may stay
  silent behind some chargers.
- A message that could have raised VBUS is followed by a return to 5 V.
- GoodCRC (`pd cmd=1`) is always refused: the meter's PD stack sends it
  itself.

## Console

`powerz console` reads command lines from stdin, sends each one through the
PDM session, and prints the transcript:

```
00:00:00.100 > pdm parm
00:00:00.100 < type=0,em=2,sink=0
```

Times are UTC clock times. `>` is sent, `<` is received, and a binary
capability block in a reply is printed parsed into words. A refused line is
reported on stderr (`refused: ...`) and the console goes on with the next
line. When stdin ends, or on Ctrl-C, the console returns to 5 V if a line
could have raised VBUS, then sends `pdm close`.

## Safety

Every command that `trigger`, `detect`, `console` and `pd send` send is
classified before it is written:

| risk class | what it covers |
|---|---|
| read-only | Reads only: the settings, the PD offers, the UFCS capabilities. |
| 5 V or less | Session control, protocol entry, detection, Hard Reset, and requests that provably stay at or below 5 V. |
| above 5 V | Anything that may raise VBUS above 5 V. This includes every command the classifier cannot prove safe: unknown or raw text, a request for a position with no known offer, `qc3 inc`, UFCS control messages, PD role swaps, and any PD data message other than a Request (a Request is rated by the voltage it asks for). So the cable Discover Identity preset needs the flag too. |

- **`--allow-high-voltage`.** A command rated above 5 V is refused with exit
  code 2 unless this flag is given. Nothing is written to the meter before
  the check. Example: `` `pd req=4` can raise VBUS above 5 V; pass
  --allow-high-voltage to send it ``.
- **Keep the output empty.** Run triggering with nothing on the meter's
  output, or only a device rated for the voltage you ask for.
- **Always back to 5 V, always `pdm close`.** A request holds its voltage,
  then returns to 5 V: PD sends `pd req=1` (a Hard Reset if that fails), the
  other protocols send `reset`. Then the session ends with `pdm close`. This
  also happens on error and on Ctrl-C: Ctrl-C only sets a stop flag, so it
  never kills the process between a request and the return to 5 V. If the
  return to 5 V fails, the CLI warns that VBUS may still be above 5 V and
  tells you to unplug the charger from the meter.
- **GoodCRC is refused** in `pd send` and `console`, whatever the flags.
- **Out of step.** If the meter answers a command with a reply that belongs
  to another command, its replies lag behind the commands. The session
  refuses every later command and the CLI exits 5 with a message that says
  to power-cycle the meter (unplug it and plug it back in). After an
  incomplete automatic list, `detect` checks with a read-only command that
  the meter is still in step before it sends anything else.

## Firmware flashing

`powerz firmware flash FILE --i-understand` is the only command that writes
to the meter's flash. `powerz firmware jump --to bootloader|application
--i-understand` writes nothing to flash, but it is the only other command
that sends a write-capable frame: one JUMP_DFU (after a level-1 authentication) or one JUMP_APROM.

- **`--i-understand`.** Without it the command exits 2, explains the risk
  and opens no meter.
- **The file is checked first.** It must parse as a firmware container
  (header fields and sizes) before any meter is chosen or opened, and its
  model must match the meter's.
- **No write below 0x4000.** open-powerz never sends a write below 0x4000,
  where the bootloader lives: only the application area (from 0x4000) can be
  named, and every other command is refused before it is sent. On bootloader
  2.1 that the bootloader keeps that layout is expected but not verified.
- **No automatic retry.** If a step fails once the meter is in its
  bootloader, nothing more is sent and the meter stays there. Keep it
  plugged in and run the command again; if the meter does not reach its
  bootloader on its own, hold the Back button while plugging it in.
- **`--experimental-old-bootloader`.** Lets the flash run on a meter in the
  old 2.1 bootloader, whether it was already there or the switch from the
  application put it there; that bootloader numbers its own replies. This
  path is experimental. It was tested on one real meter with bootloader 2.1,
  started from the bootloader. A start from the application and a retry
  after a failed run are not yet verified on a real meter. open-powerz never
  sends a write below 0x4000; that bootloader 2.1 keeps that layout is
  expected but not verified, and a retry after a failed run is expected but
  not verified.
  To retry, hold Back while plugging the meter in and run the same command
  again.
  Without the flag such a meter is refused with nothing sent. See the
  firmware how-to's [old-bootloader section](../how-to/update-firmware.md#old-bootloader).
- **Ctrl-C** stops the flash at its next safe point: before the switch to
  the bootloader, during the wait for the bootloader, before the descriptor,
  or between two payload writes. Once the image is written, the wait for
  the meter to return runs on.
  The command then exits 5 saying the flash was interrupted, with the same
  recovery text as a failure; once the meter is in its bootloader nothing
  more is sent and it stays there until you flash again.
- **Finding the meter again.** After the switch the meter is looked up
  afresh by its USB serial, which stays the same in application and
  bootloader mode: the `--device` serial, else the serial of the meter the
  flash first opened. Another meter is never picked, even when it is the
  only one attached; the command keeps waiting for yours. Without
  `--device`, several meters attached at the start stop the command with
  their serials; unplug the others.
- **Replug only when asked.** After each jump the meter normally restarts
  by itself. If it does not, the command asks you to unplug it and plug it
  back in (no buttons), and waits up to 120 s. Do not unplug it at any other
  time while the flash runs.
- **`firmware jump`** needs `--i-understand` as well (exit 2, nothing sent
  without it) and runs on the bulk pipe only. It sends exactly one jump
  frame through the flash guard, only from the opposite mode; from
  application mode that frame follows CONNECT, the UID read and a level-1
  authentication, and nothing is jumped if the authentication fails.
  Ctrl-C before the jump frame is sent sends nothing and exits as
  interrupted; once the frame is written the jump cannot be undone, and
  Ctrl-C only ends the wait for the meter, within a second. The
  `Was in:` line, the meter's reply and the replug prompt are printed as
  soon as the jump frame is written, before the wait; the `Was in:` line
  shows even when that write fails. In its bootloader the meter
  takes no measurements: run `firmware jump --to application
  --i-understand`, or unplug the meter and plug it back in.

## Startup logo

`powerz logo write IMG --i-understand` and `powerz logo remove
--i-understand` rewrite the KM003C's logo flash; `logo preview` and
`logo read` never write.

- **KM003C only.** The model is read before anything is written; any other
  model (a KM002C, for example) is refused with exit 5 and nothing is sent.
- **Two confirmations.** Without `--i-understand` the command exits 2 and
  opens no meter. Then you type `write` (or `remove`) at the prompt; `--yes`
  skips only that prompt.
- **Check it first.** `powerz logo preview IMG -o out.png` shows the size,
  mode and chunk count and saves what the meter will show, without a meter.
- **No automatic retry.** A chunk that fails stops the write and names the
  chunk (exit 5). Run the command again, or `logo remove` to clear the area.
- **Built-in logos.** `--builtin surf` (the open-powerz mascot) or
  `--builtin surf-wordmark` (the mascot with the "open-powerz" lettering)
  takes the place of `IMG` in `logo preview` and `logo write`. Both are
  200×200 and always use the transparent mode, so `--alpha` changes
  nothing. A write keeps every guard above.
- **Ctrl-C** never stops a write halfway: a half-written logo is worse than
  a finished one, so the write and its read-back finish first.
- **The startup duration changes.** Before the prompt both commands print
  the startup duration now and what the write sets it to: an upload sets
  3 s, a remove turns the startup screen off.
- **Save in the meter's menu.** The meter changes its startup duration but
  leaves its settings unsaved, and until they are saved `powerz settings`,
  `settings set`, `logo write` and `logo remove` refuse with exit 6. After
  the write the tool prints the steps (on the meter: Settings, startup logo
  duration, pick a value, save; don't unplug the meter first) and waits up
  to `--menu-save-timeout` seconds (default 300; 0 does not wait), with a
  read-only check every 2 s. After the save it prints the startup duration
  and exits 0. A timeout or Ctrl-C exits 6; do the save later and run
  `powerz settings` to check. The save keeps the calibration values; if
  they changed, the tool exits 5.
- **Look at the raw bytes.** `powerz logo read --dump 0x98300000 64` prints
  the first 64 bytes of the logo area (the meter maps flash 0x300000 there)
  without writing anything. Only the logo window 0x98300000–0x9831FFFF can
  be dumped; reads are at most 256 bytes and at least 50 ms apart.

## Output formats

- Human views print 3 decimals, temperature 1 decimal (`30.5 °C`).
- JSON numbers are SI units, written as plain decimals, never in exponent form.
- CSV header: `ElapsedTime,Unix,VBUS,IBUS,DP,DM,CC1,CC2,TEMP,CHARGE,ENERGY,PWR`.
  ElapsedTime is `h:mm:ss.mmm` and Unix is seconds with 3 decimals, both from
  the first sample. Numeric columns have at most 8 significant digits as plain
  decimals. TEMP is the meter's latest valid temperature, read from a side ADC
  snapshot: empty until the first valid reading and once that reading is more
  than 2 s old, and always empty with `--source cdc`. CHARGE (Ah) and
  ENERGY (Wh) are integrated from signed current; PWR = VBUS × IBUS.
  `records get` files use the same header: ElapsedTime is sample index ×
  the record's interval, Unix is empty (the record's start time is not
  known), DP, DM, CC1, CC2 and TEMP are empty, and CHARGE and ENERGY are the
  meter's own running totals from each sample. VBUS, IBUS, CHARGE, ENERGY
  and PWR keep their sign: they are raw measurements, like the live
  recorder's, so IBUS, CHARGE and ENERGY are negative for one current
  direction (the list shows charge and energy as magnitudes).
- `pd --json` and `pd decode --json` lines: `kind` (`message`, `big_message`
  or `event`), `elapsed_ms`, `from_meter`; messages add `sop`, `header` (as a
  number), `body` (hex), and the decoded `name` (for example
  `Source_Capabilities`) and one-line `summary`; events add `event` (for example `attach`), `cc` for
  attach and detach, and `detail` for receive errors and monitor types.
- `pd --save` files: the [pdcap format](pdcap.md), JSON Lines with a header
  line and one line per status sample or record. The serial number is never
  written.

## Hide serial numbers

- `powerz list --hide-serial` prints `***` for each meter's serial.
- `powerz info --hide-serial` prints `***` for the serial and the UID.

Both work in text and with `--json`. Other output does not change. With several
meters attached and no `--device`, `info --hide-serial` stops with the number of
meters instead of their serials. `--trace` prints raw frames, serial and UID
included, so leave it off for anything you will share.

Errors and messages never name the serial port, with the flag or without it,
because on macOS that name contains the meter's serial. They say "the meter's
serial port" instead.

## Exit codes

| code | meaning |
|---|---|
| 0 | success |
| 2 | usage error, including an ambiguous device choice, `firmware flash`, `firmware jump`, `records delete` or `settings set` without `--i-understand`, a record delete whose typed confirmation does not match, a settings value out of range, a firmware or logo file that fails inspection, a `pd decode` file that cannot be read or is damaged, a request the charger does not offer or allow, and a command above 5 V without `--allow-high-voltage` |
| 3 | no matching device (or no POWER-Z serial port) |
| 4 | permission denied (on Linux the message names the udev rule) |
| 5 | device or protocol error, including a failed firmware flash, a protocol the charger does not support, a failed request, a meter out of step, a failed return to 5 V, a failed record backup, and a record list or settings block that does not read back as written |
| 6 | the meter's settings block needs a save in the meter's menu: its CRC check fails, as it does after a logo write or remove until that save (`settings`, `settings set`, `logo write`, `logo remove`; the message gives the steps) |

## Test knobs (demo device)

These environment variables are for tests only. They work only with
`--transport sim`; any other value than the ones listed is a usage error.

| variable | effect |
|---|---|
| `POWERZ_SIM_CLOCK=fake` | Deterministic simulated time. |
| `POWERZ_SIM_FAULT` | Injects faults, for example `timeout@2,disconnect@3,wrong-id@4,permission`; `reject-record-reads` (record downloads fail, so a delete's backup fails), `ignore-table-write` (the record-list write is ignored) and `ignore-settings-write` (the settings write is ignored) test the write paths. |
| `POWERZ_SIM_CTRL_C_AFTER=N` | Acts as if Ctrl-C was pressed after `N` polls (`firmware flash`: after `N` payload writes; `firmware jump`: only `0` applies, a Ctrl-C before the jump). |
| `POWERZ_SIM_MODEL` | The model the simulated meter reports (default `KM003C`), for example `KM002C` to test the `logo` model check. |
| `POWERZ_SIM_LOGO_FILE=PATH` | The file's bytes sit in the simulated logo area at 0x300000 when the meter starts; read by `logo`. |
| `POWERZ_SIM_STARTUP_LOGO` | The simulated startup-screen duration: `off` (default), `1`, `3` or `5`. |
| `POWERZ_SIM_MENU_SAVE=<off\|1\|3\|5>@<ms>` | `<ms>` milliseconds after a logo write leaves the simulated settings unsaved, the simulated meter's user saves that startup duration in its menu. Unset, nobody saves. |
| `POWERZ_SIM_LOGO_FAULT` | One logo-write fault: `reject@K` or `no-reply@K` (chunk `K`, counted from 0, is refused or not answered) or `unplug@K` (the meter is unplugged after answering chunk `K`). |
| `POWERZ_SIM_CTRL_C_AFTER_CHUNKS=N` | `logo write` acts as if Ctrl-C was pressed after `N` chunks. |
| `POWERZ_SIM_CHARGER` | The simulated charger behind `trigger`, `detect`, `console` and `pd send`: `epr-140w` (default), `pps-65w` or `multi-protocol`. |
| `POWERZ_SIM_CABLE=epr-240w` | Puts an e-marked 240 W EPR cable on the simulated meter, so `pd send --preset discover-identity-cable` gets an answer. Unset, there is no cable. |
| `POWERZ_SIM_ENTRY_BC=fail` | `entry bc` answers `fail`. |
| `POWERZ_SIM_PDM_LAG=after-list` | The simulated meter answers one reply late after the `reset` that ends a stalled list, to test the out-of-step error. |
| `POWERZ_SIM_HEAD=N` | The simulated meter's HEAD reply carries old-firmware field `N` (0 means current; anything else is shown as an unrecognised reply). |
| `POWERZ_SIM_APP_VERSION=V` | The simulated application info block reports version `V` (default `2.0.6`). |
| `POWERZ_SIM_MODE` | `application` (default), `bootloader` or `legacy-bootloader` (the old 2.1-style bootloader, silent: it answers neither CONNECT nor HEAD) or `legacy-bootloader-own-ids` (the old bootloader as the field meter behaves: it answers with its own reply ids, the first CONNECT late, and the pipe recovery fails); `POWERZ_SIM_JUMP_TO_OLD_BOOT=1` makes JUMP_DFU from the application land in that own-ids old bootloader (`firmware flash` only); read only by `firmware probe`, `firmware flash` and `firmware jump`. |
| `POWERZ_SIM_PROBE_ANSWER` | `no-drain-no-clear-halt`, `in-before-out` or `all-in-endpoints`: that one `firmware probe` variant gets ACCEPT and a HEAD reply; every other variant times out. It does not change the standard CONNECT: the silence that makes the probe run the variants comes from `POWERZ_SIM_MODE=legacy-bootloader`. Unset, no variant answers. |
| `POWERZ_SIM_REPLUG_AFTER=N` | The simulated meter takes a jump at its next power-up instead of live, and is unplugged and plugged back in after `N` looks at it; read only by `firmware flash` and `firmware jump`. |
| `POWERZ_SIM_FLASH_FAULT` | The simulated bootloader injects one flash fault; read only by `firmware flash` and `firmware jump`: `jump-dfu-ignored`, `jump-dfu-write-fails`, `jump-dfu-disconnects`, `connect-no-accept`, `head-wrong-type`, `descriptor-answered`, `early-accept-during-erase`, `no-accept-after-erase`, `missing-sync@N` or `write-fails@N` (payload write `N`, 1-based), `no-finished`, `wrong-verify-reply`, `jump-aprom-ignored`, `jump-aprom-disconnects`, `info-read-fails-after-return`, `image-not-taken`. |
