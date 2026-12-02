# POWER-Z KM003C / KM002C protocol reference

A clean-room description of the binary protocol the KM003C / KM002C speaks
over USB, written from our own research notes and the public vendor API
description. No vendor code, vendor text, key bytes or device identifiers are
reproduced here. The AES keys the protocol needs live in the library module
`crypto::keys` (`crates/powerz-protocol/src/crypto/keys.rs`), not in this
document.

All multi-byte values are little-endian unless stated otherwise. Bit fields
are counted from the least significant bit of a u32.

## Legend

Every fact carries one or more confidence tags:

| tag | meaning |
|---|---|
| `[device]` | observed on our own KM003C in on-device session 1 (2026-10-20, application firmware 2.0.6); raw frames are kept in the research workspace |
| `[static]` | read from the shipped vendor PC software (V2.5.2) by static analysis with high confidence, or worked out by hand from vendor sample bytes |
| `[doc]` | stated in a public vendor document (USB API description, serial trigger instructions, ADCNEW note, user manual, changelog) |
| `[inferred]` | plausible but not proven: a reasoned guess, or a fact reported by third-party projects (tagged `[inferred] (prior art)`) from their own hardware, mostly firmware 1.9.9 |

Where the device contradicted an earlier static or documentary reading, the
device result wins; such rows say "device overrides" and give the old reading.
KM002C facts stay `[inferred]` until a KM002C is tested.

## USB identity and interfaces

| item | value | tag |
|---|---|---|
| vendor ID | 0x5FC9 for every POWER-Z meter | [doc] [static] [device] |
| product ID, KM003C | 0x0063 | [device] (firmware 2.0.6) |
| product ID, KM002C | 0x0061 | [inferred] (prior art) |
| PID matching | the vendor app accepts any PID 0x00xx and never branches on it; the model comes from the device-info block | [static] |
| device class | 0xEF / 0x02 / 0x01 (composite with an interface association), USB 2.10, full speed, EP0 32 bytes | [device] (firmware 2.0.6) |
| string 4 (iProduct) | `POWER-Z KM003C` | [device] (firmware 2.0.6) |
| string 2 | `APP` in application mode (the interface string of IF0 and IF1, not the product string); see Device mode below for how the vendor app and this library read it | [static] [device] (firmware 2.0.6) |
| string 3 (iSerial) | the device serial number (not reproduced here) | [device] |
| WinUSB binding | MS OS 2.0 descriptor set (vendor request code 0x20) gives interface 0 the `WINUSB` compatible ID | [device] (firmware 2.0.6) |

Interfaces on the KM003C (firmware 2.0.6). Endpoints are all 64 bytes unless
noted.

| IF | class | endpoints | use | tag |
|---|---|---|---|---|
| 0 | 0xFF vendor | bulk OUT 0x01, bulk IN 0x81 | main binary protocol; everything tested works here | [device] (firmware 2.0.6) [static] |
| 1 | 0x02 CDC comm | interrupt IN 0x83, 8 bytes, interval 10 | CDC notifications only | [device] (firmware 2.0.6) |
| 2 | 0x0A CDC data | bulk OUT 0x02, bulk IN 0x82 | virtual serial port: text trigger commands, binary GET_DATA and the ADCNEW stream | [device] (firmware 2.0.6) [doc] |
| 3 | 0x03 HID | interrupt IN 0x85, OUT 0x05, interval 1 | vendor usage page 0xFF00, one 64-byte input and one 64-byte output report, no report IDs; see HID limits | [device] (firmware 2.0.6) |

- Interface numbers differ between reports (the KM002C is said to put HID at
  IF1 and CDC at IF2/IF3), so pick interfaces by class, never by number.
  [inferred] (prior art) [device]
- The vendor API description says the same binary commands work over bulk,
  CDC and HID (roughly 200 KB/s, 200 KB/s and 60 KB/s). [doc] On the device
  that is only partly true; see HID limits and CDC. [device]
- macOS: libusb can claim IF0 without detaching a driver; HID is held by the
  OS HID stack and is reachable only through hidapi. [device] Linux: the
  mainline `powerz` hwmon driver binds IF0 and must be detached first.
  [inferred] (prior art)
- The vendor app keeps one request in flight, takes the next IN transfer as
  the reply, and sends a zero-length packet after any OUT write whose length
  is a non-zero multiple of 64. [static]

### Device mode

The vendor app (V2.5.2) looks at USB string descriptor 2 and nothing else to
decide the mode: the string `APP` means the application is running, and
anything else is taken as a bootloader for the jump and flash steps. Its
device card shows "DFU" only when that string contains `BOOT`. [static]

| bootloader | descriptor in bootloader mode | probe | tag |
|---|---|---|---|
| 2.5 | IF0 vendor 0xFF / subclass 0x00 with string `BOOT`, IF1 CDC 0x02 / 0x02 with string `BOOT`, IF2 CDC data 0x0A; no HID | CONNECT accepted, HEAD field 0 | [device] |
| 2.1 (field report: KM003C, application 1.9.5) | VID 0x5FC9, PID 0x0063, bcdDevice 1.00, a single interface: class 0xFF, subclass 0xFF, protocol 0x00, interface string `POWER-Z KM003C` (string 4, the same text as iProduct), while string 2 is `BOOT\0` as on 2.5; no CDC and no HID interface | CONNECT and HEAD from our probe were answered, with reply ids that did not match the request ids (see below) | [device] |

The vendor WinUSB driver INF matches both the composite interface
`USB\VID_5FC9&PID_0063&MI_00` and the plain `USB\VID_5FC9&PID_0063`, so it
also binds the whole non-composite 0x0063 device, which is how a
single-interface 2.1 bootloader enumerates. [static]

Our rule (open-powerz) reads the interface string of the vendor-class (0xFF)
interface from the OS device list and never opens the device: `APP` is the
application; a string naming boot or dfu, in any case, is the bootloader
(2.5); any other string on a device with no HID interface is the old
bootloader, reported as `legacy_bootloader`; from v0.14.0 it can be flashed
only behind `--experimental-old-bootloader` (experimental; tested on one
real meter with bootloader 2.1, started from the bootloader), and the jump
still refuses it; no string at all is unknown. [inferred] (2.1 from one field
report) [device] (2.5)

Bootloader 2.1 numbers its replies with its own counter instead of echoing
the request id: in one field trace, requests with ids 1 to 8 got replies with
ids 0, 0, 1, 2, 3, 4, 5, while each reply's type still fit its request. That
it keeps a counter of its own, rather than lagging by a fixed amount, is
[inferred] from that single trace; the ids themselves are [device].

Bootloader 2.1 accepted a whole image written from 0x4000 on one meter
(KM003C, application 1.9.5 to 2.0.7, started from the bootloader). HEAD got
field 0, the descriptor got an ACCEPT, the payload went out in 4080-byte
blocks, and FINISHED came after the last one. JUMP_APROM got no reply: the
meter dropped off the bus and came back in application mode by itself, and
the info read gave 2.0.7. [device] (seen on one meter)

The reply ids of that run fit a counter that steps on every message the
bootloader receives: HEAD got id 0, the erase ACCEPT id 1, the SYNC after
the last of the 112 payload blocks id 0x71, and FINISHED id 0x72. This
reading is [inferred] from one trace, which does not show the payload
blocks themselves. The first CONNECT of that run got id 1, before HEAD got
id 0. That does not fit the counter; whether the id echoes something or
comes from the counter is unknown. Whether the ACCEPT means the erase is done, or the meter
buffers writes while it erases, is [inferred] as well.

Bootloader 2.1 answered the first CONNECT late in one field trace: its
ACCEPT (id 0) was read only after HEAD was written, after the 500 ms wait
had run out, where it was taken for the reply to HEAD. [inferred] from that
trace, which shows the order of the reads and writes but not when the reply
was sent.

In the flash run on one meter the first CONNECT was answered at once, so
neither the longer first wait nor the retry was needed. [device] (one meter)

On bootloader 2.1 the pipe recovery after a failed step (clear the halt,
drain) failed, so no CONNECT retry was sent. [inferred] from one field trace:
the trace does not log the recovery itself; what it shows is that no second
CONNECT follows the timed-out first one. The flash run did not need the
recovery. Still not verified on 2.1: a retry after a failed run, the slow
first CONNECT path, and a start from the application.

The vendor app matches no reply id: its transact sends one request and takes
the next IN buffer as the reply, with no retry and no check of the id.
[static]

## Header bit layouts

Every packet starts with a 4-byte little-endian header. The same 32 bits are
read in one of three views.

### Main control view

Used by requests and by control replies: `type` in bits 0..6, `extend` in
bit 7, transaction `id` in bits 8..15, bit 16, and the attribute `att` in
bits 17..31. [static] [doc]

| bits | field | meaning | tag |
|---|---|---|---|
| 0..6 | type | message type, below 0x40 for control messages | [doc] [static] |
| 7 | extend | always 0 in requests | [static] |
| 8..15 | id | transaction id; the vendor app pre-increments one global u8 per frame | [static] |
| 16 | enc | 0 in every control request | [static] |
| 17..31 | att | attribute or argument; `att = 1` therefore shows up as byte 2 = 0x02 | [doc] [static] |

Worked example: `0C 00 02 00` is GET_DATA, id 0, att 1 (the ADC snapshot).
[doc] [static]

### Main data view

Used by data replies such as PUT_DATA: `type` in bits 0..6, `extend` in
bit 7, `id` in bits 8..15, bit 16 marks an encrypted payload, and `obj` in
bits 22..31. [static] [doc]

| bits | field | meaning | tag |
|---|---|---|---|
| 0..6 | type | 0x40 and up | [doc] [static] |
| 7 | extend | set on the memory-read confirmation (`C4 ..`), clear everywhere else seen | [device] (firmware 2.0.6) |
| 8..15 | id | echoed from the request in every reply except the 0x4C auth reply, which always has id 0; any request id is accepted, including 0 and repeats | [device] (firmware 2.0.6) |
| 16 | encode | 1 = payload is AES-128-ECB encrypted; 0 on PUT_DATA, 1 on the memory-read confirmation and the auth reply | [doc] [static] [device] |
| 17..18 | permi | the session auth level (0, 1 or 2); documented without a meaning, device overrides | [device] (firmware 2.0.6) |
| 19..21 | reserved | always 0 seen | [doc] [device] |
| 22..31 | obj | the docs give it as the payload size counted in 32-bit words; on PUT_DATA it only roughly tracks the length, so never frame by it | [doc] [static] [device] |

- Device overrides the docs on `obj`: for PUT_DATA it behaves like
  `floor((total_len - 12) / 4)` in 10-bit two's complement, with at least one
  unexplained exception; on 0x44 and 0x4C replies it is the payload length in
  words. Parse plain replies by walking the section headers. [device]
  (firmware 2.0.6)
- [device] On firmware 2.0.6 every reply header after authentication carries
  the auth level in bits 17..18: the ADC reply header reads `41 id 80 02` at
  level 0, `41 id 82 02` at level 1 and `41 id 84 02` at level 2.

### Extended section header

Each block inside a data payload starts with its own 4-byte header: `att` in
bits 0..14, `next` in bit 15, `chunk` in bits 16..21 and `size` (payload
bytes) in bits 22..31. [static] [doc]

| bits | field | meaning | tag |
|---|---|---|---|
| 0..14 | att | the attribute of this section: one bit of the GET_DATA mask | [doc] [static] |
| 15 | next | 1 = another section follows | [doc] [static] [device] |
| 16..21 | chunk | record count for ADC_QUEUE (so at most 63 records per reply) | [static] [device] |
| 22..31 | size | section length in bytes; for ADC_QUEUE the record size | [doc] [static] [device] |

- Section length = `chunk * size` for ADC_QUEUE, `size` otherwise. Always
  skip that many bytes, including for unknown attributes. [static]
- Sections arrive in ascending attribute-bit order; an attribute that is
  gated or has nothing to report is simply left out. [device]
  (firmware 2.0.6)
- Exception: PD_STATUS declares size 0 but trailing bytes follow; treat it as
  "rest of the frame" (see GET_DATA attributes). [device] (firmware 2.0.6)

## Message catalogue

Control types (main header type below 0x40):

| type | name | argument (att) | reply | tag |
|---|---|---|---|---|
| 0x01 | SYNC | none | used as a per-chunk acknowledgement during firmware download; on CDC this byte starts ADCNEW instead | [doc] [static] [device] |
| 0x02 | CONNECT | 0 | ACCEPT over bulk; required before memory read (and so before auth) on bulk; no reply over HID; on CDC it starts an ADCNEW stream | [doc] [static] [device] (firmware 2.0.6) |
| 0x03 | DISCONNECT | none | can arrive instead of PUT_DATA; a stale one often waits on EP 0x81 at open, so drain IN first | [doc] [static] [device] |
| 0x04 | RESET | none | not used by the vendor app; never sent by us | [doc] [inferred] |
| 0x05 | ACCEPT | reply only | | [doc] [static] [device] |
| 0x06 | REJECT | reply only | | [doc] [static] [device] |
| 0x07 | FINISHED | reply only | acknowledges flash-write chunks; also the KM003C's answer to the record-table write (SET_DATA 0x28) and to a settings write (0x0A), with the request's id | [doc] [static]; record table and settings write [device] (2026-10-29) |
| 0x08 | JUMP_APROM | 0 | none; leaves DFU mode; sent only by the firmware flash path (see Firmware download) | [doc] [static] |
| 0x09 | JUMP_DFU | 0 | none; enters firmware-update mode; sent only by the firmware flash path (see Firmware download) | [doc] [static] |
| 0x0A | settings write (named GET_STATUS in the API doc) | key / value entries, see Settings write | FINISHED over CDC [device] (2026-10-29); the vendor settings dialog sends it over CDC and does not wait for a reply; over bulk the meter ignores it (no reply, no change) [device]; our app sends it only on CDC, from the settings write path, and checks the result by reading SETTINGS again | [doc] [static] [device] |
| 0x0B | ERROR | | no handler in the vendor app | [doc] |
| 0x0C | GET_DATA | attribute bit mask | PUT_DATA (0x41) | [doc] [static] [device] |
| 0x0D | GET_FILE | | unused by the vendor app | [doc] [static] |
| 0x0E | start ADC queue | rate code | ACCEPT at auth level 1 or more; REJECT at level 0 and while a stream is already started | [static] [device] (firmware 2.0.6) |
| 0x0F | stop ADC queue | 0 | ACCEPT at level 1 or more, REJECT at level 0 | [static] [device] (firmware 2.0.6) |
| 0x10 | start PD / UFCS sniffer | mode: 1 = PD, 2..5 = UFCS | ACCEPT at level 1, REJECT at level 0 | [static] [device] (firmware 2.0.6) |
| 0x11 | stop sniffer | 0 | ACCEPT at level 1, REJECT at level 0 | [static] [device] (firmware 2.0.6) |

Data types (main header type 0x40 and up):

| type | request header | payload | purpose | tag |
|---|---|---|---|---|
| 0x40 HEAD | `40 id 00 01` | 16 zero bytes | read-only status check. The reply is type 0x40, and the u32 LE at offset 4 is 0 for normal firmware; the vendor app reads non-zero as "original firmware, update required", which we do not (see the HEAD rows below). The vendor app sends it 50 ms after CONNECT in application mode, and before a download in bootloader mode, where the field must be 0. Our `firmware probe` sends only CONNECT and HEAD, in either mode | [static]; meaning [inferred] |
| 0x41 PUT_DATA | reply only | section chain | GET_DATA reply | [doc] [static] [device] |
| 0x42 | `42 id 00 04` | 64-byte firmware descriptor | firmware download; sent only by the firmware flash path (see Firmware download) | [static] |
| 0x44 | `44 id 01 01` | 32 encrypted bytes | memory read (see Memory read and device info) | [static] [device] |
| 0x48 SET_DATA | varies | section header + plain data | writes a setting, a calibration value or the record table; we send it only with attribute 0x28 to rewrite the record table (see Deleting records) and attribute 0x1C to set the startup duration (see Startup logo) | [static] |
| 0x4A | varies | encrypted block header + data | memory / SPI-flash write; we send it only for logo chunks inside the logo region (see Never-send commands, Startup logo paths) | [static] |
| 0x4C | `4C id 00 02` | 32 encrypted bytes | session authentication (see Authentication) | [static] [device] |

Other opcodes reported by third parties (0x4B, 0x4D, 0x27) are not seen in
the V2.5.2 software. [inferred] (prior art)

## GET_DATA attributes

The request is `0C id b2 b3` with `(b3 << 8 | b2) = mask << 1`. Several bits
can be combined into one request; the reply then holds one section per
attribute, chained by `next`. [doc] [static] [device]

| mask | name | request bytes | reply section | auth level needed | tag |
|---|---|---|---|---|---|
| 0x001 | ADC | `0C id 02 00` | one 44-byte snapshot | 0 | [doc] [static] [device] (firmware 2.0.6) |
| 0x002 | ADC_QUEUE | `0C id 04 00` | `chunk` x 20-byte records | 0 for polling (device overrides the "needs auth" reading) | [doc] [static] [device] (firmware 2.0.6) |
| 0x004 | ADC_QUEUE_10K | `0C id 08 00` | always empty, also at level 2 and queue code 4 | n/a | [doc] [device] (firmware 2.0.6) |
| 0x008 | SETTINGS | `0C id 10 00` | 180 bytes in two CRC-32 blocks | 0 | [doc] [static] [device] (firmware 2.0.6) |
| 0x010 | PD_PACKET | `0C id 20 00` | 12-byte status + PD / event records | 0 for polling | [doc] [static] [device] (firmware 2.0.6) |
| 0x020 | PD_STATUS | `0C id 40 00` | size 0, then 2 or 12 trailing bytes | 0 | [doc] [device] (firmware 2.0.6) |
| 0x040 | QC_PACKET | `0C id 80 00` | UFCS sniffer stream; idle: 12-byte status + 8 unknown constant bytes | 0 for polling | [doc] [static] [device] (firmware 2.0.6) |
| 0x080 | TICK | `0C id 00 01` | 8 bytes: u32 device uptime in ms, u32 0 | 1 (empty at 0) | [doc] [device] (firmware 2.0.6) |
| 0x100 | TICK2 | `0C id 00 02` | always empty | n/a | [doc] [device] |
| 0x200 | RecordList | `0C id 00 04` | N x 48-byte offline-record entries (see Offline records) | 1 (empty at 0) | [static] [device] (firmware 2.0.6) |
| 0x400 | PDList | `0C id 00 08` | always empty | n/a | [static] [device] |

- [device] On firmware 2.0.6, PD_STATUS declares size 0 in its section
  header, yet trailing bytes follow it (12 bytes on the first read, then 2).
  It always came last. A parser must treat it as "the rest of the frame".
- A DISCONNECT reply means "no data"; a PUT_DATA shorter than 5 bytes means
  "nothing new". [static] An empty PUT_DATA (`41 id 00 00`, no section) is
  what gated attributes return on their own. [device]
- [device] (firmware 2.0.6, WebUSB HIL run 2026-11-08) The first ADC_QUEUE poll
  after START or a rate change often comes back as the bare header
  `41 id 02 00` (empty, auth level 1): no record is buffered yet. Treat it
  as "no samples" and poll again; it is a whole reply, not a split one.
- Prior art says level 0 masks requests to ADC, SETTINGS and PD_PACKET; on
  firmware 2.0.6 the queue, PD_STATUS and QC_PACKET are also served at level
  0, while TICK and RecordList are not. Device overrides. [inferred] (prior art)
  [device]

## ADC snapshot

[device] On firmware 2.0.6 the ADC snapshot payload is 44 bytes: the section
header reads att 1, size 44 (`01 00 00 0B`), and the whole reply is 52 bytes
(4-byte main header, 4-byte section header, 44-byte payload). The vendor API
description shows a 40-byte layout; device overrides. Parse by `size` and
accept 40 for older firmware. [doc] [inferred]

| off | type | field | scale | tag |
|---|---|---|---|---|
| 0x00 | i32 | VBUS | µV, / 1e6 for V | [doc] [static] [device] |
| 0x04 | i32 | IBUS, signed (negative = current from receptacle to plug) | µA, / 1e6 for A | [doc] [static] [device] |
| 0x08 | i32 | VBUS average | µV | [doc] [device] |
| 0x0C | i32 | IBUS average | µA | [doc] [device] |
| 0x10 | i32 | VBUS average, uncalibrated | µV | [doc] [static] |
| 0x14 | i32 | IBUS average, uncalibrated | µA | [doc] [static] |
| 0x18 | i16 | T1, ADC chip temperature | / 128 for °C; 0x8000 = invalid | [static] [doc]; 29-30 °C idle and 0x8000 while the queue runs at 1000 SPS [device] (firmware 2.0.6) |
| 0x1A | u16 | CC1 | 0.1 mV, / 10000 for V | [doc] [static] [device] |
| 0x1C | u16 | CC2 | 0.1 mV | [doc] [static] [device] |
| 0x1E | u16 | D+ | 0.1 mV | [doc] [static] [device] |
| 0x20 | u16 | D- | 0.1 mV | [doc] [static] [device] |
| 0x22 | u16 | internal VDD | 0.1 mV (3.205 V seen) | [doc]; unit [inferred]; [device] |
| 0x24 | i16 | second temperature (T2) per the PC app, a rate byte per the API description | raw; 0x8000 = invalid | [static] [doc]; always 0x8000 on our unit [device] (firmware 2.0.6) |
| 0x26 | u8 | rate code of the running ADC queue (0..3) | code | [static] [device] (firmware 2.0.6) |
| 0x27 | u8 | unknown | | 0xF0 constant [device] |
| 0x28 | u16 | battery level x 10 for the Apple battery feature | / 10 for % | [static]; 0 with nothing attached [device] |
| 0x2A | u16 | unknown | | 0x00FF constant [device] |

- Worked example (idle, nothing attached, firmware 2.0.6): VBUS 4196 µV,
  IBUS -95 µA, T1 raw 3770 = 29.45 °C, CC1 805 = 80.5 mV, VDD 32048 =
  3.205 V. [device]
- Power is `V * I` (signed) on the host. [static]
- The snapshot works over bulk, CDC and HID, needs no CONNECT and no auth.
  [device] (firmware 2.0.6)

## ADC queue streaming

The queue is a buffer of 20-byte samples that the meter fills at a chosen
rate. [static]

- [device] On firmware 2.0.6 the queue is always running at the meter's own
  rate (bits 2..3 of the SETTINGS u32 at 0x60), and queue polling works
  without auth: `0C id 04 00` returns records at level 0. Earlier notes said
  polling needed auth; device overrides.
- [device] On firmware 2.0.6 all four gated control commands, 0x0E / 0x0F
  (queue start / stop) and 0x10 / 0x11 (sniffer start / stop), get REJECT
  below auth level 1 and ACCEPT at level 1 or more. So choosing the rate
  needs auth, reading the queue does not.
- Start: `0E id (code << 1) 00`, expect ACCEPT. Stop: `0F id 00 00`. Then
  poll `0C id 04 00` (or `0C id 06 00` together with the snapshot). [static]
- [device] On firmware 2.0.6, 0x0E while a stream is already started gets
  REJECT; send 0x0F first. After 0x0F the queue keeps filling at the meter's
  default rate.
- [device] On firmware 2.0.6 one reply holds at most 63 records (6-bit
  `chunk`); the backlog is kept between polls. At 1000 SPS poll at least every
  60 ms (the vendor app uses 32 ms) or samples are lost.
- [device] On firmware 2.0.6 the first poll after a long pause (70 s at
  50 SPS) can arrive cut short: the section declares 63 records (1260 bytes)
  but only 1208 bytes come. We keep the whole records, drop the partial one,
  and report the missing samples as a stream gap at the next record. Only a
  last `ADC_QUEUE` section gets this leniency; any other cut section is an
  error.

Rate codes, as measured on firmware 2.0.6 (10 s per code at auth level 1):

| code | rate | sample interval | CC / D± unit | tag |
|---|---|---|---|---|
| 0 | 2 SPS | 500 ms | 0.1 mV | [device] (firmware 2.0.6); the PC app labels it 1 SPS and the ADCNEW note 4/s, device overrides |
| 1 | 10 SPS | 100 ms | 1 mV | [device] (firmware 2.0.6) |
| 2 | 50 SPS | 20 ms | 1 mV | [device] (firmware 2.0.6) |
| 3 | 1000 SPS | 1 ms | 1 mV | [device] (firmware 2.0.6) |
| 4 | ACCEPTed, but behaves like code 0 (2 SPS, 0.1 mV); no 10 kSPS | 500 ms | 0.1 mV | [device] (firmware 2.0.6) |

Record layout (section att 2, `chunk` = record count, `size` = 20):

| off | type | field | scale | tag |
|---|---|---|---|---|
| 0x00 | u32 | device time (uptime) | ms | [static] [device] (firmware 2.0.6); prior art's "u16 sequence + marker" reading is wrong, device overrides |
| 0x04 | i32 | VBUS | µV | [doc] [static] [device] |
| 0x08 | i32 | IBUS, signed | µA | [doc] [static] [device] |
| 0x0C | u16 | CC1 | 0.1 mV at code 0 and 4, 1 mV otherwise | [doc] [static] [device] (firmware 2.0.6) |
| 0x0E | u16 | CC2 | as CC1 | [doc] [static] [device] |
| 0x10 | u16 | D+ | as CC1 | [doc] [static]; not yet checked with a QC charger [inferred] |
| 0x12 | u16 | D- | as CC1 | [doc] [static]; not yet checked with a QC charger [inferred] |

Vendor poll periods per rate code (scheduler): 1000, 200, 100, 32 ms for codes
0..3, 10 ms above. [static] Whether a 0x0E stream stops on its own after an
hour, as ADCNEW does, is unknown. [inferred]

## SETTINGS

[device] On firmware 2.0.6 the SETTINGS section (GET_DATA mask 0x008) is 180
bytes: main header `0x0B000141`, section header att 8, size 180, total reply
188 bytes, the same over bulk and CDC. It holds two blocks, each protected by
its own CRC-32 (standard IEEE / zlib). The CDC trigger tool reads only the
first 96 bytes; device overrides its "96 bytes" reading.

| off | type | field | tag |
|---|---|---|---|
| 0x00..0x5F | bytes | block A (96 bytes) | [static] [device] (firmware 2.0.6) |
| 0x10 | u32 | run-time overlay: 0xFFFFFFFF at first, later a Unix time near the last reboot. The stored block-A CRC covers what this word held when the meter last saved the block: 0xFFFFFFFF on a block not saved since, or the boot time of then (firmware 2.0.7: 0x6AE08E30 under the CRC while 0x10 showed 0x6AE59BA6 after a replug). So a decoder cannot check the CRC against the word it reads. It works out the one word that makes the CRC match the other bytes and accepts 0xFFFFFFFF, or a Unix time from 2020 on that is no later than the word at 0x10. Four free bytes can match any CRC, so a corrupt block A gets past this about one time in twenty, and about one in seven while 0x10 still reads 0xFFFFFFFF. A settings write sends every display key at its read value, so it reads the block twice and refuses to write when the 180 bytes differ, with no retry. A wrong display field that gets past the check and repeats in both reads is still written back, and the read-back cannot see it; calibration is never sent and values out of range are refused | [device]; meaning and the range [inferred] |
| 0x1C | 5 x i32 | an array (5 equal values seen), not a single 1e6-scaled gain as static notes said; device overrides | [device] [inferred] |
| 0x30 | 10 x i32 | an array of values near 1 000 000 (likely gains, 1e6 = 1.0) | [static] [device] [inferred] |
| 0x5C | u32 | CRC-32 of bytes 0x00..0x5B (CRC A). After a SET_DATA 0x1C write (startup duration) the meter keeps the old CRC A, so block A fails its check (stale) until a save in the meter's own menu writes a valid one; that save leaves the calibration bytes 0x1C..0x5B unchanged. A decoder that accepts a boot-time overlay word (see 0x10) could take a stale block for a good one, so ours counts block A as stale when its stored CRC matches the same block with another duration code in bits 14..15 and an overlay word of 0xFFFFFFFF or the word now at 0x10 | [static] [device] (firmware 2.0.6; the stale CRC after 0x1C and the menu save: 2026-11-06, firmware 2.0.7) |
| 0x60..0xB3 | bytes | block B (84 bytes) | [static] [device] (firmware 2.0.6) |
| 0x60 | u32 | flags; bits 2..3 = the meter's queue rate code; bit 7 seen set after a brightness change in the meter's menu, meaning unknown | [static] [device] |
| 0x70 | ASCII | `POWER-Z`, probably the name shown on screen | [device] [inferred] |
| 0xB0 | u32 | CRC-32 of bytes 0x60..0xAF | [device] (firmware 2.0.6) [inferred] (prior art) |

### Meter settings fields

The vendor trigger tool's settings dialog reads the meter's own UI settings
from two words of this section: the u32 at 0x00 and the u32 at 0x60. Which
bits feed which control was worked out by static analysis of that dialog
[static]. On 2026-10-27 the decoded values were compared with the meter's own
settings screen: language, brightness, dim timeout, startup logo, theme,
auto-rotate and sample rate matched and are [device]; rotation did not match
and stays [inferred]; the calibration values are not shown on the meter and
stay [inferred]. Bits 1..2, 12..13, 19..26 and 28..31 of the u32 at 0x00 are
not read by the dialog [static].

| field | position | values | tag |
|---|---|---|---|
| language | u32 at 0x00, bit 0 | 0 = Chinese, 1 = English | [static] map; [device] (screen check) |
| brightness | u32 at 0x00, bits 3..9 | percent, 1..100 | [static] map; [device] (screen check) |
| dim (screen dimming timeout) | u32 at 0x00, bits 10..11 | 0 = off, 1 = 15 s, 2 = 30 s, 3 = 60 s | [static] map; [device] (screen check of 0 = off); labels for 1..3 [static] |
| startup logo (startup duration) | u32 at 0x00, bits 14..15 | 0 = off, 1 = 1 s, 2 = 3 s, 3 = 5 s (how long the logo shows); SET_DATA 0x48 attribute 0x1C writes this field (2 = 3 s, 0 = off) without refreshing the CRC A at 0x5C, until a save in the meter's menu | [static] map; [device] (screen check of 0 = off; the 0x1C write, 2026-11-06); labels for 1 and 3 [static] |
| theme | u32 at 0x00, bits 16..18 (the low 3 bits of the u16 at 0x02) | 0 blue, 1 green, 2 pink, 3 orange, 4 yellow, 5 dark green, 6 cyan; 7 unknown | [static] map; [device] (screen check of 0 = blue); other colours [static] |
| auto-rotate | u32 at 0x00, bit 27 | 1 = on | [static] map; [device] (screen check) |
| rotation (default screen angle) | u32 at 0x60, bits 0..1 | 0 = 0°, 1 = 90°, 2 = 180°, 3 = 270° | [static] map; meaning [inferred]: the screen showed 0° with auto-rotate on while these bits read 90° |
| rate (sampling rate) | u32 at 0x60, bits 2..3 | 0 = 2 SPS, 1 = 10 SPS, 2 = 50 SPS, 3 = 1000 SPS | [static] [device] (queue rate code; screen check) |
| voltage calibration | 5 x i32 at 0x1C, 0x20, 0x24, 0x28, 0x2C | signed, shown as plain integers | [static] map; meaning [inferred] |
| current calibration | 10 x i32 from 0x30; the dialog shows the 5 at 0x30, 0x34, 0x38, 0x3C, 0x40 | signed, shown as plain integers | [static] map; meaning [inferred] |
| offset calibration | i32 at 0x58 | signed | [static] map; meaning [inferred] |

- [device] Our firmware 2.0.6 dump has 0xF8500191 in the u32 at 0x00 and
  0x849 in the u32 at 0x60. With the map above they read as English,
  brightness 50, dim off, startup logo off, theme blue, auto-rotate on,
  rotation 90° and rate 50 SPS.
- [device] Screen check (2026-10-27, firmware 2.0.6): the meter's settings
  screen showed the same language, brightness, dim timeout, startup logo,
  theme, auto-rotate and sample rate as the decoded block. Rotation did not
  match: the screen showed 0° with auto-rotate on while bits 0..1 of the u32
  at 0x60 read 90°. Perhaps the bits hold the angle used when auto-rotate is
  off, or the screen shows the current angle; until that is settled rotation
  stays [inferred].
- The decoder checks both CRC-32 blocks first. On a CRC mismatch in either
  block it reports the mismatch as an error and decodes no field (our
  decoder's behaviour, pinned by its unit tests).
- Fields change only through the settings write below, with one exception:
  the startup-logo path's SET_DATA 0x48 attribute 0x1C write sets the startup
  duration and leaves block A stale until a menu save (see Startup logo)
  [device]. Calibration is never written, and SET_DATA (0x48) is used for no
  other setting.
- A field moves from [inferred] to [device] only after it has been compared
  with a photo or reading of the meter's screen; a field that does not match
  is fixed or stays [inferred].

### Settings write

The vendor trigger tool's settings dialog changes these fields with one
message of type 0x0A. Everything in this section comes from static analysis
of that dialog and its writer [static], except where marked [device].

Which pipe:

- [device] Over the vendor bulk interface the KM003C ignores the write: on
  2026-10-29 our first write (`0a 03 00 04 …`, the full key set below) got
  no reply, and the settings read back and the meter's screen were
  unchanged.
- [static] The vendor tool sends the write only on the CDC serial port,
  with nothing before it: no CONNECT, no authentication, no text command.
  When its dialog opens it reads SETTINGS once (`0c ff 10 00`, id forced
  to 0xFF, to fill the dialog); on OK it writes the 0x0A frame and reads no
  reply. The vendor bulk app has no settings write.
- So we send the write, and the SETTINGS reads around it, only on the
  meter's CDC port, without CONNECT (type 0x02 starts ADCNEW there).
  Whether the meter applies it there is not yet checked on the device.
  [static] [inferred] Over bulk our library refuses the write before
  sending it.
- On CDC the reply to the write, if any, and every reply after it are read
  through the ADCNEW / text demux: stream frames and text lines are skipped
  and a reply counts only when it carries the request's id (the read-back's
  id, not the write's). [inferred]

Message layout (all words little-endian):

- Main header: `0x0A | id << 8 | n << 23`, where `n` is the number of
  entries (so `obj` = 2 words per entry). [static]
- Then one 8-byte entry per key, in ascending key order: a key word
  `0x01008000 | key` (key in bits 0..14, `next` in bit 15, size 4 in bits
  22..31) followed by the i32 value. `next` is clear on the last entry only.
  [static]
- The vendor dialog always sends every key below, not only the changed
  ones, and ends with key 0x7FFF = 0x1234. That last entry is read as a
  "save" marker [inferred]. Our writer reads SETTINGS twice first and refuses to write when the
  two reads differ in any of the 180 bytes; it does not read again until
  they match. It then sends the same full set: changed keys at their new
  values, the others at the values just read. [static]
- The vendor app does not wait for or check a reply. [static] The KM003C
  answers FINISHED with the write's id, at once. [device] We also take
  ACCEPT, and no reply at all.
  REJECT or any other reply is an error, with no read-back. After the
  other three we read SETTINGS again and compare every field; that read
  alone decides when no reply came. The bytes no field decodes are compared
  too, leaving out the RAM overlay and the CRC words; a difference there is
  only a warning. [inferred]

| key | field | values | tag |
|---|---|---|---|
| 0x01 | language | 0 = Chinese, 1 = English | [static] |
| 0x03 | brightness | 1..100 | [static] |
| 0x04 | dim | 0..3 (off, 15 s, 30 s, 60 s) | [static] |
| 0x06 | startup logo time | 0..3 (off, 1 s, 3 s, 5 s); writable as `startup_duration`, otherwise sent at its read value | [static] |
| 0x07 | theme | 0..6 | [static] |
| 0x14 | bits 0..1 of 0x60 (read as rotation) | 0..3 (0°, 90°, 180°, 270°) | [static] key; [device] bits; meaning of the codes [inferred] |
| 0x15 | rate, bits 2..3 of 0x60 | 0..3 (2, 10, 50, 1000 SPS) | [static] key; [device] bits |
| 0x7FFF | save marker | always 0x1234 | [static]; meaning [inferred] |

- Example, id 1, Chinese, brightness 50, everything else 0:
  `0a 01 00 04`, `01 80 00 01 00 00 00 00`, `03 80 00 01 32 00 00 00`, ...,
  `ff 7f 00 01 34 12 00 00`. [static]
- The dialog has an auto-rotate checkbox but never writes it, so there is no
  known key for auto-rotate and we do not change it. Keys 0x02 and 0x05 are
  not used. [static]
- Key 0x08 = 1 is the dialog's factory reset (it erases settings and
  records). The guard refuses it, and so any key not in the table. [static]
- Whether the firmware accepts a subset of keys, or needs the marker, is
  unknown. [inferred]
- [device] Keys 0x14 and 0x15 go the other way round from the vendor
  dialog. The dialog loads one combo from bits 0..1 of 0x60 and writes it
  as key 0x15, and loads another from bits 2..3 and writes it as 0x14
  [static]. But on the KM003C (FW 2.0.6, 2026-10-29) a write of 0x14 = 2,
  0x15 = 1 over a block with bits 0..1 = 1 and bits 2..3 = 2 read back as
  bits 0..1 = 2 and bits 2..3 = 1: rate 10 SPS and "rotation" 180°. So the
  meter stores key 0x14 in bits 0..1 and key 0x15 in bits 2..3 (the rate),
  and we write them that way. Keys 0x01, 0x03, 0x04, 0x06 and 0x07 stored
  what we sent in the bits the dialog reads them from. [device]
- [device] The meter stores the write at once (the next SETTINGS read shows
  it, and so does its own Settings menu), but its live screen does not
  redraw. On 2026-10-29 a new theme showed when the theme item of the
  meter's menu was opened; a new brightness once showed only after the
  value was changed in that menu, and after the restore write both showed
  when their menu items were opened.
- [device] On 2026-11-06 (KM003C) the app wrote brightness 50 to 80 and
  later 80 to 50. Both were stored at once, but the screen showed the new
  brightness only after the value was changed in the meter's menu, one
  step and back (80 to 81 to 80, 50 to 51 to 50); just opening the item
  did nothing. So after a successful write the CLI and the desktop app say
  the screen shows the change after you change that value in the meter's
  menu, one step and back.
- [device] Bit 7 of the u32 at 0x60 went from 0 to 1 (0x49 to 0xC9) while
  the user changed the brightness by hand in the meter's menu, between two
  settings writes; neither write changed it, and the CRC-32 at 0xB0 changed
  with it (it matched bytes 0x60..0xAF before and after). Open question:
  what bit 7 means (perhaps a "changed on the meter" flag [inferred]).
  Writes send no key for it and leave it as it is.

- [inferred] On 2026-11-06 (KM003C, build 46f79cb, meter's own rate 10 SPS,
  app streaming 50 SPS) the app's chart filled with back-to-back gaps after a
  settings Apply [device]. The likely cause: a settings write, which resends
  key 0x15 at its read value, re-applies the meter's own rate to the running
  queue. This is not seen on the device; v0.9.0 has the same write path. So
  after a successful write the app restarts the queue at the session rate,
  and it switches its expected interval after five records at another known
  rate's steady interval.

## Memory read and device info

[device] On firmware 2.0.6, memory read (type 0x44) works without auth: all
four known addresses were read at auth level 0. [device] It does need CONNECT
first on firmware 2.0.6: without a prior CONNECT on the bulk pipe the meter
answers the memory read with REJECT (`06 id 00 00`); after CONNECT the same
request succeeds (checked 2026-10-20 with the `powerz` CLI). Auth reads the UID
or OTP by memory read, so it needs CONNECT too. [device] Over CDC the meter gives no
reply at all to a memory read (FW 2.0.6, 2026-10-20), and CONNECT cannot be sent there
(0x02 starts ADCNEW), so device info, auth and choosing the queue rate need the bulk pipe.

Request: header `44 id 01 01`, then 32 bytes, the AES-128-ECB encryption
(key slot 0, see `crypto::keys`) of this plaintext: [static] [device]

| off | type | field | tag |
|---|---|---|---|
| 0x00 | u32 | address | [static] [device] |
| 0x04 | u32 | length in bytes | [static] [device] |
| 0x08 | u32 | 0xFFFFFFFF | [static] [device] |
| 0x0C | u32 | CRC-32 of bytes 0x00..0x0B | [static] [device] |
| 0x10 | 16 bytes | 0xFF padding | [static] [device] |

Reply, as seen on firmware 2.0.6: [device]

| step | bytes | content | tag |
|---|---|---|---|
| 1 | 20 | confirmation: header `C4 id 01 01` (type 0x44 with extend and encode set) + the plaintext first 16 request bytes | [device] (firmware 2.0.6) |
| 2 | roundup16(length) | the data, AES-128-ECB with key slot 0, in a separate transfer with no header | [static] [device] (firmware 2.0.6) |

[device] One memory read returns at most 256 bytes. For a 2768-byte request
the meter sent the 20-byte confirmation (`C4 id 01 01`: the third byte 0x01
is the encrypted flag, the header carries auth level 0), then one 256-byte
transfer, then nothing. Longer data is read as consecutive reads of at most
256 bytes each (address += 256); the library refuses a longer read before
sending it.

Known addresses (the only ones we ever read):

| address | length | content | tag |
|---|---|---|---|
| `0x420` | 64 | info block: four strings at 0x10 / 0x1C / 0x28 / 0x34 = model (`KM003C`), version (`2.5`), date, extra; likely the bootloader / hardware block | [static] [device]; meaning [inferred] |
| `0x4420` | 64 | application firmware info: u32 0x4000 (app start), size, CRC, then model, version (`2.0.6`), date; first u32 0xFFFFFFFF would mean "none" | [static] [device] (firmware 2.0.6) |
| `0x03000C00` | 64 | OTP block: ASCII serial number, a 128-bit hex id, a production Unix time, a short tag; the first 16 bytes are the level-2 auth credential | [static] [device] |
| `0x40010450` | 12 | MCU unique ID; the level-1 auth credential | [static] [device]; meaning [inferred] |

- Keep reads at least 50 ms apart (100 ms in session 1). Third parties report
  that other peripheral addresses crash the meter. [inferred] (prior art)
- The SPI-flash read window at `0x98000000 + flash address` holds the
  offline recordings. Only the window of a listed record is allowed, read in
  chunks of at most 256 bytes (see Offline records). [static] [device]

Firmware status (FR V9SK52). All requests below are read-only:

| item | rule | tag |
|---|---|---|
| mode | the vendor-class (0xFF) interface's own string (its iInterface), picked by class and read from the OS device list without opening the device; on application firmware and bootloader 2.5 that is string 2, on bootloader 2.1 it is string 4 (`POWER-Z KM003C`, while string 2 is `BOOT\0`). The vendor app reads string index 2 instead, see Device mode: `APP` is application mode [device] (firmware 2.0.6), a string naming boot or dfu is bootloader mode (2.5) [device], any other string with no HID interface is the old bootloader `legacy_bootloader` (2.1, flashed only behind `--experimental-old-bootloader`, never jumped), and no string is unknown; see Device mode | [static] [device] [inferred] |
| sequence | CONNECT, the info blocks `0x420` (bootloader) and `0x4420` (application), then 50 ms later HEAD. The vendor app sends HEAD first; we read the blocks first so a failed HEAD cannot cost them. Each step that fails is reported as a problem (a HEAD problem includes the raw reply in hex), followed by one CONNECT to recover the pipe; what was read is kept, and the update check is reported as unknown when HEAD was not read | [static] [device] (firmware 2.0.6: blocks read; HEAD answered with id 0, see the HEAD rows below) |
| warnings | below 1.7.0: too old; below 2.0.7, the newest version this library knows of: outdated. Version strings are read tolerantly: surrounding whitespace and one leading `v` or `V` are dropped, a `-` suffix makes a pre-release, which sorts below its release (`2.0.7-beta` is outdated) and keeps its tag when shown, pre-releases of one version sort by semver tag order (`2.0.7-rc.2` below `2.0.7-rc.10`), and a `+` suffix is ignored (`v2.0.7+build5` is 2.0.7). An empty tag (`2.0.7-`) and a number with a leading `+` (`+2.0.7`) are refused, and a string that does not parse gives no version warning | [static] [inferred] |
| HEAD in application mode | the meter answers with reply id 0 (not the request's id): `40 00 00 01 00 10 00 00`, i.e. type 0x40, id 0, and a u32 at offset 4 of 0x00001000 on firmware 2.0.6 and 2.0.7, followed by 12 stale bytes from its own transmit buffer (20 bytes in all). We accept a type-0x40, id-0 reply only as the first transfer after our HEAD. A field of 0 means current; any other value is reported as an unrecognised reply, never as "update required", because the vendor's reading (non-zero = update required) does not fit a meter on normal firmware | [device] (firmware 2.0.6, 2.0.7) [static] |
| HEAD in bootloader mode | the flash path accepts only a reply that echoes its own request id, with field 0; anything else stops before the descriptor | [static]; bootloader 2.5 answers `c0 <id> 01 01 00 00 00 00 00 00 00 00 ff ff ff ff 00 00 00 00`, field 0, with or without a valid application [device] |

## Offline records

The meter can record on its own and keeps the recordings in its SPI flash.
We list, download and delete them; nothing on the meter is renamed, and the
only write is the record-table rewrite described in "Deleting records" below.
Module `decode::records` decodes them, `Session::list_records` and
`Session::download_record` read them. [static]

**List.** GET_DATA mask 0x200 (RecordList, request `0C id 00 04`) at auth
level 1 returns a section of N back-to-back 48-byte entries; at level 0 the
reply is empty. A size-0 section is an empty list, a length that is not a
multiple of 48 is a decode error. The 10-bit `size` field of the section
header is too small for a long list, so the payload length is taken from the
frame. [static] [device] (firmware 2.0.6: empty at level 0)

Entry layout (48 bytes). The vendor list view reads the fields below
[static]; a real entry read from the meter on 2026-10-27 (record `A01.d`,
173 points at 1 s) confirmed them against the meter's record screen
[device]. The unknown bytes are kept raw in `RecordEntry::raw`.

| off | type | field | tag |
|---|---|---|---|
| 0x00 | 16 bytes | name, ASCII, ends at the first NUL (never read past 16 bytes) | [static] [device] |
| 0x10 | u8 | unknown, kept raw; 0x45 in the real entry | [device] (value); meaning unknown |
| 0x11 | u8 | sample interval in seconds | [static] [device] |
| 0x12 | u16 | point count (number of 16-byte samples) | [static] [device] |
| 0x14 | u32 | capacity in points: the meter shows `points/capacity` (173/10000) | [device] |
| 0x18 | u32 | duration in seconds | [static] [device] |
| 0x1C | i32 | charge in µAh (÷1e6 = Ah), signed: negative for one current direction; the screen shows a magnitude (which total, see below) | [static] [device] |
| 0x20 | i32 | energy in µWh (÷1e6 = Wh), signed like the charge; shown as a magnitude like the charge | [static] [device] |
| 0x24 | u32 | flash offset of the samples inside the record area | [static] [device] |
| 0x28 | 4 bytes | unknown, kept raw; 0 in the real entry | [device] (value); meaning unknown |
| 0x2C | 4 bytes | unknown, kept raw; not a Unix time (perhaps a checksum or an id) | [device] (value); meaning unknown |

- [device] There is no start timestamp in the entry: no u32 of the real
  entry is near the Unix time of the recording.
- [device] The stored charge and energy are a little larger than the last
  sample's totals (by 178 µAh and 896 µWh in the check, under a second
  of the measured load).
- Open question: which total the meter's record screen shows. [device]
  observations, all magnitudes:

  | Recording | Seen | Screen | List entry | Last sample | tag |
  |---|---|---|---|---|---|
  | A01.d (173 pts) | 2026-10-27 | 37.073 mAh, 187.252 mWh | 37.251 mAh, 188.148 mWh | 37.073 mAh, 187.252 mWh | [device] |
  | A02.d (32 pts) | 2026-10-29, twice | 3.149 mAh, 16.142 mWh | 3.149 mAh, 16.142 mWh | 3.074 mAh, 15.759 mWh | [device] |
  | A03.d (35 pts) | 2026-10-29 14:20 | 3.387 mAh, 17.358 mWh | 3.437 mAh, 17.616 mWh | 3.387 mAh, 17.358 mWh | [device] |
  | A03.d (35 pts) | 2026-10-29 15:33 | 3.437 mAh, 17.616 mWh | 3.437 mAh, 17.616 mWh | 3.387 mAh, 17.358 mWh | [device] |

  So the screen shows one of the two totals, and the same recording
  (A03.d) showed the last sample first and the list entry an hour later.
  Perhaps the screen shows the running totals of a recording made in the
  current session and the stored entry otherwise; what switches it is
  unknown. [inferred] Names, point counts and durations always matched.
  Until this is understood, compare a recording with the screen by name,
  points and duration only. [inferred]
- [device] Charge and energy are stored negative for the load direction used
  in the check (−37 251 µAh, −188 148 µWh); the meter's screen shows the
  magnitude. `powerz records list` and the desktop Records view show
  magnitudes too; `records list --json` gives the magnitudes as `charge_ah` /
  `energy_wh` and the stored signed values as `charge_raw_uah` /
  `energy_raw_uwh`.

**Download window.** The samples of one entry are the `points x 16` bytes at
`0x98100000 + offset`. The vendor app reads flash address
`offset + 0x100000` through a window that maps flash address 0 to
0x98000000, in a single memory read. [static] On the meter a memory read
returns at most 256 bytes: a longer one gets its confirmation and the first
256 bytes, then nothing. [device] So we read the window as consecutive
chunks of at most 256 bytes (type 0x44, same request as in Memory read and
device info), address += 256 each time; the last chunk is the rest (a
173-point record is 10 reads of 256 bytes and one of 208). Every chunk lies
inside the listed window. Reading the real record this way returned all 173
samples correctly. [device] Our bounds: [inferred]

- the window is computed only from an entry of the last record list; any
  other address, even inside the record area, is refused before sending, and
  no chunk reaches outside the window;
- a record with 0 points is refused (nothing to read);
- `offset + points x 16` must not pass 0x200000, the size of the record
  area: flash 0x100000..0x2FFFFF, below the logo area that starts at flash
  0x300000. The vendor app itself checks no bound. [static] [inferred]

Sample layout (16 bytes, `points` of them back to back, all values signed
little-endian i32, one sample per interval). Evidence: the vendor chart
loader converts each of the four words as a signed integer and divides it by
1e6, and fills only the VBUS, IBUS, charge and energy series; D+, D-, CC1,
CC2 and temperature stay 0, so the format carries none of them. [static] A
recording made on our meter (2026-10-27, steady ~5.06 V / 0.76 A with the
load unplugged once) confirmed every field: the last sample's totals equal
the meter's record screen exactly (shown as 37.073 mAh and 187.252 mWh,
stored as −37 073 µAh and −187 252 µWh). [device] Later recordings did not
all follow this; see the open question under Offline records. The raw 16 bytes are kept
in `RecordSample::raw`.

| off | type | field | unit | tag |
|---|---|---|---|---|
| 0x00 | i32 | VBUS | µV (÷1e6 = V) | [static] [device] |
| 0x04 | i32 | IBUS, signed; negative for the load direction used in the check | µA (÷1e6 = A) | [static] [device] |
| 0x08 | i32 | charge, running total since the record start, signed like IBUS | µAh (÷1e6 = Ah) | [static] [device] |
| 0x0C | i32 | energy, running total since the record start, signed like IBUS | µWh (÷1e6 = Wh) | [static] [device] |

- Samples carry no timestamp: sample i is at `interval x i` seconds from the
  record start (`RecordEntry::sample_time_s`). The record has no absolute
  start time. [static] [device]
- The vendor app can show IBUS, charge and energy as absolute values (an
  option on by default). [static] We keep the samples signed: they are raw
  measurements, written to the CSV and drawn in the chart with their sign,
  like the live recorder's. Only the list's charge and energy are shown as
  magnitudes, as on the meter's screen.

### Deleting records

The vendor app deletes recordings by rewriting the record table. [static]

- It sends one SET_DATA (0x48) with attribute 0x28. The data is the
  remaining 48-byte entries, unchanged and in list order, followed by four
  zero bytes. [static]
- Main header: `0x48 | id << 8 | ((len / 4) + 2) << 22`, where `len` is the
  data length in bytes. Then one extended section header (`att` 0x28,
  `next` 0, `chunk` 0, `size` = `len`) and the data. [static]
- The extended `size` field is 10 bits, so it can hold at most 1023 bytes:
  21 remaining entries (21 x 48 + 4 = 1012). With 22 or more, the vendor
  app sends the size wrapped. How the firmware handles that is unknown (the
  firmware image is encrypted, so static analysis cannot say). Our library
  refuses such a delete before sending anything. [static] [inferred]
- The vendor app checks only that the transfer went through, then reads the
  list again. [static] The KM003C answers with FINISHED and the request id
  (`07 id 00 00`), not ACCEPT, and the record is gone from the list and the
  screen (checked 2026-10-29). [device] We take ACCEPT or FINISHED as
  success; REJECT or any other reply is an error.
- Our design (not a vendor fact): back up the affected
  recordings to CSV first, refuse the delete if the backup fails, read the
  list again afterwards and compare it with the expected table.

## Authentication

Authentication (type 0x4C) raises the session auth level. [static] [device]

- Request: header `4C id 00 02` (bit 16 clear), then 32 bytes, the
  AES-128-ECB encryption (key slot 3, see `crypto::keys`) of:
  `u64 host_time_ms`, the credential, `u64 random`, padded with 0xFF to 32
  bytes. [static] [device]

| level | credential | reply header | tag |
|---|---|---|---|
| 1 | the 12-byte MCU UID from `0x40010450` | `4C 00 03 02` (word `0x0203004C`) | [device] (firmware 2.0.6) |
| 2 | the first 16 bytes of the OTP block at `0x03000C00` | `4C 00 05 02` (word `0x0205004C`) | [device] (firmware 2.0.6) |
| refused | | bits 17..18 = 0 (`0x0201` reported) | [inferred] (prior art) |

- [device] On firmware 2.0.6 the reply has id 0 (not the echoed request id),
  bit 16 set, and the auth level in header bits 17..18.
- [device] On firmware 2.0.6 the decrypted reply (key slot 3, a variant for
  the reply) is exactly our plaintext, so the random value sits at offset
  `8 + credential length`: 20 for level 1, 24 for level 2. The vendor app
  checks bytes 24..31, which only fits level 2; compare the whole block.
- [device] On firmware 2.0.6 the auth level is device-wide (a bulk auth also
  shows in HID reply headers) and is lost when the host closes and reopens
  the device: after a reopen the level is back to 0 and 0x0E is REJECTed.
  Authenticate after every open.
- Auth over HID gets no reply. [device]
- Keep auth requests at least 1 s apart. [inferred] (prior art)
- On the KM002C the UID is reportedly refused and the OTP credential gives
  level 1. [inferred] (prior art)
- The KM003C accepted UID auth; level 2 unlocked nothing visible beyond
  level 1. [device]

## Session flow and errors

Recommended order for our library (bulk transport): [device] [static]

| step | action | tag |
|---|---|---|
| 1 | open, claim IF0, drain any stale DISCONNECT waiting on EP 0x81 | [device] |
| 2 | CONNECT (`02 id 00 00`, expect ACCEPT); memory read and auth are REJECTed without it | [static] [device] (firmware 2.0.6) |
| 3 | memory read of the UID and the OTP block | [static] [device] |
| 4 | authenticate (0x4C), level 1 | [static] [device] |
| 5 | memory read of the info blocks `0x420` and `0x4420` | [static] [device] |
| 6 | GET_DATA SETTINGS (and RecordList) | [static] |
| 7 | stop the queue (0x0F), then start it at the wanted rate (0x0E) | [static] [device] |
| 8 | poll the ADC snapshot every ~200 ms and the queue at the rate's period | [static] |

- One request in flight, at least 60 ms between requests (our own rule from
  session 1). [device] The vendor scheduler ORs due attributes into one
  GET_DATA per 10 ms tick. [static]
- The vendor app never checks reply ids; we may, since the device echoes
  them (except the 0x4C reply). [static] [device]
- Connect recovery: if CONNECT gets no ACCEPT within 500 ms, we clear the
  halt on both bulk endpoints (0x01 OUT, 0x81 IN), drain IN, and repeat
  CONNECT once; we never send RESET (0x04). [inferred] The vendor app does
  much the same when its HEAD request after CONNECT fails: it clears the halt
  on the bulk OUT endpoint, sends its own CLEAR_FEATURE ENDPOINT_HALT control
  transfer, and repeats CONNECT once. [static]

Error handling:

| condition | meaning | tag |
|---|---|---|
| REJECT (0x06) to 0x0E / 0x0F / 0x10 / 0x11 | auth level too low, or a stream already started | [device] (firmware 2.0.6) |
| DISCONNECT (0x03) instead of PUT_DATA | no data; also seen stale at open | [static] [device] |
| PUT_DATA shorter than 5 bytes | nothing new | [static] |
| empty PUT_DATA (`41 id 00 00`, or `41 id 02 00` / `41 id 04 00` with the auth level) | attribute gated or empty; the first queue poll after START | [device] |
| no reply within ~1 s | timeout; the vendor app uses 1000 ms (2000 ms for CONNECT) | [static] |
| reply type not 0x41 for GET_DATA | protocol error | [static] |

## HID limits

HID writes are report ID 0 plus 64 bytes; replies are one 64-byte input report
with no report-ID byte, zero-padded. [device] Tested on macOS only; Linux and
Windows HID are untested. [inferred]

- [device] The ADC snapshot (GET_DATA mask 0x001, `0C id 02 00`) is the only
  request that is safe over HID: its 52-byte reply fits one report.
- PD_PACKET and QC_PACKET replies (20 and 28 bytes) fit in 64 bytes while
  nothing is attached (idle status). [device] With a charger attached they
  should carry PD / UFCS records and grow past 64 bytes, so they are not
  safe; not yet tested with a charger, reasoned from the 68-byte reply that
  rebooted the meter. [inferred]
- [device] Control commands get no reply over HID: CONNECT, 0x0E, 0x0F, 0x44
  and 0x4C all timed out, and a 0x0E sent over HID did not change the queue
  rate (not executed).
- [device] Any request whose reply exceeds 64 bytes (queue poll, SETTINGS,
  ADC + PD at 68 bytes) hangs the firmware: nothing arrives, later reads fail,
  and the meter reboots by watchdog 1.5-3.5 s later. It happened twice in
  session 1; stored settings were unchanged.
- Bulk is the transport; HID is at most an ADC-only fallback. [device]

| request over HID | result | tag |
|---|---|---|
| ADC snapshot (mask 0x001) | works, 52 bytes + padding | [device] (firmware 2.0.6) |
| PD_PACKET / QC_PACKET, nothing attached | works, 20 / 28 bytes | [device] (firmware 2.0.6) |
| PD_PACKET / QC_PACKET with a charger | expected to exceed 64 bytes | [inferred] |
| control commands (0x02, 0x0E, 0x0F, 0x44, 0x4C) | no reply, no effect | [device] (firmware 2.0.6) |
| any reply over 64 bytes | firmware hang and reboot | [device] (firmware 2.0.6) |

## CDC and the ADCNEW stream

The CDC data interface carries both the text trigger commands and the binary
protocol on one byte stream. [static] [doc] Port settings: the vendor tools
use 2 000 000 baud 8N1, but CDC ignores the baud. [static] [doc]

- Binary GET_DATA works on CDC with the same framing as bulk: ADC (52 bytes),
  SETTINGS (188 bytes), queue poll. [device] (firmware 2.0.6)
- [device] On firmware 2.0.6, types 0x01 / 0x02 / 0x03 on CDC are ADCNEW, not
  SYNC / CONNECT / DISCONNECT: a CONNECT sent on CDC started a 1000/s stream.
  Never send those control types on CDC except as ADCNEW. Our library writes
  them only through its ADCNEW requests (see Never-send commands).

ADCNEW is a separate push stream described in a vendor note; the V2.5.2 PC
software does not use it. [doc] [static]

| type | name | effect | tag |
|---|---|---|---|
| 0x01 | keep-alive | no reply seen when sent alone | [doc] [device] |
| 0x02 | start auto-upload | `02` alone streams at the meter's rate; `02 <att>` picks content and rate | [doc] [device] (firmware 2.0.6) |
| 0x03 | stop | stops the stream, no reply | [doc] [device] (firmware 2.0.6) |

Frame header (4 bytes):

| byte | field | meaning | tag |
|---|---|---|---|
| 0 | type | bits 0..6 type, bit 7 zero | [doc] [device] |
| 1 | att | request: high nibble content (0 ADC, 1 +PD, 2 +UFCS, 3 +PD+UFCS), low nibble rate; reply record frames: 0x10 OR rate | [doc] [device] (firmware 2.0.6) |
| 2 | obj | body length in 4-byte words; framing by it is exact | [device] (firmware 2.0.6) |
| 3 | crc8 | CRC-8, poly 0x29, init 0, no reflection, xorout 0, over the body only; the device does not check request CRCs | [device] (firmware 2.0.6) |

- Record frames carry the same 20-byte record as the ADC queue (u32 ms time).
  At 50/s each frame holds 1 record, at 1000/s 11 records. [device]
  (firmware 2.0.6)
- The first frame after a bare `02` has att 0x03 and holds section-chained
  ADC + queue data. [device]
- A `0F` sent during the stream got a 4-byte reply of unknown meaning and
  stopped the stream. [device]
- Right after a bulk session (CONNECT and GET_DATA on the vendor pipe) the
  meter echoes a `02 <att>` start back unchanged and streams nothing. Every
  request in that time keeps it so; a start sent after 6–10 s of host
  silence streams normally. [device] (firmware 2.0.6, 2026-10-28) Our
  library drops the echo, keeps quiet for 12 s and sends the start once
  more. `stream --source cdc` gives up after 3 echoes, while
  `watch --source cdc` falls back to ADC snapshots on the same port instead
  of giving up.
- The note says auto-upload stops after one hour or on unplug unless
  refreshed. [doc] Our library sends the keep-alive every 30 minutes while
  a stream runs and `03` when it stops one.
- On the shared byte stream our reader tells ADCNEW frames, binary replies
  and PDM text lines apart, drops a frame whose length or CRC is wrong and
  resyncs one byte later. [inferred]
- The CDC reader matches every binary reply to its request by id and skips
  ADCNEW frames, echoed starts, PDM text lines and replies to other ids, also
  when no ADCNEW stream was started. Stray `02` frames reached a reader that
  had started no stream while a browser streamed over WebUSB (web parity
  HIL 4). [device] (firmware 2.0.6, 2026-11-10) Why the meter sends them
  then is unknown. [inferred]

## PDM text session (protocol triggering)

The CDC port also carries the "PDM" text commands that make the meter act
as a sink and ask a charger for a voltage. [doc] [static] [device]
(firmware 2.0.6, session 2)

- Commands are lowercase ASCII, one per write. The vendor tools send no
  terminator; a trailing `\r\n` or extra bytes are tolerated because the
  firmware matches by prefix. Matching is case-sensitive and unknown text
  gets no reply. Keep at least 60 ms between commands. [static] [device]
- Replies are text lines ending in `\n` (no `\r`). Some replies embed a
  binary capability block after a tag (`pdo:`, `ufcs:`, `scp:`, `vfcp:`,
  `tfcp:`), so the stream must be read as bytes. Binary PUT_DATA replies and
  ADCNEW frames can arrive between text lines at any time. [device]
- Session: `pdm open` → `pdm mode entry` (and a version line) and the meter
  presents Rd, so VBUS comes up at 5 V. `reset` → `ok`, VBUS stays at 5 V.
  `pdm close` → `ok`, Rd is removed. A `busy` reply to `pdm open` is
  answered with `reset`. [device]; `busy` [static] [doc]
- The text session is tied to the open port: after the port is closed and
  reopened, nothing is answered until `pdm open` (and `entry <protocol>`)
  is sent again. [device]
- `entry pd` → `ok`, `cc1 attach`, then a `pdo:` block, `ready:<mV>mV,<mA>mA`,
  and, when the meter enters EPR, a second `pdo:` block and `ready:`. The
  blocks arrive unprompted. [device]
- `pdo:` block: tag, one ASCII byte (`'4'` SPR, `'9'` EPR: probably the
  highest position in use; do not depend on it), a slot count (11), that
  many u32 LE PDOs (0 = unused slot), `\n`. `pd req=<slot>` uses the slot
  position. [device]
- `pd req=<slot>` → `req:<mV>mV,<mA>mA` then `ready:<mV>mV,<mA>mA` with VBUS
  and IBUS at PS_RDY. `pd req=<slot>,volt=<mV>,cur=<mA>` requests a PPS or
  AVS level. `pd hrst` sends a Hard Reset and the charger renegotiates from
  5 V. `pdm parm` → `type=<n>,em=<n>,sink=<n>`; the default `em=2` (EPR cable
  emulation) makes the meter enter EPR by itself. [device]
- A protocol the charger lacks answers `ok` then `timeout` (UFCS: three
  `timeout` lines). [device]
- Detection: `entry bc` and `entry apple` answer `true` or `false` [doc];
  on the device `entry bc` answered only `ok` (read as unknown) and
  `entry apple` answered `fail` on a non-Apple charger (not supported).
  `entry list` (and `entry list+`, which adds VOOC and MTK PE and needs a
  load [doc]) prints `starting`, then one `<protocol>:<true|null>
  [<mV>mV,<mA>mA]` line per protocol, and then went silent for 45 s; `reset`
  ends it with `ok`. How a full list ends is not known yet. [device]
- The meter's own probing during `entry list` may raise VBUS on some
  chargers, so nothing that cannot take it belongs on the output. [inferred]
- The `ufcs:`, `scp:`, `vfcp:` and `tfcp:` block layouts come from the vendor
  app only. [static]
- A cut-short list ended on a bare `vfcp:` line [device]. We read `vfcp:`
  then `\n` as that text line only when nothing or a printable line follows;
  `scp:` / `tfcp:` then `\n` stay blocks (SCP's first data byte is its max
  power's low byte, which can be 0x0A). [inferred]
- Whose protocols these are: FCP and SCP are Huawei's, AFC Samsung's, VFCP
  vivo's, SFCP Spreadtrum's (now Unisoc) and TFCP Transsion's (Tecno, Infinix,
  itel). [doc]
- Other protocols: `entry qc|fcp|afc|sfcp|scp|vfcp|tfcp|ufcs` → `ok` then
  `ready` when the charger speaks it, followed by the protocol's capability
  block for SCP, VFCP, TFCP and UFCS. Requests: `qc 5V|9V|12V|20V`,
  `qc3 volt=<mV>` (3600-20000 mV in 200 mV steps), `qc3 inc=<n>` /
  `qc3 dec=<n>`, `fcp|afc|sfcp 5V|9V|12V`, `scp|vfcp|tfcp volt=<mV>,cur=<mA>`,
  `ufcs req=<n>,volt=<mV>,cur=<mA>` (capability n, counted from 1), and
  `ufcs cmd=<n>` (a UFCS control message). [static] [doc] Only the timeout
  answers have been seen on the device so far. `reset` is used to leave
  them; that it returns VBUS to 5 V is seen after PD [device] and assumed
  for the others. [inferred]
- Seen on the device on 2026-10-23 (firmware 2.0.6) [device]:
  - A new bulk CONNECT while a PDM session is open silences that session:
    later commands get no reply. With the bulk session connected first and
    polling, PDM and bulk work side by side.
  - The EPR `pdo:` list follows the first `ready:` by about 2.7 s; a request
    sent before it arrives is ignored. EPR needs the e-marked cable in the
    path: with the meter's plug straight in the 140 W charger only the SPR
    list came.
  - `entry list` prints a full list ending in a blank line and `done`.
    Supported protocols show what they offer instead of `true`
    (`qc2.0:5V,9V,12V`, `qc3.0:QC3+ 3.6-12V`, `ufcs:63.0W,` with indented
    `Num<n>:` lines), modes are bare lines (`Apple 2.4A`), and a `pd:` block
    lists the PDOs. A list line may start with `A` (0x41) or a block tag,
    so only a printable line up to `\n` is read as text. Cutting the list
    short with `reset` while the meter probes left every later reply one
    command late until the meter was power-cycled.
  - `entry bc` / `entry apple` answered `fail` while the list reported
    `bc1.2:true`. `entry fcp` / `entry afc` answered `ready` on chargers
    whose list said `null`, and the requests that followed got no reply or
    did not change VBUS: `ready` after an entry does not prove support.
  - macOS lists the port twice (`/dev/cu.*` and `/dev/tty.*`); the `cu.`
    one is used.
  - `pd data=` with a SOP' Discover Identity (`018F1001A800FF`, and the
    SVDM 2.0 form `018F1001A000FF`) goes out on the wire. A 240 W passive
    e-marked cable behind an Apple 140 W charger answered it with GoodCRC
    only, and the text channel printed no reply line. In the same bulk PD
    capture the charger's own SOP' query got the full ACK (VID 0x050D, PID
    0x8254, passive, 50 V, 5 A, EPR). The cable seems to answer only the
    VCONN source. [inferred] The `pd data=` receive format is still
    unconfirmed.
  - The console answer to `pdm parm` is `type=0,em=2,sink=0`; after
    `entry pd` the `pdo:` block arrives later than `ok` and `cc1 attach`.
- Verified on the device with nothing on the output: PD fixed 9/15/20/28 V,
  PPS, EPR AVS, hard reset, QC 2.0 and QC 3.0 voltage requests. Not yet
  verified: QC 3.0 steps, FCP, AFC, SCP, VFCP, TFCP, SFCP and UFCS requests.
- Our limits: a request must fit the capability block's voltage, current
  and power; VFCP's two fixed modes are checked as one range plus the power
  limit. [inferred] `qc3 inc` and every `ufcs cmd=<n>` count as above 5 V,
  since no trusted table of UFCS control numbers is at hand.

How our library sends them safely:

- Every text write passes the same frame-type guard as binary requests (the
  first byte is read as a frame type), so for example a line starting with
  `H` (0x48, SET_DATA) is refused, and so are the CDC ADCNEW types.
- Every command is classified before it is sent: read-only, 5 V or less, or
  above 5 V, using the charger's last known offers. Unknown or unparsable
  text, a request for an offer we have not seen, and a range request below
  the offer's minimum all count as above 5 V. A command above 5 V is sent
  only with an explicit confirmation made for that one command. Offers are
  forgotten when the port is reopened.
- GoodCRC is never sent: `pd cmd=1` and a `pd data` GoodCRC are refused in
  any spelling (leading zeros, `0x`, either hex case), and a `pd cmd`/
  `pd data` line that cannot be read is refused too. PD role swaps (DR,
  PR, VCONN and FR_Swap) count as above 5 V. [inferred]
- `pdm close` is always sent before the port is released.
- The way back to 5 V before `pdm close`: `pd req=1`; if that fails, `pd
  hrst` is written and its new offers are not waited for, since nothing
  reads them before the close. After another protocol was entered since PD,
  `pd req=1` gets `req error 252` and `pd hrst` gets no answer at all
  [device] (2026-11-06: nothing for 3 s); waiting for the offers there would
  outlast an app's quit wait. A Hard Reset ends any PD contract at 5 V on
  its own [inferred].
- Out of sync: a lagging meter was seen answering each command with the
  previous command's reply [device] (2026-10-23). A line that only another
  command gets (`pdm mode entry`, `type=`, `req:` / `req error`, a bare `ok`
  to `pdm open` / `pdm parm`) latches the session: every later command is
  refused until it is reopened. A late `ver<n>` after `pdm mode entry` is
  not foreign; an unprompted `req:` is, on purpose (fail-closed). [inferred]
- The way back to 5 V stays open when latched: only `pd hrst`, `pd req=1`
  and `reset` may be written, blind (a short settle, no reply read or
  trusted), then `pdm close`. VBUS is reported as not confirmed. [inferred]
- After an `entry list` cut short by `reset`, a read-only `pdm parm` must get
  its own `type=...` reply; anything else latches the session [device]. List
  lines are checked for foreign replies as they arrive.
- Known limits: a stale reply that starts with the awaited prefix cannot be
  told apart, e.g. a late `fail` from `entry bc` answering `entry apple`, or
  an unprompted `ready:` answering a legacy request. [inferred]

## PD capture

- Start: `10 id 02 00` (mode 1 = PD) or modes 2..5 for UFCS; poll
  `0C id 20 00` (PD) or `0C id 80 00` (UFCS) every 5-50 ms; stop with
  `11 id 00 00`. [static]
- [device] On firmware 2.0.6, 0x10 and 0x11 are REJECTed at auth level 0 and
  ACCEPTed at level 1. Polling PD_PACKET works at level 0 and returns the
  12-byte status. Prior art said capture works without auth; device overrides.
- [device] Records arrive without 0x10 too: polling PD_PACKET at level 0
  returned the PD traffic the meter itself took part in (session 2, over
  CDC). A section carries at most about 320 bytes; older records stay
  queued and come with the next polls, so poll fast (every 5 ms) or until a
  poll returns only the status block.
- Capturing a negotiation that passes through the meter (charger on the
  input, sink on the output) with 0x10 started is not yet checked. [inferred]
- An open serial `pdm open` session reportedly holds the PD engine, so bulk
  PD queries get REJECT until `pdm close`. [inferred] (prior art)

Status header (12 bytes, always first in the PD_PACKET and QC_PACKET sections):

| off | type | field | scale | tag |
|---|---|---|---|---|
| 0 | u32 | timestamp | ms | [static] [device] |
| 4 | u16 | VBUS | mV | [static] [device]; unit [inferred] |
| 6 | i16 | IBUS, signed | mA | [static]; unit [inferred] |
| 8 | u16 | CC1 (UFCS: D+) | mV | [static] [device]; unit [inferred] |
| 10 | u16 | CC2 (UFCS: D-) | mV | [static] [device]; unit [inferred] |

Records follow, each starting with a flag / length byte `b0`: [static]

| b0 | record length (incl. b0) | kind | tag |
|---|---|---|---|
| bit 7 set | `(b0 AND 0x3F) + 1` | PD message | [static] [device] |
| bit 7 clear, bit 5 set | `(b0 AND 0x1F) + 1 + u16 at record offset 6` | long (extended) PD message | [static] |
| bit 7 clear, bit 5 clear | `(b0 AND 0x1F) + 1` | event | [static] [device] |

- Bit 6 of `b0` marks a record the meter sent itself: its own requests,
  GoodCRCs and resets, as opposed to traffic from the line. [device]
- Bit 7 wins over bit 5: `0xA3` is a 36-byte PD message, not a long one.
  [device]
- A record whose length runs past the end of the section is skipped and
  counted, and parsing of that section stops there; a record too short for
  its kind is skipped and parsing goes on. No long record (bit 5) has been
  seen on the device; EPR_Source_Capabilities arrived chunked. [device]

Record body:

| off | type | field | tag |
|---|---|---|---|
| +0 | u8 | `b0` | [static] |
| +1 | u32 | timestamp, ms; same clock as the status block. Our library reports it as ms since the capture start, never going backwards when the meter clock restarts | [static] [device] |
| +5 | u8 | PD: SOP type (low 3 bits: 0 SOP, 1 SOP', 2 SOP'', 3 SOP'_Debug, 4 SOP''_Debug); event: code in the low nibble, parameter in the high nibble | [static] |
| +6 | u16 | PD: message header (long messages: extra length here, header at +8) | [static] |
| +8 | u32 x n | PD data objects, decoded per USB PD r3.2 | [static] |

- A normal PD message on the wire is `(b0 AND 0x3F) - 5` bytes; records carry
  no CRC. [static] [inferred] (prior art)
- Event codes: 0 none, 1 attach (parameter 1 = CC1, 2 = CC2), 2 detach,
  3 bad message id, 4 hard reset, 5 cable reset, 6 receive error, 7 monitor
  type, 8 big message. [static]
- Idle QC_PACKET adds 8 constant bytes of unknown meaning after the status.
  [device]

## Firmware container

Firmware for the meter ships as an encrypted container file (`.mencrypt`) from
the vendor's download page. This library only reads its header and passes the
payload on unchanged; it never decrypts it and never ships firmware files. The
layout is a Qt data stream, big-endian. [static]

| part | encoding | content | tag |
|---|---|---|---|
| count | u32 | number of header strings, 10 | [static] |
| strings 0..9 | each a u32 byte length, then UTF-16BE code units; length 0xFFFFFFFF means a null string | magic `Firmware file`, vendor, container version, model, firmware version, date, CRC-32 as 8 hex digits, size in decimal, release notes (Chinese), release notes (English) | [static] |
| payload | u32 byte length, then the bytes | the encrypted image, at least `size` bytes long; the vendor's 2.0.7 file is 16 bytes longer than `size` (an IV or padding) | [static]; the extra bytes [inferred] |

- The CRC and size describe the decrypted image, which the meter checks
  after a download; they do not match the stored bytes. [static] [inferred]
- We refuse a file with the wrong magic, a truncated header or payload, a
  payload shorter than `size`, a string count other than 10, an unreadable CRC
  or size, or a model that differs from the meter, before any device command
  is sent. [static]

## Firmware download

The application firmware is updated from the bootloader, in this order. Every
step follows the vendor app. The switch, connect and check steps have been seen
on a KM003C running 2.0.6; the rest is not confirmed on our meter yet. [static]

| step | host sends | expects | on failure (vendor code) | tag |
|---|---|---|---|---|
| switch | in application mode: a session first (CONNECT, the UID read, 0x4C at level 1), then JUMP_DFU `09 id 00 00`, write only; one 500 ms read records any reply; then ask for a replug if the meter does not restart by itself, and wait up to 120 s for bootloader mode | a device in bootloader mode | a failed authentication stops before JUMP_DFU; otherwise stop and hold Back while plugging the meter in | [static] (the vendor session); application 2.0.6 answers a cold JUMP_DFU, sent without that session, with REJECT `06 01 00 00` [device] |
| connect | CONNECT `02 id 00 00` (1000 ms); if it gets no reply, clear the halt, drain, and send one more | ACCEPT | Read (−108) | [static]; the bootloader leaves the first CONNECT unanswered and ACCEPTs the second [device] |
| check | HEAD `40 id 00 01` + 16 zero bytes | type 0x40 (the extend bit may be set), the request id echoed, field 0 | Product (−100), WorkMode (−111) | [static]; bootloader reply `c0 03 01 01 00 00 00 00 00 00 00 00 ff ff ff ff 00 00 00 00` to HEAD id 3 [device] |
| descriptor | `42 id 00 04` + 64 bytes: start 0x4000, end = start + size, size, CRC, model, version, date, a random nonce | no reply: the 20 ms read times out while the meter erases; an ACCEPT echoing the descriptor id means the erase is done | Write (−107) for any other reply | [static]; the ACCEPT [device] |
| erase wait | N−1 reads of 10 ms (N = whole 4080-byte blocks of the payload), then one of 1000 ms | timeouts, then ACCEPT; an ACCEPT echoing the descriptor id ends the wait early | Erase (−105) for any other reply | [static]; the bootloader ACKed the descriptor with `05 03 00 00` during the 10 ms reads [device]; which length N counts is [inferred] |
| data | the stored payload, unchanged, in raw 4080-byte bulk writes and then the remainder; a zero-length packet after a write that is a multiple of 64 bytes | SYNC `01` after each write | Download (−106) | [static] |
| verify | read for 1000 ms | FINISHED `07` | Verify (−103) | [static] |
| return | JUMP_APROM `08 id 00 00`, write only; one 500 ms read records any reply; ask for a replug and wait up to 120 s for application mode; read the info block `0x4420` | the new version | ask for a power cycle if the meter stays in its bootloader | [static] [inferred]; a plain replug leaves the bootloader for the application [device] |

- The bootloader lives below 0x4000, and open-powerz never sends a write
  there: the descriptor's start is always 0x4000 and `FlashGuard` refuses
  anything else [static]. The field run on bootloader 2.1 fits that layout:
  one meter took a whole image written from 0x4000 [device]. That bootloader
  2.1 always keeps it is [inferred], expected but not verified.
- There is no automatic retry. After a failure the meter stays in its boot
  loader; the update can be run again from there. [static]
- Once the descriptor is ACKed the bootloader is in its download phase: it
  takes every later frame as payload and answers it with SYNC `01`. After a
  flash that stopped there, send nothing; unplug the meter and plug it back
  in (holding Back if the application is intact) to restart the bootloader
  before probing or flashing again. [device] (the SYNC replies) [inferred]
  (the power cycle resets it)
- The bootloader's screen tells the two cases apart: "firmware details"
  when a valid application is present, a blank screen with a blinking green
  bar when there is none (after an erase). On bootloader 2.5 both enumerate with the
  interface string `BOOT`; on bootloader 2.1 the vendor interface's string is
  `POWER-Z KM003C` (string 4), while its string 2 is still `BOOT\0` (see Device mode). [device]
- Write-capable frames (JUMP_DFU, JUMP_APROM, the descriptor and the raw
  payload writes) can only be sent through the flash path. It needs a
  `FlashAck` marker, which the CLI creates only after `--i-understand`; the
  marker prevents accidental use, it is not a capability against a determined
  caller. The flash path runs every frame through its own strict guard: only
  CONNECT, HEAD, the UID read and a level-1 0x4C authentication (the session
  before JUMP_DFU), the two jumps, a descriptor with start 0x4000 and an end
  inside the application area, the payload writes after that descriptor, and
  the `0x4420` info read pass it. Each payload write is at most 4080 bytes,
  the writes after one descriptor total at most its size plus 4080 bytes, and
  JUMP_APROM or a new CONNECT ends that allowance. Everything else is refused
  before it is written.
- `powerz firmware jump` sends only the switch or return step on its own,
  through the same guard: from application mode CONNECT, the UID read, the
  level-1 authentication and one JUMP_DFU; from bootloader mode one
  JUMP_APROM and nothing else (no HEAD or info read either way). It reports
  the meter's reply to the jump, asks for a replug if the meter does not
  restart by itself, waits up to 120 s and reports the mode the meter comes
  back in. [static] [inferred]
- `powerz firmware probe` stops at the first SYNC reply to CONNECT or HEAD:
  that is a bootloader left in its download phase, so it sends nothing more
  and asks for a power cycle holding Back. [device]
- In bootloader mode the meter keeps its USB vendor and product IDs
  (0x5FC9 / 0x0063) and its product string. On bootloader 2.5 interface 0
  (vendor 0xFF) and the CDC interface report `BOOT` instead of `APP`; the 2.1
  bootloader has one vendor interface named `POWER-Z KM003C` and no CDC.
  Neither has a HID interface. [device]

## Startup logo

The meter can show a custom image at power-on. This section covers mostly the
image format: how a picture becomes the byte blob the meter stores. How the
blob is sent to the meter is described separately (see Never-send commands,
Startup logo paths). The image-format facts come from static analysis of the
vendor app.

The write that follows an upload or Remove, SET_DATA 0x48 attribute 0x1C, sets
the startup duration, the time the startup screen (and so the logo) shows:
value 2 sets it to 3 s and value 0 turns the startup screen off. It lands in
bits 14..15 of the settings word at 0x00 (see SETTINGS). [device] (2026-11-06,
firmware 2.0.7, M7C stages 2 and 3)

After a 0x1C write the meter changes those bits but keeps the old block A
check value (the CRC A at 0x5C), so every SETTINGS reply after it fails the
block A check: the block is stale. A save in the meter's own menu (Settings,
startup logo duration, pick a value, save) writes the block again with a valid
CRC A, and the calibration bytes 0x1C..0x5B stay as they were. Until that save
our library treats the block as unreadable: it decodes no field, refuses every
settings write and every logo write, and asks for the menu save. Nothing we
send repairs the block. A replug while the block is stale was never tried, so
nothing relies on one. [device] (2026-11-06)

### Scaling

- There are two modes: opaque, and alpha (with transparency). The box limit is 240 px per side in opaque mode and 200 px per side in alpha mode. [static]
- Each source side is first clamped to the range 48..limit, giving a target box; the picture is then scaled into that box with its aspect ratio kept, so small pictures are scaled up and large ones down. [static]
- Because the aspect ratio is kept, one side can end up below 48 (a 1000×100 picture becomes 240×24); our preview warns when that happens. [static]
- An odd width is rounded down to the next even width by a second rescale (aspect kept, so the height may move by one). [static] The even width keeps every RGB565 row a multiple of 4 bytes. [inferred]
- The limits depend only on the mode, not on the model (KM002C or KM003C). [static] Whether the KM002C screen needs other limits is untested. [inferred]

### Blob layout

| offset | size | field | tag |
|---|---|---|---|
| 0x00 | u32 | info word | [static] |
| 0x04 | u32 | pixel byte count, `2·w·h` (opaque) or `3·w·h` (alpha) | [static] |
| 0x08 | u32 | zero | [static] |
| 0x0C | u32 | the info word again | [static] |
| 0x10 | … | pixel rows, top row first, each row left to right, no row padding | [static] |

### Info word

| bits | meaning | tag |
|---|---|---|
| 0–4 | pixel format code: 4 = RGB565 (opaque), 5 = RGB565 plus alpha | [static]; reading it as one 5-bit field [inferred] |
| 5–9 | always zero | [static] |
| 10–20 | width (11 bits) | [static] |
| 21–31 | height (11 bits) | [static] |

- Opaque 240×135 gives info word 0x10E3C004 and a 64 816-byte blob. [static]
- Alpha 200×200 gives info word 0x19032005 and a 120 016-byte blob, the largest possible. [static]
- Opaque 48×48 gives info word 0x0600C004 and a 4 624-byte blob. [static]

### Pixel formats

- Format 4 (RGB565): 2 bytes per pixel, a little-endian u16 with red in bits 11–15, green in bits 5–10 and blue in bits 0–4. [static]
- Format 5 (alpha): 3 bytes per pixel, the same little-endian RGB565 u16 followed by one alpha byte (0 transparent, 255 opaque). [static]
- In alpha mode the vendor's colour values are usually premultiplied by alpha, and how the firmware blends them is unknown; pixels with alpha 0 or 255 look the same either way. [inferred]
- We convert every source picture to 8-bit RGBA ourselves before encoding, so palette images get a correct alpha byte. [inferred]

### Raw .bin files

- A `.bin` logo file is the info word followed directly by the pixel bytes, i.e. the blob from offset 0x0C onward, without the 12-byte prefix. [static]
- The vendor app accepts only format codes 4 and 5 in a `.bin` and runs the pixels through the same scaling and encoding as any other picture. [static]

### Padding

- We pad the blob with 0xFF bytes to a multiple of 256 bytes before writing it; the header's pixel byte count stays the exact, unpadded value (the 48×48 opaque blob pads to 4 864 bytes). [inferred]
- The firmware is expected to ignore the pad bytes, since the header count gives the true length. [inferred]

## Never-send commands

Our library refuses to send these requests, so a bug or a CLI typo cannot
brick, decalibrate or reboot a device. Three checks run before any byte
reaches the meter: the transport-layer guard refuses the seven frame types, the
session refuses memory reads outside the four known blocks, the offline
record window and the logo read window, and the HID transport sends only the ADC snapshot. [device] [static] The one exception
is the firmware flash path, which may send JUMP_DFU, JUMP_APROM and the 0x42
descriptor under its own stricter guard (see Firmware download). The one
memory-read exception is an offline record: the window `0x98100000 + offset`,
`points x 16` bytes, computed from an entry of the last record list,
bounded by the record area and read in chunks of at most 256 bytes that all
lie inside it (see Offline records). [inferred] Two narrow write paths
exist: SET_DATA (0x48) with attribute 0x28 only, sent by the record delete
(see Deleting records), and the settings write (type 0x0A) with the keys of
Settings write only (see Settings write). Every other SET_DATA attribute
and every other 0x0A key, factory reset (key 0x08) included, is refused.
The startup logo adds three more narrow paths, listed below. RESET is never
sent on any path, and no memory write is sent outside the logo chunk path.
[static]

Startup logo paths (see Startup logo). Each has its own check in our library,
and everything else on 0x4A and 0x48 stays refused. [inferred]

- Logo chunk write (0x4A): the only memory write we send. The check runs on
  the plaintext chunk, before it is encrypted with AES-128-ECB under key slot
  0. A chunk is 256 bytes at `0x300000 + 256·k`, or 16 bytes, and must lie
  wholly inside the logo region 0x300000..0x31D4FF (end 0x31D500, exclusive).
  A 16-byte chunk is allowed only as sixteen 0xFF bytes at 0x300000 (Remove).
  The first 256-byte chunk, at 0x300000, must start with a valid logo blob
  header (see Blob layout). Every other address, length or content is refused.
  [inferred] The frame is the vendor's: main header with bit 16 (encrypted
  payload) set and `obj` = chunk length + 16, then a 16-byte block header
  {flash address, `len2` = chunk length, 0xFFFFFFFF, CRC-32 of the first 12
  bytes}, then the chunk data, both encrypted. [static] That the firmware
  erases on write and ignores the 0xFF pad after the blob is [inferred].
- Startup duration (SET_DATA 0x48, attribute 0x1C): a 4-byte u32 whose value
  is 0 or 2 only; any other value or size is refused. [static] The vendor sends
  2 after a successful upload and 0 after Remove. [static] The value is the
  startup duration code (bits 14..15 of the SETTINGS word at 0x00): 2 sets
  3 s, 0 turns the startup screen off. [device] (2026-11-06) The meter leaves
  block A's old CRC in place after this write, so the SETTINGS block reads as
  stale until a save in the meter's menu; see Startup logo. [device]
- Logo read (0x44): reads in the window 0x98300000..0x9831FFFF only, at most
  256 bytes each and wholly inside the window; it changes nothing on the meter.
  [inferred] That this window maps the logo region of the flash, as
  `0x98000000 + offset` does for offline records, is [inferred].

| request | why | tag |
|---|---|---|
| type 0x04 RESET | resets the device; unneeded | [doc] |
| type 0x08 JUMP_APROM | leaves firmware-update mode | [doc] [static] |
| type 0x09 JUMP_DFU | enters firmware-update mode | [doc] [static] |
| type 0x42 | firmware download descriptor (starts an erase) | [static] |
| type 0x48 SET_DATA, any attribute other than 0x28 from the delete path or 0x1C from the logo path | writes settings and calibration | [static] |
| type 0x0A with a key outside Settings write, or from any path but the settings write | factory reset and unknown settings | [static] |
| type 0x4A, any frame other than a checked logo chunk | memory / SPI-flash write | [static] |
| memory read (0x44) at any address other than `0x420`, `0x4420`, `0x03000C00`, `0x40010450`, the offline record window of a listed entry, or the logo read window | other addresses reportedly crash the meter | [inferred] (prior art) [device] |
| any HID request other than the ADC snapshot (GET_DATA mask 0x001) | replies over 64 bytes hang and reboot the meter; control commands are ignored | [device] (firmware 2.0.6) |

HEAD (0x40) is not on this list: it only reads a status word, so the
guard lets it through. [static]

PDM text commands go through the same guard, and a request that could raise
VBUS above 5 V needs a per-command confirmation (see PDM text session).

Separate from the guard, one rule applies on CDC: there SYNC / CONNECT /
DISCONNECT (0x01..0x03) start, keep alive or stop the ADCNEW stream. [device]
(firmware 2.0.6) So the CDC transport refuses these types as binary requests
and as PDM text; only the dedicated ADCNEW requests (start, keep-alive, stop)
write them, and only on CDC. On bulk and HID those requests are refused
without writing.

Outside the guard, one USB-level operation is safe and allowed: clearing an
endpoint halt. It is the standard USB control request CLEAR_FEATURE with
selector ENDPOINT_HALT, handled by the USB stack rather than the meter's
command set, and it resets the endpoint's data toggle. [static] We use it on
both bulk endpoints (0x01 OUT, 0x81 IN) only during connect recovery (see
Session flow and errors), when a stale DISCONNECT (`03 xx 00 00`, carrying a
device-side id unrelated to our previous session) may sit in bulk IN at open
[device] and CONNECT gets no ACCEPT within 500 ms. That it clears the stall
without side effects on the meter is [inferred] until confirmed on the device.
