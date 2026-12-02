//! Running a parsed command line against real devices: discovery, device
//! selection, opening the chosen pipe, Ctrl-C and exit codes.

use std::io::{IsTerminal, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use powerz_protocol::decode::AdcSnapshot;
use powerz_protocol::firmware::DeviceMode;
use powerz_protocol::firmware::container::read_container_file;
use powerz_protocol::firmware::flash::{FlashAck, FlashTransport, JumpTarget, Meter, MeterOpener};
use powerz_protocol::frame;
use powerz_protocol::pdm::detect::{Hint, hint as dpdm_hint, hint_from_volts};
use powerz_protocol::pdm::legacy::{LegacyProtocol, Request as LegacyRequest};
use powerz_protocol::pdm::{self, FixedProtocol, PdmSession};
use powerz_protocol::session::{Clock, ProbeFrame, ProbePipe, ProbeVariant, Session, SystemClock};
use powerz_protocol::transport::bulk::{BulkFlashOpener, BulkTransport};
use powerz_protocol::transport::cdc::CdcTransport;
use powerz_protocol::transport::discovery::{
    DeviceEntry, InterfaceEndpoints, Model, PID_KM003C, StringDescriptor, UsbDetails, UsbIdentity,
};
use powerz_protocol::transport::guard::GuardedTransport;
use powerz_protocol::transport::hid::HidTransport;
use powerz_protocol::transport::{self, Transport};
use powerz_sim::{
    FaultPlan, FlashFault, LogoFault, PdScenario, Persona, SIM_SERIAL, Scenario, SimCable,
    SimCharger, SimClock, SimDevice, SimMeter, SimPdm,
};

use crate::args::{
    Cli, Command, FirmwareAction, FixedAction, JumpTo, LimitsAction, LogoAction, PdAction,
    PdDecode, Qc3Action, QcAction, RecordsAction, RequestFlags, SettingsAction, TransportKind,
    TriggerProtocol, UfcsAction, WatchSource, needs_connect, rate_from_sps, validate,
};
use crate::commands::{
    DeleteOptions, DetectOptions, FLASH_RISK, JUMP_RISK, LOGO_REMOVE_RISK, LOGO_WRITE_RISK,
    LegacyRequestOptions, LogoConfirm, LogoSource, LogoWriteOptions, PdRequestOptions,
    PdSendOptions, PdSettingsChange, RecordSelection, SettingsOutput, StreamOptions, WatchOptions,
    console, detect, firmware_flash, firmware_info, firmware_jump, firmware_probe_detailed,
    firmware_probe_unavailable, info_with, inspect_flash_file, list_with, logo_dump,
    logo_dump_check, logo_preview, logo_read, logo_remove, logo_write, pd, pd_decode, pd_save,
    pd_send, read, records_delete, records_get, records_list, select_device, select_device_with,
    settings, settings_set, stream, stream_cdc, trigger_legacy_list, trigger_legacy_request,
    trigger_pd_list, trigger_pd_request, trigger_pd_reset, trigger_pd_settings, watch, watch_cdc,
};
use crate::error::CliError;
use crate::trace::{TracePort, TraceTransport, TracedOpener};

/// Run the parsed command line against real devices; returns the exit code.
pub fn run(cli: Cli) -> i32 {
    match try_run(&cli) {
        Ok(()) | Err(CliError::OutputClosed) => 0,
        Err(e) => {
            eprintln!("powerz: {e}");
            e.exit_code()
        }
    }
}

/// Start of the simulated clock (`POWERZ_SIM_CLOCK=fake`):
/// 2026-01-01T00:00:00Z, so fake-clock output is deterministic.
const FAKE_CLOCK_EPOCH_MS: u64 = 1_767_225_600_000;

/// The demo device as a `list` entry (bus `demo`, address 0).
fn demo_entry() -> DeviceEntry {
    DeviceEntry {
        model: Model::Km003c,
        pid: PID_KM003C,
        serial: Some(sim_serial()),
        product: Some("POWER-Z KM003C".to_owned()),
        interface_string: Some("APP".to_owned()),
        vendor_subclass: None,
        has_hid: true,
        bus: "demo".to_string(),
        address: 0,
    }
}

/// Validate, discover, select the meter, open the chosen pipe and dispatch.
fn try_run(cli: &Cli) -> Result<(), CliError> {
    if let Some(d) = &cli.pd_file.decode {
        return decode_file(d);
    }
    if let Command::Firmware {
        action: FirmwareAction::Info { json, file },
    } = &cli.command
    {
        // Reads a local file; no device is opened, whatever `--transport` says.
        return firmware_info_file(file, *json);
    }
    if let Command::Logo {
        action:
            LogoAction::Preview {
                file,
                builtin,
                alpha,
                output,
            },
    } = &cli.command
    {
        // Reads a local file or a built-in logo; no device is opened,
        // whatever `--transport` says.
        let source = LogoSource::from_args(file.as_deref(), *builtin, "preview")?;
        return logo_preview(
            source,
            *alpha,
            output.as_deref(),
            &mut std::io::stdout().lock(),
            &mut std::io::stderr().lock(),
        );
    }
    // A logo write or remove without --i-understand opens no meter.
    match &cli.command {
        Command::Logo {
            action:
                LogoAction::Write {
                    i_understand: false,
                    ..
                },
        } => return Err(CliError::Usage(LOGO_WRITE_RISK.into())),
        Command::Logo {
            action:
                LogoAction::Remove {
                    i_understand: false,
                    ..
                },
        } => return Err(CliError::Usage(LOGO_REMOVE_RISK.into())),
        // A dump outside the logo window opens no meter.
        Command::Logo {
            action: LogoAction::Read {
                dump: Some(span), ..
            },
        } => logo_dump_check(span)?,
        _ => {}
    }
    if let Command::Firmware {
        action:
            FirmwareAction::Flash {
                file,
                i_understand,
                experimental_old_bootloader,
            },
    } = &cli.command
    {
        return flash_file(cli, file, *i_understand, *experimental_old_bootloader);
    }
    if let Command::Firmware {
        action: FirmwareAction::Jump { to, i_understand },
    } = &cli.command
    {
        return jump_mode(cli, *to, *i_understand);
    }
    validate(cli)?;
    if let Command::List {
        json,
        include_demo,
        hide_serial,
    } = cli.command
    {
        let mut devices = if include_demo {
            // The demo device is listed even where USB discovery fails.
            transport::discovery::list_devices().unwrap_or_default()
        } else {
            transport::discovery::list_devices()?
        };
        if include_demo {
            devices.push(demo_entry());
        }
        return list_with(
            &devices,
            json,
            hide_serial,
            &mut std::io::stdout().lock(),
            &mut std::io::stderr().lock(),
        );
    }
    if cli.pd_file.send.is_some()
        || matches!(
            cli.command,
            Command::Trigger { .. } | Command::Detect { .. } | Command::Console { .. }
        )
    {
        return run_pdm(cli);
    }
    if let Command::Firmware {
        action: FirmwareAction::Probe { json },
    } = cli.command
    {
        // The probe owns its exchange: no pre-dispatch CONNECT.
        return if cli.transport == TransportKind::Sim {
            probe_sim(cli, json)
        } else {
            probe_meter(cli, json)
        };
    }
    if cli.transport == TransportKind::Sim {
        return run_sim(cli);
    }
    let devices = transport::discovery::list_devices()?;
    let device = select_device_with(&devices, cli.device.as_deref(), cli.command.hides_serial())?;
    let mode = device.mode();
    if cli.command.needs_cdc() {
        // The ADCNEW stream and the settings write live on the CDC port,
        // whatever --transport says.
        return with_transport(cli, mode, open_cdc(device)?);
    }
    match cli.transport {
        TransportKind::Sim => unreachable!("the simulator is handled above"),
        TransportKind::Bulk => with_transport(cli, mode, BulkTransport::open(device)?),
        TransportKind::Cdc => with_transport(cli, mode, open_cdc(device)?),
        TransportKind::Hid => {
            with_transport(cli, mode, HidTransport::open(device.serial.as_deref())?)
        }
    }
}

/// `firmware probe` on a real meter: read its USB identity from the OS
/// device list (nothing opened), then each interface's endpoints by opening
/// the device without claiming it, print them, then open the vendor bulk
/// pipe and send only CONNECT and HEAD. Endpoints that cannot be read are
/// printed as unavailable; the probe goes on. Without a vendor-class
/// interface (as a bootloader may have `[unknown]`) nothing is sent.
fn probe_meter(cli: &Cli, json: bool) -> Result<(), CliError> {
    let devices = transport::discovery::list_devices()?;
    let device = select_device(&devices, cli.device.as_deref())?;
    let identity = transport::discovery::usb_identity(device)?
        .ok_or_else(|| CliError::NoDevice("the meter is no longer attached".into()))?;
    let mut out = std::io::stdout().lock();
    if identity.vendor_interface().is_none() {
        return firmware_probe_unavailable(&identity, json, &mut out, &mut std::io::stderr());
    }
    let details = UsbDetails {
        interfaces: endpoints_or_unavailable(
            transport::discovery::usb_endpoints(device),
            &mut std::io::stderr(),
        ),
        strings: strings_or_unavailable(transport::discovery::usb_strings(device)),
    };
    let pipe = LazyBulk {
        device: device.clone(),
        open: None,
    };
    run_probe(cli, &identity, &details, pipe, SystemClock, json)
}

/// The endpoints `read` gave, or none, after saying on `err` that they are
/// unavailable and why.
fn endpoints_or_unavailable(
    read: Result<Vec<InterfaceEndpoints>, transport::Error>,
    err: &mut dyn Write,
) -> Vec<InterfaceEndpoints> {
    read.unwrap_or_else(|e| {
        // Best effort: a failed stderr write must not stop the probe.
        let _ = writeln!(err, "endpoints: (unavailable: {e})");
        Vec::new()
    })
}

/// Strings 1 to 4 as read, or each one unavailable with the reason the
/// meter could not be opened to read them (FR QF92WX, AC .2).
fn strings_or_unavailable(
    read: Result<Vec<(u8, StringDescriptor)>, transport::Error>,
) -> Vec<(u8, StringDescriptor)> {
    read.unwrap_or_else(|e| {
        (1..=4)
            .map(|i| (i, StringDescriptor::Unavailable(e.to_string())))
            .collect()
    })
}

/// `firmware probe` on the demo device; `POWERZ_SIM_MODE` picks its mode.
fn probe_sim(cli: &Cli, json: bool) -> Result<(), CliError> {
    select_demo(cli)?;
    let mode = sim_mode()?;
    let own_ids = sim_own_reply_ids();
    let faults = sim_faults()?;
    let configure = |sim: SimDevice| -> Result<SimDevice, CliError> {
        let sim = sim_firmware_knobs(sim)?.with_mode(mode).with_faults(faults);
        Ok(if own_ids {
            sim.with_own_reply_ids()
        } else {
            sim
        })
    };
    if fake_sim_clock() {
        let clock = SimClock::new(FAKE_CLOCK_EPOCH_MS);
        let sim = configure(sim_device_clock(Persona::Bulk, cli.scenario, clock.clone()))?;
        let (identity, details) = (sim.usb_identity(), sim.usb_details());
        run_probe(cli, &identity, &details, sim, clock, json)
    } else {
        let sim = configure(sim_device(Persona::Bulk, cli.scenario))?;
        let (identity, details) = (sim.usb_identity(), sim.usb_details());
        run_probe(cli, &identity, &details, sim, SystemClock, json)
    }
}

/// Run [`firmware_probe_detailed`] over `t` (wrapped for `--trace` if
/// asked) on a fresh, unconnected session.
fn run_probe<T: ProbePipe, C: Clock>(
    cli: &Cli,
    identity: &UsbIdentity,
    details: &UsbDetails,
    t: T,
    clock: C,
    json: bool,
) -> Result<(), CliError> {
    let mut out = std::io::stdout().lock();
    if cli.trace {
        let t = TraceTransport::new(t, std::io::stderr());
        firmware_probe_detailed(
            &mut Session::with_clock(t, clock),
            identity,
            details,
            json,
            &mut out,
        )
    } else {
        firmware_probe_detailed(
            &mut Session::with_clock(t, clock),
            identity,
            details,
            json,
            &mut out,
        )
    }
}

/// The vendor bulk pipe of `device`, opened on its first transfer, so the
/// probe prints the identity before the device is claimed.
struct LazyBulk {
    device: DeviceEntry,
    open: Option<GuardedTransport<BulkTransport>>,
}

impl LazyBulk {
    fn pipe(&mut self) -> Result<&mut GuardedTransport<BulkTransport>, transport::Error> {
        match &mut self.open {
            Some(pipe) => Ok(pipe),
            open @ None => Ok(open.insert(BulkTransport::open(&self.device)?)),
        }
    }
}

impl Transport for LazyBulk {
    fn transact(&mut self, request: &[u8], timeout: Duration) -> Result<Vec<u8>, transport::Error> {
        self.pipe()?.transact(request, timeout)
    }

    fn last_timeout_direction(&self) -> Option<transport::TimeoutDirection> {
        self.open.as_ref()?.last_timeout_direction()
    }

    fn read(&mut self, timeout: Duration) -> Result<Vec<u8>, transport::Error> {
        self.pipe()?.read(timeout)
    }

    fn transact_record_table(
        &mut self,
        request: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, transport::Error> {
        self.pipe()?.transact_record_table(request, timeout)
    }

    fn transact_settings(
        &mut self,
        request: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, transport::Error> {
        self.pipe()?.transact_settings(request, timeout)
    }

    fn transact_logo_chunk(
        &mut self,
        plain: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, transport::Error> {
        self.pipe()?.transact_logo_chunk(plain, timeout)
    }

    fn transact_logo_flag(
        &mut self,
        frame: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, transport::Error> {
        self.pipe()?.transact_logo_flag(frame, timeout)
    }

    fn recover(&mut self) -> Result<(), transport::Error> {
        self.pipe()?.recover()
    }
}

/// The read-only probe variants on the real pipe (FR QF92WX, AC .4): the
/// standard pipe is released first, so each variant claims the vendor
/// interface afresh `[inferred]`.
impl ProbePipe for LazyBulk {
    fn probe_variant(
        &mut self,
        variant: ProbeVariant,
        frame: &ProbeFrame,
        timeout: Duration,
    ) -> Result<Vec<u8>, transport::Error> {
        self.open = None;
        transport::bulk::probe_variant(&self.device, variant, frame, timeout)
    }
}

/// Honour `POWERZ_SIM_MODE` (test-only, read by `firmware probe`, `flash`
/// and `jump` with `--transport sim` alone): `bootloader` runs the
/// simulated meter's bootloader, `application` (or unset) its application
/// firmware.
fn sim_mode() -> Result<DeviceMode, CliError> {
    match std::env::var("POWERZ_SIM_MODE").as_deref() {
        Err(_) | Ok("application") => Ok(DeviceMode::Application),
        Ok("bootloader") => Ok(DeviceMode::Bootloader),
        Ok("legacy-bootloader" | "legacy-bootloader-own-ids") => Ok(DeviceMode::LegacyBootloader),
        Ok(other) => Err(CliError::Usage(format!(
            "invalid POWERZ_SIM_MODE {other:?}: expected application, bootloader, legacy-bootloader or legacy-bootloader-own-ids"
        ))),
    }
}

/// Whether `POWERZ_SIM_MODE` is `legacy-bootloader-own-ids` (test-only):
/// the old bootloader that numbers its own replies (FR XW4QQN).
fn sim_own_reply_ids() -> bool {
    std::env::var("POWERZ_SIM_MODE").as_deref() == Ok("legacy-bootloader-own-ids")
}

/// The meter's CDC pipe, found by its USB serial number.
fn open_cdc(device: &DeviceEntry) -> Result<impl Transport, CliError> {
    let serial = device.serial.as_deref().ok_or_else(|| {
        CliError::NoDevice("the meter reports no serial number; cannot find its CDC port".into())
    })?;
    Ok(CdcTransport::open(serial)?)
}

/// `pd decode FILE`: decode a saved pdcap file; no device is opened.
fn decode_file(d: &PdDecode) -> Result<(), CliError> {
    let name = d.file.display().to_string();
    let file = std::fs::File::open(&d.file)
        .map_err(|e| CliError::Usage(format!("cannot open {name}: {e}")))?;
    pd_decode(
        std::io::BufReader::new(file),
        &name,
        d.json,
        &mut std::io::stdout().lock(),
    )
}

/// `firmware info FILE`: print a firmware container's metadata; no device
/// is opened.
fn firmware_info_file(file: &std::path::Path, json: bool) -> Result<(), CliError> {
    let name = file.display().to_string();
    let bytes = read_container_file(file).map_err(|e| CliError::Usage(e.to_string()))?;
    firmware_info(&bytes, &name, json, &mut std::io::stdout().lock())
}

/// `firmware flash FILE`: check the acknowledgement and inspect the file
/// before any device is chosen or opened, then flash the meter (or, with
/// `--transport sim`, the simulated one).
fn flash_file(
    cli: &Cli,
    file: &std::path::Path,
    i_understand: bool,
    old_boot: bool,
) -> Result<(), CliError> {
    if !i_understand {
        return Err(CliError::Usage(FLASH_RISK.into()));
    }
    let name = file.display().to_string();
    let bytes = read_container_file(file).map_err(|e| CliError::Usage(e.to_string()))?;
    let container = inspect_flash_file(&bytes, &name)?;
    validate(cli)?;
    let mut out = std::io::stdout().lock();
    if cli.transport == TransportKind::Sim {
        select_demo(cli)?;
        // Ctrl-C stops the flash at the engine's next safe point.
        let stop = ctrl_c_flag()?;
        let after = sim_ctrl_c_after_writes()?;
        return if fake_sim_clock() {
            let clock = SimClock::new(FAKE_CLOCK_EPOCH_MS);
            let meter = sim_meter(sim_device_clock(Persona::Bulk, cli.scenario, clock.clone()))?;
            let meter = CtrlCAfterWrites::new(meter, after, Arc::clone(&stop));
            flash_on(cli, &container, meter, clock, old_boot, &stop, &mut out)
        } else {
            let meter = sim_meter(sim_device(Persona::Bulk, cli.scenario))?;
            let meter = CtrlCAfterWrites::new(meter, after, Arc::clone(&stop));
            flash_on(
                cli,
                &container,
                meter,
                SystemClock,
                old_boot,
                &stop,
                &mut out,
            )
        };
    }
    let opener = discovery_opener(cli)?;
    let stop = ctrl_c_flag()?;
    flash_on(
        cli,
        &container,
        opener,
        SystemClock,
        old_boot,
        &stop,
        &mut out,
    )
}

/// Printed before any frame when `--experimental-old-bootloader` is given.
const OLD_BOOT_WARNING: &str = "Warning: the old-bootloader path is experimental. It was \
     tested on one real meter with bootloader 2.1, started from the bootloader (firmware \
     2.0.7, 2026-12-02). A start from the application and a retry after a failed run are not \
     yet verified on a real meter. open-powerz never sends a write below 0x4000; bootloader \
     2.1 is expected to keep that layout on every meter, but that is not verified. To retry, \
     hold Back while plugging the meter in to restart the bootloader and run the command \
     again.";

/// Run [`firmware_flash`] on `opener` (traced with `--trace`).
fn flash_on<O: MeterOpener, C: Clock>(
    cli: &Cli,
    container: &powerz_protocol::firmware::container::FirmwareContainer<'_>,
    opener: O,
    clock: C,
    old_boot: bool,
    stop: &AtomicBool,
    out: &mut impl std::io::Write,
) -> Result<(), CliError> {
    if !old_boot {
        return flash_traced(
            cli.trace,
            FlashAck::acknowledge(),
            container,
            opener,
            clock,
            stop,
            out,
        );
    }
    out.flush()?;
    let ack = FlashAck::acknowledge().with_experimental_old_bootloader();
    let opener = OldBootWarning {
        inner: opener,
        warned: false,
    };
    flash_traced(cli.trace, ack, container, opener, clock, stop, out)
}

/// Run [`firmware_flash`] on `opener`, wrapped in [`TracedOpener`] when
/// `trace` is set.
fn flash_traced<O: MeterOpener, C: Clock>(
    trace: bool,
    ack: FlashAck,
    container: &powerz_protocol::firmware::container::FirmwareContainer<'_>,
    mut opener: O,
    clock: C,
    stop: &AtomicBool,
    out: &mut impl std::io::Write,
) -> Result<(), CliError> {
    if trace {
        firmware_flash(ack, container, &mut TracedOpener(opener), clock, stop, out)
    } else {
        firmware_flash(ack, container, &mut opener, clock, stop, out)
    }
}

/// [`MeterOpener`] wrapper that prints [`OLD_BOOT_WARNING`] to stdout the
/// first time it opens a meter in the old bootloader (at open or after the
/// switch), before the meter is handed on and any frame is sent to it.
struct OldBootWarning<O> {
    inner: O,
    warned: bool,
}

impl<O: MeterOpener> MeterOpener for OldBootWarning<O> {
    type Pipe = O::Pipe;

    fn open(&mut self) -> Result<Option<Meter<Self::Pipe>>, transport::Error> {
        let meter = self.inner.open()?;
        if !self.warned
            && meter
                .as_ref()
                .is_some_and(|m| m.mode == DeviceMode::LegacyBootloader)
        {
            self.warned = true;
            let mut stdout = std::io::stdout();
            // The warning is advisory: a closed stdout must not stop the flash.
            let _ = writeln!(stdout, "{OLD_BOOT_WARNING}");
            let _ = stdout.flush();
        }
        Ok(meter)
    }
}

/// Run [`firmware_jump`] on `opener` (traced with `--trace`).
fn jump_on<O: MeterOpener, C: Clock>(
    cli: &Cli,
    target: JumpTarget,
    mut opener: O,
    clock: C,
    stop: &AtomicBool,
    out: &mut impl std::io::Write,
) -> Result<(), CliError> {
    let ack = FlashAck::acknowledge();
    if cli.trace {
        let mut opener = TracedOpener(opener);
        firmware_jump(ack, target, &mut opener, clock, stop, out)
    } else {
        firmware_jump(ack, target, &mut opener, clock, stop, out)
    }
}

/// The real-meter opener of `firmware flash` / `firmware jump`. The meter
/// is chosen now, so an ambiguous choice is refused before anything is sent.
fn discovery_opener(cli: &Cli) -> Result<BulkFlashOpener, CliError> {
    let devices = transport::discovery::list_devices()?;
    select_device(&devices, cli.device.as_deref())?;
    Ok(BulkFlashOpener::new(
        cli.device.clone(),
        FlashAck::acknowledge(),
    ))
}

/// The simulated meter of `firmware flash` / `firmware jump`: `sim` with
/// the firmware knobs, `POWERZ_SIM_FLASH_FAULT`, `POWERZ_SIM_MODE` and
/// `POWERZ_SIM_REPLUG_AFTER`.
fn sim_meter(sim: SimDevice) -> Result<SimMeter, CliError> {
    let sim = sim_flash_fault(sim_firmware_knobs(sim)?)?.with_mode(sim_mode()?);
    let sim = if sim_own_reply_ids() {
        sim.with_own_reply_ids()
    } else {
        sim
    };
    // `POWERZ_SIM_JUMP_TO_OLD_BOOT=1` (test-only): JUMP_DFU lands in the
    // own-ids old bootloader (FR NCH7DW).
    let sim = if std::env::var("POWERZ_SIM_JUMP_TO_OLD_BOOT").as_deref() == Ok("1") {
        sim.with_jump_dfu_to_old_bootloader()
    } else {
        sim
    };
    Ok(match sim_replug_after()? {
        Some(n) => SimMeter::new(sim.with_jump_at_power_up()).with_replug_after(n),
        None => SimMeter::new(sim),
    })
}

/// Honour `POWERZ_SIM_REPLUG_AFTER=N` (test-only): the simulated meter
/// takes a jump at the next power-up instead of live, and the user
/// replugs it after N looks at it.
fn sim_replug_after() -> Result<Option<usize>, CliError> {
    match std::env::var("POWERZ_SIM_REPLUG_AFTER") {
        Ok(n) => n
            .parse::<usize>()
            .map(Some)
            .map_err(|e| CliError::Usage(format!("invalid POWERZ_SIM_REPLUG_AFTER {n:?}: {e}"))),
        Err(_) => Ok(None),
    }
}

/// `firmware jump --to MODE`: check the acknowledgement before any device
/// is chosen or opened, then send the one jump to the meter (or, with
/// `--transport sim`, the simulated one) and report its mode.
fn jump_mode(cli: &Cli, to: JumpTo, i_understand: bool) -> Result<(), CliError> {
    if !i_understand {
        return Err(CliError::Usage(JUMP_RISK.into()));
    }
    validate(cli)?;
    let target = match to {
        JumpTo::Bootloader => JumpTarget::Bootloader,
        JumpTo::Application => JumpTarget::Application,
    };
    let mut out = std::io::stdout().lock();
    // Ctrl-C before the jump stops it, and after it ends the wait for the
    // meter; the jump itself is one write.
    let stop = ctrl_c_flag()?;
    if cli.transport == TransportKind::Sim {
        select_demo(cli)?;
        // `POWERZ_SIM_CTRL_C_AFTER=0` stands in for a Ctrl-C before the
        // start; a jump sends no payload writes, so other counts never fire.
        if sim_ctrl_c_after_writes()? == Some(0) {
            stop.store(true, Ordering::SeqCst);
        }
        return if fake_sim_clock() {
            let clock = SimClock::new(FAKE_CLOCK_EPOCH_MS);
            let sim = sim_device_clock(Persona::Bulk, cli.scenario, clock.clone());
            jump_on(cli, target, sim_meter(sim)?, clock, &stop, &mut out)
        } else {
            let sim = sim_device(Persona::Bulk, cli.scenario);
            jump_on(cli, target, sim_meter(sim)?, SystemClock, &stop, &mut out)
        };
    }
    let opener = discovery_opener(cli)?;
    jump_on(cli, target, opener, SystemClock, &stop, &mut out)
}

/// Honour `POWERZ_SIM_CTRL_C_AFTER=K` for `firmware flash` and `firmware
/// jump` (test-only): stand in for Ctrl-C once K payload writes have been
/// sent (for a jump only K = 0, a stop before the start, applies).
fn sim_ctrl_c_after_writes() -> Result<Option<usize>, CliError> {
    match std::env::var("POWERZ_SIM_CTRL_C_AFTER") {
        Ok(n) => n
            .parse::<usize>()
            .map(Some)
            .map_err(|e| CliError::Usage(format!("invalid POWERZ_SIM_CTRL_C_AFTER {n:?}: {e}"))),
        Err(_) => Ok(None),
    }
}

/// Honour `POWERZ_SIM_CTRL_C_AFTER_CHUNKS=K` for `logo write` with
/// `--transport sim` (test-only): stand in for Ctrl-C once K logo chunks
/// have been sent.
fn sim_ctrl_c_after_chunks(cli: &Cli) -> Result<Option<usize>, CliError> {
    if cli.transport != TransportKind::Sim {
        return Ok(None);
    }
    match std::env::var("POWERZ_SIM_CTRL_C_AFTER_CHUNKS") {
        Ok(n) => n.parse::<usize>().map(Some).map_err(|e| {
            CliError::Usage(format!("invalid POWERZ_SIM_CTRL_C_AFTER_CHUNKS {n:?}: {e}"))
        }),
        Err(_) => Ok(None),
    }
}

/// [`MeterOpener`] wrapper that sets the stop flag once `after` payload
/// writes have been sent through its pipes (`None`: never). A payload write
/// is a raw write longer than a 4-byte jump that follows the descriptor
/// (the first such write).
struct CtrlCAfterWrites<O> {
    inner: O,
    counter: Arc<WriteCounter>,
}

/// The shared count of [`CtrlCAfterWrites`].
struct WriteCounter {
    after: Option<usize>,
    long_writes: std::sync::atomic::AtomicUsize,
    stop: Arc<AtomicBool>,
}

impl<O> CtrlCAfterWrites<O> {
    fn new(inner: O, after: Option<usize>, stop: Arc<AtomicBool>) -> Self {
        CtrlCAfterWrites {
            inner,
            counter: Arc::new(WriteCounter {
                after,
                long_writes: std::sync::atomic::AtomicUsize::new(0),
                stop,
            }),
        }
    }
}

impl<O: MeterOpener> MeterOpener for CtrlCAfterWrites<O> {
    type Pipe = CountingPipe<O::Pipe>;

    fn open(&mut self) -> Result<Option<Meter<Self::Pipe>>, transport::Error> {
        Ok(self.inner.open()?.map(|m| Meter {
            mode: m.mode,
            model: m.model,
            pipe: CountingPipe {
                inner: m.pipe,
                counter: Arc::clone(&self.counter),
            },
        }))
    }
}

/// A pipe of [`CtrlCAfterWrites`].
struct CountingPipe<P> {
    inner: P,
    counter: Arc<WriteCounter>,
}

impl<P: Transport> Transport for CountingPipe<P> {
    fn transact(&mut self, request: &[u8], timeout: Duration) -> Result<Vec<u8>, transport::Error> {
        self.inner.transact(request, timeout)
    }

    fn last_timeout_direction(&self) -> Option<transport::TimeoutDirection> {
        self.inner.last_timeout_direction()
    }

    fn read(&mut self, timeout: Duration) -> Result<Vec<u8>, transport::Error> {
        self.inner.read(timeout)
    }

    fn transact_record_table(
        &mut self,
        request: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, transport::Error> {
        self.inner.transact_record_table(request, timeout)
    }

    fn transact_settings(
        &mut self,
        request: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, transport::Error> {
        self.inner.transact_settings(request, timeout)
    }

    fn transact_logo_chunk(
        &mut self,
        plain: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, transport::Error> {
        self.inner.transact_logo_chunk(plain, timeout)
    }

    fn transact_logo_flag(
        &mut self,
        frame: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, transport::Error> {
        self.inner.transact_logo_flag(frame, timeout)
    }
}

impl<P: FlashTransport> FlashTransport for CountingPipe<P> {
    fn write_raw(&mut self, data: &[u8], timeout: Duration) -> Result<(), transport::Error> {
        self.inner.write_raw(data, timeout)?;
        if data.len() > 4 {
            let n = self.counter.long_writes.fetch_add(1, Ordering::SeqCst) + 1;
            // The first long write is the descriptor.
            if self.counter.after.is_some_and(|k| n > k) {
                self.counter.stop.store(true, Ordering::SeqCst);
            }
        }
        Ok(())
    }
}

/// `trigger` / `detect`: open the meter's serial port (or, with
/// `--transport sim`, the simulated meter with the charger
/// `POWERZ_SIM_CHARGER` names) and run.
fn run_pdm(cli: &Cli) -> Result<(), CliError> {
    // Before any command reaches the meter: a Ctrl-C must never kill the
    // process between a high-voltage request and the return to 5 V and
    // `pdm close`; it only sets the stop flag. `detect` stays at 5 V but
    // must still always end with `pdm close`.
    ctrl_c_flag()?;
    if cli.transport != TransportKind::Sim {
        let hint = detect_hint(cli)?;
        let port = pdm::open_port(cli.device.as_deref())?;
        return pdm_on(cli, port, SystemClock, hint);
    }
    select_demo(cli)?;
    let hint = detect_hint(cli)?;
    let charger = sim_charger()?;
    if fake_sim_clock() {
        let clock = SimClock::new(FAKE_CLOCK_EPOCH_MS);
        let sim = with_sim_knobs(SimPdm::new(charger, clock.clone()))?;
        pdm_on(cli, sim.open_port(), clock, hint)
    } else {
        let sim = with_sim_knobs(SimPdm::new(charger, SimClock::new(SystemClock.now_ms())))?;
        pdm_on(cli, sim.open_port(), SystemClock, hint)
    }
}

/// `detect` only: the D+ / D- hint from one ADC snapshot over the binary
/// protocol (`--transport`; the simulated meter's `--scenario` with
/// `--transport sim`). `None` for `trigger`.
fn detect_hint(cli: &Cli) -> Result<Option<Hint>, CliError> {
    if !matches!(cli.command, Command::Detect { .. }) {
        return Ok(None);
    }
    let a = match cli.transport {
        TransportKind::Sim => {
            if fake_sim_clock() {
                let clock = SimClock::new(FAKE_CLOCK_EPOCH_MS);
                let sim = sim_device_clock(Persona::Bulk, cli.scenario, clock.clone());
                adc_snapshot(cli, sim, clock)?
            } else {
                adc_snapshot(cli, sim_device(Persona::Bulk, cli.scenario), SystemClock)?
            }
        }
        kind => {
            let devices = transport::discovery::list_devices()?;
            let device = select_device(&devices, cli.device.as_deref())?;
            match kind {
                TransportKind::Cdc => adc_snapshot(cli, open_cdc(device)?, SystemClock)?,
                TransportKind::Hid => adc_snapshot(
                    cli,
                    HidTransport::open(device.serial.as_deref())?,
                    SystemClock,
                )?,
                _ => adc_snapshot(cli, BulkTransport::open(device)?, SystemClock)?,
            }
        }
    };
    Ok(Some(hint_from_volts(a.dp_v(), a.dm_v())))
}

/// One ADC snapshot on `t` (traced with `--trace`; CONNECT where needed).
fn adc_snapshot<T: Transport, C: Clock>(
    cli: &Cli,
    t: T,
    clock: C,
) -> Result<AdcSnapshot, CliError> {
    fn snap<T: Transport, C: Clock>(
        cli: &Cli,
        mut session: Session<T, C>,
    ) -> Result<AdcSnapshot, CliError> {
        if needs_connect(cli.transport) {
            session.connect()?;
        }
        Ok(session.read_adc()?)
    }
    if cli.trace {
        snap(
            cli,
            Session::with_clock(TraceTransport::new(t, std::io::stderr()), clock),
        )
    } else {
        snap(cli, Session::with_clock(t, clock))
    }
}

/// `--device`, when given, must name the demo device's synthetic serial.
fn select_demo(cli: &Cli) -> Result<(), CliError> {
    let demo = [demo_entry()];
    select_device(&demo, cli.device.as_deref())?;
    Ok(())
}

/// Honour `POWERZ_SIM_SERIAL=<serial>` (test-only): the demo device reports
/// that serial instead of [`SIM_SERIAL`], standing in for a second meter.
fn sim_serial() -> String {
    std::env::var("POWERZ_SIM_SERIAL").unwrap_or_else(|_| SIM_SERIAL.to_string())
}

/// The demo device, with the `POWERZ_SIM_SERIAL` override applied.
fn sim_device(persona: Persona, scenario: Scenario) -> SimDevice {
    SimDevice::new(persona, scenario).with_serial(&sim_serial())
}

/// [`sim_device`] on the given simulated clock.
fn sim_device_clock(persona: Persona, scenario: Scenario, clock: SimClock) -> SimDevice {
    SimDevice::with_clock(persona, scenario, clock).with_serial(&sim_serial())
}

/// `POWERZ_SIM_CLOCK=fake` (test-only): run the simulator on a fake clock.
fn fake_sim_clock() -> bool {
    std::env::var("POWERZ_SIM_CLOCK").as_deref() == Ok("fake")
}

/// Honour `POWERZ_SIM_CHARGER=<name>` (test-only): `epr-140w` (default),
/// `pps-65w` or `multi-protocol`.
fn sim_charger() -> Result<SimCharger, CliError> {
    match std::env::var("POWERZ_SIM_CHARGER").as_deref() {
        Err(_) | Ok("epr-140w") => Ok(SimCharger::Epr140W),
        Ok("pps-65w") => Ok(SimCharger::Pps65W),
        Ok("multi-protocol") => Ok(SimCharger::MultiProtocol),
        Ok(other) => Err(CliError::Usage(format!(
            "invalid POWERZ_SIM_CHARGER {other:?}: expected epr-140w, pps-65w or multi-protocol"
        ))),
    }
}

/// Honour the test-only simulated-meter knobs:
/// - `POWERZ_SIM_CABLE=epr-240w` puts the session-2 e-marked 240 W cable
///   on the simulated meter; unset, no cable.
/// - `POWERZ_SIM_ENTRY_BC=fail`: `entry bc` answers `fail`.
/// - `POWERZ_SIM_PDM_LAG=after-list`: one reply late after the `reset`
///   that ends a stalled list.
fn with_sim_knobs(sim: SimPdm) -> Result<SimPdm, CliError> {
    let sim = sim_knob(
        sim,
        "POWERZ_SIM_ENTRY_BC",
        "fail",
        SimPdm::with_entry_bc_fail,
    )?;
    let sim = sim_knob(
        sim,
        "POWERZ_SIM_PDM_LAG",
        "after-list",
        SimPdm::with_lag_after_list,
    )?;
    sim_knob(sim, "POWERZ_SIM_CABLE", "epr-240w", |s| {
        s.with_cable(SimCable::Epr240W)
    })
}

/// A one-value test knob: unset leaves `sim` as is, `var=value` applies
/// `apply`, anything else is a usage error.
fn sim_knob(
    sim: SimPdm,
    var: &str,
    value: &str,
    apply: impl FnOnce(SimPdm) -> SimPdm,
) -> Result<SimPdm, CliError> {
    match std::env::var(var).as_deref() {
        Err(_) => Ok(sim),
        Ok(v) if v == value => Ok(apply(sim)),
        Ok(other) => Err(CliError::Usage(format!(
            "invalid {var} {other:?}: expected {value}"
        ))),
    }
}

/// Wrap `port` for `--trace` if asked, open the PDM session and run.
fn pdm_on<P: Read + Write, C: Clock>(
    cli: &Cli,
    port: P,
    clock: C,
    hint: Option<Hint>,
) -> Result<(), CliError> {
    if cli.trace {
        let port = TracePort::new(port, std::io::stderr());
        run_pdm_session(cli, PdmSession::open_with_clock(port, clock)?, hint)
    } else {
        run_pdm_session(cli, PdmSession::open_with_clock(port, clock)?, hint)
    }
}

/// Run `trigger`, `detect` or `pd send` on an open PDM session.
fn run_pdm_session<P: Read + Write, C: Clock>(
    cli: &Cli,
    session: PdmSession<P, C>,
    hint: Option<Hint>,
) -> Result<(), CliError> {
    if let Some(send) = &cli.pd_file.send {
        let opts = PdSendOptions {
            hex: send.hex.as_deref(),
            preset: send.preset,
            sop: send.sop,
            allow_high_voltage: send.allow_high_voltage,
            json: send.json,
        };
        return pd_send(session, &opts, &mut std::io::stdout().lock());
    }
    match &cli.command {
        Command::Trigger { protocol } => run_trigger_session(protocol, session),
        Command::Console { allow_high_voltage } => console(
            session,
            *allow_high_voltage,
            std::io::BufReader::new(std::io::stdin()),
            &stop_flag(),
            &mut std::io::stdout().lock(),
        ),
        Command::Detect {
            list,
            list_plus,
            stall_secs,
            json,
        } => {
            let opts = DetectOptions {
                list: *list || *list_plus,
                plus: *list_plus,
                stall_limit: Duration::from_secs(*stall_secs),
                json: *json,
            };
            // Always computed for `detect` (see `detect_hint`); D+ / D- at
            // 0 V only if it somehow was not.
            let hint = hint.unwrap_or_else(|| dpdm_hint(0, 0));
            detect(
                session,
                &opts,
                &hint,
                &stop_flag(),
                &mut std::io::stdout().lock(),
            )
        }
        _ => unreachable!("only trigger and detect use the PDM session"),
    }
}

/// Run one `trigger` action on an open PDM session.
fn run_trigger_session<P: Read + Write, C: Clock>(
    protocol: &TriggerProtocol,
    session: PdmSession<P, C>,
) -> Result<(), CliError> {
    let mut out = std::io::stdout().lock();
    match protocol {
        TriggerProtocol::Pd {
            action: PdAction::List { json },
        } => trigger_pd_list(session, *json, &mut out),
        TriggerProtocol::Pd {
            action: PdAction::Reset { json },
        } => trigger_pd_reset(session, *json, &mut out),
        TriggerProtocol::Pd {
            action:
                PdAction::Request {
                    position,
                    voltage_mv,
                    current_ma,
                    allow_high_voltage,
                    hold,
                    json,
                },
        } => {
            let opts = PdRequestOptions {
                position: *position,
                voltage_mv: *voltage_mv,
                current_ma: *current_ma,
                allow_high_voltage: *allow_high_voltage,
                hold: hold_duration(*hold),
                json: *json,
            };
            trigger_pd_request(session, &opts, &mut ctrl_c_hold(), &mut out)
        }
        TriggerProtocol::Pd {
            action:
                PdAction::Settings {
                    pd_type,
                    em,
                    sink,
                    json,
                },
        } => {
            let change = PdSettingsChange {
                pd_type: pd_type.as_deref(),
                emarker: em.as_deref(),
                sink: sink.as_deref(),
            };
            trigger_pd_settings(session, &change, *json, &mut out)
        }
        TriggerProtocol::Qc { .. }
        | TriggerProtocol::Qc3 { .. }
        | TriggerProtocol::Fcp { .. }
        | TriggerProtocol::Afc { .. }
        | TriggerProtocol::Sfcp { .. }
        | TriggerProtocol::Scp { .. }
        | TriggerProtocol::Vfcp { .. }
        | TriggerProtocol::Tfcp { .. }
        | TriggerProtocol::Ufcs { .. } => match legacy_action(protocol) {
            Some(LegacyAction::List { protocol, json }) => {
                trigger_legacy_list(session, protocol, json, &mut out)
            }
            Some(LegacyAction::Request(opts)) => {
                trigger_legacy_request(session, &opts, &mut ctrl_c_hold(), &mut out)
            }
            None => Err(CliError::Usage("PD is triggered with `trigger pd`".into())),
        },
    }
}

/// A non-PD `trigger` action, mapped to the library.
enum LegacyAction {
    /// `trigger scp|vfcp|tfcp|ufcs list`.
    List {
        protocol: LegacyProtocol,
        json: bool,
    },
    /// Any request: enter, send, hold, back to 5 V.
    Request(LegacyRequestOptions),
}

/// The library call for a `trigger qc|qc3|fcp|afc|sfcp|scp|vfcp|tfcp|ufcs`
/// action; `None` for PD, which has its own flow.
fn legacy_action(protocol: &TriggerProtocol) -> Option<LegacyAction> {
    use LegacyProtocol as L;
    let (legacy, request, flags) = match protocol {
        TriggerProtocol::Qc {
            action: QcAction::Request { volts, flags },
        } => fixed(L::Qc, FixedProtocol::Qc, *volts, *flags),
        TriggerProtocol::Qc3 {
            action: Qc3Action::Request { voltage_mv, flags },
        } => (
            L::Qc,
            LegacyRequest::Qc3Volt {
                voltage_mv: *voltage_mv,
            },
            *flags,
        ),
        TriggerProtocol::Qc3 {
            action: Qc3Action::Inc { count, flags },
        } => (L::Qc, LegacyRequest::Qc3Inc(*count), *flags),
        TriggerProtocol::Qc3 {
            action: Qc3Action::Dec { count, flags },
        } => (L::Qc, LegacyRequest::Qc3Dec(*count), *flags),
        TriggerProtocol::Fcp {
            action: FixedAction::Request { volts, flags },
        } => fixed(L::Fcp, FixedProtocol::Fcp, *volts, *flags),
        TriggerProtocol::Afc {
            action: FixedAction::Request { volts, flags },
        } => fixed(L::Afc, FixedProtocol::Afc, *volts, *flags),
        TriggerProtocol::Sfcp {
            action: FixedAction::Request { volts, flags },
        } => fixed(L::Sfcp, FixedProtocol::Sfcp, *volts, *flags),
        TriggerProtocol::Scp { action }
        | TriggerProtocol::Vfcp { action }
        | TriggerProtocol::Tfcp { action } => {
            let legacy = match protocol {
                TriggerProtocol::Scp { .. } => L::Scp,
                TriggerProtocol::Vfcp { .. } => L::Vfcp,
                TriggerProtocol::Tfcp { .. } => L::Tfcp,
                _ => return None,
            };
            match action {
                LimitsAction::List { json } => {
                    return Some(LegacyAction::List {
                        protocol: legacy,
                        json: *json,
                    });
                }
                LimitsAction::Request {
                    voltage_mv,
                    current_ma,
                    flags,
                } => {
                    let (voltage_mv, current_ma) = (*voltage_mv, *current_ma);
                    let request = match legacy {
                        L::Scp => LegacyRequest::Scp {
                            voltage_mv,
                            current_ma,
                        },
                        L::Vfcp => LegacyRequest::Vfcp {
                            voltage_mv,
                            current_ma,
                        },
                        L::Tfcp => LegacyRequest::Tfcp {
                            voltage_mv,
                            current_ma,
                        },
                        _ => return None,
                    };
                    (legacy, request, *flags)
                }
            }
        }
        TriggerProtocol::Ufcs { action } => match action {
            UfcsAction::List { json } => {
                return Some(LegacyAction::List {
                    protocol: L::Ufcs,
                    json: *json,
                });
            }
            UfcsAction::Request {
                index,
                voltage_mv,
                current_ma,
                flags,
            } => (
                L::Ufcs,
                LegacyRequest::Ufcs {
                    index: *index,
                    voltage_mv: *voltage_mv,
                    current_ma: *current_ma,
                },
                *flags,
            ),
            UfcsAction::Cmd { number, flags } => (L::Ufcs, LegacyRequest::UfcsCmd(*number), *flags),
        },
        TriggerProtocol::Pd { .. } => return None,
    };
    Some(LegacyAction::Request(LegacyRequestOptions {
        protocol: legacy,
        request,
        allow_high_voltage: flags.allow_high_voltage,
        hold: hold_duration(flags.hold),
        json: flags.json,
    }))
}

/// The protocol, request and flags of a fixed-voltage `request <VOLTS>`.
fn fixed(
    legacy: LegacyProtocol,
    protocol: FixedProtocol,
    volts: u8,
    flags: RequestFlags,
) -> (LegacyProtocol, LegacyRequest, RequestFlags) {
    (legacy, LegacyRequest::Fixed { protocol, volts }, flags)
}

/// `--hold <SECS>`; without it, hold until Ctrl-C.
fn hold_duration(secs: Option<u64>) -> Duration {
    secs.map_or(Duration::MAX, Duration::from_secs)
}

/// The hold of a `trigger ... request`: Ctrl-C (handler installed by
/// run_pdm) ends it early; the meter still goes back to 5 V.
fn ctrl_c_hold() -> impl FnMut(Duration) {
    let stop = stop_flag();
    move |d: Duration| sleep_unless_stopped(d, &stop)
}

/// `--transport sim`: open the demo device (bulk persona, `--scenario`; its
/// CDC persona for `watch` / `stream --source cdc` and `settings set`)
/// without touching USB; `--device`
/// must name its synthetic serial.
fn run_sim(cli: &Cli) -> Result<(), CliError> {
    select_demo(cli)?;
    let mode = demo_entry().mode();
    let faults = sim_faults()?;
    let persona = if cli.command.needs_cdc() {
        Persona::Cdc
    } else {
        Persona::Bulk
    };
    // `pd` on the demo device plays the PD capture scenario.
    let with_pd = |sim: SimDevice| match cli.command {
        Command::Pd { .. } => sim.with_pd_scenario(PdScenario::Negotiation),
        _ => sim,
    };
    if fake_sim_clock() {
        let clock = SimClock::new(FAKE_CLOCK_EPOCH_MS);
        let sim = with_pd(sim_device_clock(persona, cli.scenario, clock.clone()));
        let sim = sim_firmware_knobs(sim)?;
        with_ctrl_c_after(cli, mode, sim.with_faults(faults), clock)
    } else {
        let sim = sim_firmware_knobs(with_pd(sim_device(persona, cli.scenario)))?;
        with_ctrl_c_after(cli, mode, sim.with_faults(faults), SystemClock)
    }
}

/// Honour the firmware test knobs (test-only):
///
/// - `POWERZ_SIM_HEAD=<n>`: HEAD answers with old-firmware field `n`.
/// - `POWERZ_SIM_APP_VERSION=<v>`: the application info block reports `v`.
/// - `POWERZ_SIM_LOGO_FILE=<path>`: the file's bytes sit in the logo flash
///   at 0x300000 when the meter starts.
/// - `POWERZ_SIM_STARTUP_LOGO=off|1|3|5`: the startup-screen duration in the
///   SETTINGS block (the demo meter's own is `off`).
/// - `POWERZ_SIM_LOGO_FAULT=reject@K|no-reply@K|unplug@K`: the logo flash
///   rejects chunk K, leaves it unanswered, or unplugs after it.
/// - `POWERZ_SIM_MODEL=<m>`: the device info block reports model `m`.
/// - `POWERZ_SIM_MENU_SAVE=<off|1|3|5>@<ms>`: `<ms>` after a logo write
///   leaves the settings unsaved, the meter's user saves that startup
///   duration in its menu.
fn sim_firmware_knobs(mut sim: SimDevice) -> Result<SimDevice, CliError> {
    if let Ok(n) = std::env::var("POWERZ_SIM_HEAD") {
        let field = n
            .parse::<u32>()
            .map_err(|e| CliError::Usage(format!("invalid POWERZ_SIM_HEAD {n:?}: {e}")))?;
        sim = sim.with_head_field(field);
    }
    if let Ok(v) = std::env::var("POWERZ_SIM_APP_VERSION") {
        sim = sim.with_app_version(&v);
    }
    if let Ok(name) = std::env::var("POWERZ_SIM_PROBE_ANSWER") {
        let variant = ProbeVariant::from_name(&name).ok_or_else(|| {
            CliError::Usage(format!(
                "invalid POWERZ_SIM_PROBE_ANSWER {name:?}: expected no-drain-no-clear-halt, in-before-out or all-in-endpoints"
            ))
        })?;
        sim = sim.with_probe_answer_on(variant);
    }
    if let Some(path) = std::env::var_os("POWERZ_SIM_LOGO_FILE") {
        let path = std::path::PathBuf::from(path);
        let bytes = std::fs::read(&path).map_err(|e| {
            CliError::Usage(format!(
                "invalid POWERZ_SIM_LOGO_FILE {}: {e}",
                path.display()
            ))
        })?;
        sim = sim.with_logo_bytes(&bytes);
    }
    if let Ok(v) = std::env::var("POWERZ_SIM_STARTUP_LOGO") {
        sim = sim.with_startup_logo(parse_startup_logo(&v)?);
    }
    if let Ok(spec) = std::env::var("POWERZ_SIM_LOGO_FAULT") {
        sim = sim.with_logo_fault(parse_logo_fault(&spec)?);
    }
    if let Ok(model) = std::env::var("POWERZ_SIM_MODEL") {
        sim = sim.with_model(&model);
    }
    if let Ok(spec) = std::env::var("POWERZ_SIM_MENU_SAVE") {
        let bad = || {
            CliError::Usage(format!(
                "invalid POWERZ_SIM_MENU_SAVE {spec:?}: expected <off|1|3|5>@<ms>"
            ))
        };
        let (code, ms) = spec.split_once('@').ok_or_else(bad)?;
        let ms = ms.parse::<u64>().map_err(|_| bad())?;
        sim = sim.with_auto_menu_save(Duration::from_millis(ms), parse_startup_logo(code)?);
    }
    Ok(sim)
}

/// Parse `POWERZ_SIM_STARTUP_LOGO=off|1|3|5` (test-only) into the
/// SETTINGS startup-screen code.
fn parse_startup_logo(v: &str) -> Result<u8, CliError> {
    match v {
        "off" => Ok(0),
        "1" => Ok(1),
        "3" => Ok(2),
        "5" => Ok(3),
        other => Err(CliError::Usage(format!(
            "invalid POWERZ_SIM_STARTUP_LOGO {other:?}: expected off, 1, 3 or 5"
        ))),
    }
}

/// Parse `POWERZ_SIM_LOGO_FAULT=reject@K|no-reply@K|unplug@K` (test-only).
fn parse_logo_fault(spec: &str) -> Result<LogoFault, CliError> {
    let bad = || {
        CliError::Usage(format!(
            "invalid POWERZ_SIM_LOGO_FAULT {spec:?}: expected reject@K, no-reply@K or unplug@K"
        ))
    };
    let (kind, k) = spec.split_once('@').ok_or_else(bad)?;
    let k = k.parse::<usize>().map_err(|_| bad())?;
    match kind {
        "reject" => Ok(LogoFault::RejectAt(k)),
        "no-reply" => Ok(LogoFault::NoReplyAt(k)),
        "unplug" => Ok(LogoFault::UnplugAfter(k)),
        _ => Err(bad()),
    }
}

/// Honour `POWERZ_SIM_FLASH_FAULT=<fault>` (test-only, read by `firmware
/// flash` and `firmware jump` with `--transport sim` alone): the simulated
/// bootloader injects that [`FlashFault`], named in kebab-case
/// (`missing-sync@N`, `no-finished`, ...).
fn sim_flash_fault(sim: SimDevice) -> Result<SimDevice, CliError> {
    let Ok(spec) = std::env::var("POWERZ_SIM_FLASH_FAULT") else {
        return Ok(sim);
    };
    let invalid = || {
        CliError::Usage(format!(
            "invalid POWERZ_SIM_FLASH_FAULT {spec:?}: expected one of jump-dfu-ignored, \
             connect-no-accept, descriptor-answered, early-accept-during-erase, \
             no-accept-after-erase, missing-sync@N, no-finished, wrong-verify-reply, \
             jump-aprom-ignored, image-not-taken, head-wrong-type, write-fails@N, \
             jump-dfu-write-fails, info-read-fails-after-return, jump-dfu-disconnects, \
             jump-aprom-disconnects"
        ))
    };
    let write_no = |n: &str| n.parse::<usize>().ok().filter(|&n| n > 0);
    let fault = match spec.split_once('@') {
        Some(("missing-sync", n)) => FlashFault::MissingSync {
            write: write_no(n).ok_or_else(invalid)?,
        },
        Some(("write-fails", n)) => FlashFault::WriteFails {
            write: write_no(n).ok_or_else(invalid)?,
        },
        Some(_) => return Err(invalid()),
        None => match spec.as_str() {
            "jump-dfu-ignored" => FlashFault::JumpDfuIgnored,
            "connect-no-accept" => FlashFault::ConnectNoAccept,
            "descriptor-answered" => FlashFault::DescriptorAnswered,
            "early-accept-during-erase" => FlashFault::EarlyAcceptDuringErase,
            "no-accept-after-erase" => FlashFault::NoAcceptAfterErase,
            "no-finished" => FlashFault::NoFinished,
            "wrong-verify-reply" => FlashFault::WrongVerifyReply,
            "jump-aprom-ignored" => FlashFault::JumpApromIgnored,
            "image-not-taken" => FlashFault::ImageNotTaken,
            "head-wrong-type" => FlashFault::HeadWrongType,
            "jump-dfu-write-fails" => FlashFault::JumpDfuWriteFails,
            "info-read-fails-after-return" => FlashFault::InfoReadFailsAfterReturn,
            "jump-dfu-disconnects" => FlashFault::JumpDfuDisconnects,
            "jump-aprom-disconnects" => FlashFault::JumpApromDisconnects,
            _ => return Err(invalid()),
        },
    };
    Ok(sim.with_flash_fault(fault))
}

/// Honour `POWERZ_SIM_FAULT=<plan>` (test-only, [`FaultPlan::parse`] syntax).
fn sim_faults() -> Result<FaultPlan, CliError> {
    match std::env::var("POWERZ_SIM_FAULT") {
        Ok(spec) => FaultPlan::parse(&spec)
            .map_err(|e| CliError::Usage(format!("invalid POWERZ_SIM_FAULT: {e}"))),
        Err(_) => Ok(FaultPlan::new()),
    }
}

/// Honour `POWERZ_SIM_CTRL_C_AFTER=N` (test-only): stand in for Ctrl-C once
/// the simulator has answered N GET_DATA requests.
fn with_ctrl_c_after<C: Clock>(
    cli: &Cli,
    mode: DeviceMode,
    sim: SimDevice,
    clock: C,
) -> Result<(), CliError> {
    match std::env::var("POWERZ_SIM_CTRL_C_AFTER") {
        Ok(n) => {
            let after = n.parse::<usize>().map_err(|e| {
                CliError::Usage(format!("invalid POWERZ_SIM_CTRL_C_AFTER {n:?}: {e}"))
            })?;
            let t = CtrlCAfter {
                inner: sim,
                remaining: after,
                stop: stop_flag(),
            };
            with_clock(cli, mode, t, clock)
        }
        Err(_) => with_clock(cli, mode, sim, clock),
    }
}

/// Transport wrapper that sets the Ctrl-C flag once `remaining` GET_DATA
/// requests have been answered, or (`--source cdc`, which sends
/// none) once the ADCNEW stream has been read `remaining` times.
struct CtrlCAfter<T> {
    inner: T,
    remaining: usize,
    stop: Arc<AtomicBool>,
}

impl<T: Transport> Transport for CtrlCAfter<T> {
    fn transact(&mut self, request: &[u8], timeout: Duration) -> Result<Vec<u8>, transport::Error> {
        let reply = self.inner.transact(request, timeout)?;
        if frame::is_get_data(request) {
            self.remaining = self.remaining.saturating_sub(1);
            if self.remaining == 0 {
                self.stop.store(true, Ordering::SeqCst);
            }
        }
        Ok(reply)
    }

    fn read(&mut self, timeout: Duration) -> Result<Vec<u8>, transport::Error> {
        self.inner.read(timeout)
    }

    fn transact_record_table(
        &mut self,
        request: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, transport::Error> {
        self.inner.transact_record_table(request, timeout)
    }

    fn transact_settings(
        &mut self,
        request: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, transport::Error> {
        self.inner.transact_settings(request, timeout)
    }

    fn transact_logo_chunk(
        &mut self,
        plain: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, transport::Error> {
        self.inner.transact_logo_chunk(plain, timeout)
    }

    fn transact_logo_flag(
        &mut self,
        frame: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, transport::Error> {
        self.inner.transact_logo_flag(frame, timeout)
    }

    fn adcnew_send(
        &mut self,
        request: powerz_protocol::adcnew::Request,
    ) -> Result<(), transport::Error> {
        self.inner.adcnew_send(request)
    }

    fn adcnew_frames(&mut self) -> Result<Vec<powerz_protocol::adcnew::Frame>, transport::Error> {
        let frames = self.inner.adcnew_frames()?;
        self.remaining = self.remaining.saturating_sub(1);
        if self.remaining == 0 {
            self.stop.store(true, Ordering::SeqCst);
        }
        Ok(frames)
    }

    fn adcnew_counters(&self) -> powerz_protocol::adcnew::AdcnewCounters {
        self.inner.adcnew_counters()
    }

    fn last_timeout_direction(&self) -> Option<transport::TimeoutDirection> {
        self.inner.last_timeout_direction()
    }
}

/// [`with_clock`] on the system clock.
fn with_transport<T: Transport>(cli: &Cli, mode: DeviceMode, t: T) -> Result<(), CliError> {
    with_clock(cli, mode, t, SystemClock)
}

/// Wrap `t` for `--trace` if asked, open a session on `clock`, send CONNECT
/// where the pipe needs it and run.
fn with_clock<T: Transport, C: Clock>(
    cli: &Cli,
    mode: DeviceMode,
    t: T,
    clock: C,
) -> Result<(), CliError> {
    if cli.trace {
        start(
            cli,
            mode,
            Session::with_clock(TraceTransport::new(t, std::io::stderr()), clock),
        )
    } else {
        start(cli, mode, Session::with_clock(t, clock))
    }
}

/// CONNECT (bulk only) then dispatch.
fn start<T: Transport, C: Clock>(
    cli: &Cli,
    mode: DeviceMode,
    mut session: Session<T, C>,
) -> Result<(), CliError> {
    // Nothing on CDC gets a CONNECT, whose byte would start ADCNEW there.
    if needs_connect(cli.transport) && !cli.command.needs_cdc() {
        session.connect()?;
    }
    dispatch(cli, mode, session)
}

/// Run one device subcommand on an open session; `mode` is the opened
/// meter's mode, from its vendor interface's USB string.
fn dispatch<T: Transport, C: Clock>(
    cli: &Cli,
    mode: DeviceMode,
    mut session: Session<T, C>,
) -> Result<(), CliError> {
    let mut out = std::io::stdout().lock();
    match &cli.command {
        Command::List { .. } => unreachable!("list is handled before opening a device"),
        Command::Trigger { .. } | Command::Detect { .. } | Command::Console { .. } => {
            unreachable!("trigger, detect and console are handled before opening a device")
        }
        Command::Firmware { .. } => unreachable!("firmware is handled before opening a device"),
        Command::Logo {
            action: LogoAction::Read {
                dump: Some(span), ..
            },
        } => logo_dump(&mut session, span, &mut out),
        Command::Logo {
            action: LogoAction::Read { output, dump: None },
        } => logo_read(&mut session, output.as_deref(), &mut out),
        Command::Logo {
            action:
                LogoAction::Write {
                    file,
                    builtin,
                    alpha,
                    i_understand,
                    yes,
                    menu_save_timeout,
                },
        } => {
            let source = LogoSource::from_args(file.as_deref(), *builtin, "write")?;
            let opts = LogoWriteOptions {
                alpha: *alpha,
                confirm: LogoConfirm {
                    i_understand: *i_understand,
                    yes: *yes,
                },
                progress_tty: std::io::stderr().is_terminal(),
                ctrl_c_after_chunks: sim_ctrl_c_after_chunks(cli)?,
                menu_save_timeout: Duration::from_secs(*menu_save_timeout),
            };
            logo_write(
                &mut session,
                source,
                &opts,
                &mut std::io::stdin().lock(),
                &mut out,
                &mut std::io::stderr(),
                &mut ctrl_c_flag,
            )
        }
        Command::Logo {
            action:
                LogoAction::Remove {
                    i_understand,
                    yes,
                    menu_save_timeout,
                },
        } => logo_remove(
            &mut session,
            LogoConfirm {
                i_understand: *i_understand,
                yes: *yes,
            },
            std::io::stderr().is_terminal(),
            Duration::from_secs(*menu_save_timeout),
            &mut std::io::stdin().lock(),
            &mut out,
            &mut std::io::stderr(),
            &mut ctrl_c_flag,
        ),
        Command::Logo { .. } => unreachable!("logo preview is handled before opening a device"),
        Command::Info { json, hide_serial } => {
            info_with(&mut session, mode, *json, *hide_serial, &mut out)
        }
        Command::Read { json } => read(&mut session, *json, &mut out),
        Command::Settings {
            action:
                Some(SettingsAction::Set {
                    changes,
                    i_understand,
                }),
            ..
        } => settings_set(
            &mut session,
            changes,
            *i_understand,
            &mut out,
            &mut std::io::stderr(),
        ),
        Command::Settings { json, raw, .. } => {
            let how = if *raw {
                SettingsOutput::Raw
            } else if *json {
                SettingsOutput::Json
            } else {
                SettingsOutput::Text
            };
            settings(&mut session, how, &mut out)
        }
        Command::Records { action } => match action {
            RecordsAction::List { json } => records_list(&mut session, *json, &mut out),
            RecordsAction::Get {
                index,
                all,
                out: dir,
                json,
            } => {
                let which = match index {
                    Some(n) if !*all => RecordSelection::One(*n),
                    _ => RecordSelection::All,
                };
                records_get(&mut session, which, dir, *json, &mut out)
            }
            RecordsAction::Delete {
                index,
                all,
                i_understand,
                yes,
                out: dir,
            } => {
                let which = match index {
                    Some(n) if !*all => RecordSelection::One(*n),
                    _ => RecordSelection::All,
                };
                let opts = DeleteOptions {
                    i_understand: *i_understand,
                    yes: *yes,
                    out: dir.clone(),
                };
                let mut input = std::io::stdin().lock();
                records_delete(&mut session, which, &opts, &mut input, &mut out)
            }
        },
        Command::Watch { interval, source } => {
            let stop = ctrl_c_flag()?;
            let opts = WatchOptions {
                interval: Duration::from_millis(*interval),
                tty: out.is_terminal(),
            };
            let stop_for_sleep = Arc::clone(&stop);
            let mut sleep = |d| sleep_unless_stopped(d, &stop_for_sleep);
            match source {
                WatchSource::Poll => watch(
                    &mut session,
                    &opts,
                    &stop,
                    &mut sleep,
                    &mut out,
                    &mut std::io::stderr(),
                ),
                WatchSource::Cdc => watch_cdc(
                    &mut session,
                    &opts,
                    &stop,
                    &mut sleep,
                    &mut out,
                    &mut std::io::stderr(),
                ),
            }
        }
        Command::Stream {
            rate,
            csv,
            duration,
            source,
        } => {
            let rate = rate_from_sps(*rate)
                .ok_or_else(|| CliError::Usage(format!("invalid rate {rate}")))?;
            let duration = duration
                .map(Duration::try_from_secs_f64)
                .transpose()
                .map_err(|e| CliError::Usage(format!("invalid --duration: {e}")))?;
            let stop = ctrl_c_flag()?;
            // Created on the first write, i.e. only once the queue started.
            let file = LazyFile::new(csv.clone());
            // Stamped when the first record arrives (see StreamOptions).
            let start_unix_ms = 0;
            let opts = StreamOptions {
                rate,
                duration,
                start_unix_ms,
            };
            let mut csv = std::io::BufWriter::new(file);
            let mut err = std::io::stderr().lock();
            match source {
                WatchSource::Poll => {
                    stream(&mut session, &opts, &stop, &mut csv, &mut err).map(|_| ())
                }
                WatchSource::Cdc => {
                    stream_cdc(&mut session, &opts, &stop, &mut csv, &mut err).map(|_| ())
                }
            }
        }
        Command::Pd { json } => {
            let stop = ctrl_c_flag()?;
            match &cli.pd_file.save {
                Some(path) => {
                    // Created on the first write, i.e. once the meter answered.
                    let mut file = std::io::BufWriter::new(LazyFile::new(path.clone()));
                    pd_save(&mut session, *json, &stop, &mut out, &mut file)
                }
                None => pd(&mut session, *json, &stop, &mut out),
            }
        }
    }
}

/// Sleep for `d` in short slices, returning early once `stop` is set, so a
/// long `watch --interval` still honours Ctrl-C promptly.
fn sleep_unless_stopped(d: Duration, stop: &AtomicBool) {
    const SLICE: Duration = Duration::from_millis(50);
    // `None`: no deadline (a hold until Ctrl-C), not an overflow panic.
    let deadline = std::time::Instant::now().checked_add(d);
    while !stop.load(Ordering::SeqCst) {
        let now = std::time::Instant::now();
        let slice = match deadline {
            Some(deadline) if now >= deadline => return,
            Some(deadline) => SLICE.min(deadline - now),
            None => SLICE,
        };
        std::thread::sleep(slice);
    }
}

/// A file that is created (truncating any old one) on its first write, so a
/// command that fails before writing leaves an existing file untouched.
struct LazyFile {
    path: std::path::PathBuf,
    file: Option<std::fs::File>,
}

impl LazyFile {
    fn new(path: std::path::PathBuf) -> LazyFile {
        LazyFile { path, file: None }
    }

    fn file(&mut self) -> std::io::Result<&mut std::fs::File> {
        if self.file.is_none() {
            let f = std::fs::File::create(&self.path).map_err(|e| {
                std::io::Error::new(
                    e.kind(),
                    format!("cannot create {}: {e}", self.path.display()),
                )
            })?;
            self.file = Some(f);
        }
        Ok(self.file.as_mut().expect("just created"))
    }
}

impl std::io::Write for LazyFile {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.file()?.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self.file.as_mut() {
            Some(f) => f.flush(),
            None => Ok(()),
        }
    }
}

/// The process-wide stop flag (set by Ctrl-C).
fn stop_flag() -> Arc<AtomicBool> {
    static STOP: OnceLock<Arc<AtomicBool>> = OnceLock::new();
    Arc::clone(STOP.get_or_init(|| Arc::new(AtomicBool::new(false))))
}

/// Install a Ctrl-C (and SIGTERM / SIGHUP) handler that sets the returned
/// flag, so `stream` always gets to stop the meter's queue.
fn ctrl_c_flag() -> Result<Arc<AtomicBool>, CliError> {
    let stop = stop_flag();
    let flag = Arc::clone(&stop);
    ctrlc::set_handler(move || flag.store(true, Ordering::SeqCst))
        .map_err(|e| CliError::Device(format!("cannot install Ctrl-C handler: {e}")))?;
    Ok(stop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_unless_stopped_returns_at_once_when_already_stopped() {
        let stop = AtomicBool::new(true);
        let t = std::time::Instant::now();
        sleep_unless_stopped(Duration::from_secs(10), &stop);
        assert!(t.elapsed() < Duration::from_millis(200));
    }

    #[test]
    fn hold_until_ctrl_c_ends_at_once_when_stopped() {
        // `--hold` left out holds without a deadline; that must not overflow.
        let stop = AtomicBool::new(true);
        let t = std::time::Instant::now();
        sleep_unless_stopped(Duration::MAX, &stop);
        assert!(t.elapsed() < Duration::from_millis(200));
    }

    #[test]
    fn lazy_file_is_not_created_until_written() {
        use std::io::Write;
        let path = std::env::temp_dir().join(format!("powerz-lazy-{}.csv", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut f = LazyFile::new(path.clone());
        f.flush().unwrap();
        assert!(!path.exists());
        f.write_all(b"x").unwrap();
        assert!(path.exists());
        let _ = std::fs::remove_file(&path);
    }

    // ---- AC-R1ST8Z.6: wrappers forward the two logo paths ----

    /// Records which path each frame arrived on.
    #[derive(Default)]
    struct LogoProbe {
        calls: Vec<(&'static str, Vec<u8>)>,
    }

    impl Transport for LogoProbe {
        fn transact(&mut self, request: &[u8], _t: Duration) -> Result<Vec<u8>, transport::Error> {
            self.calls.push(("transact", request.to_vec()));
            Ok(vec![0x07, 0x00, 0x00, 0x00])
        }
        fn read(&mut self, _t: Duration) -> Result<Vec<u8>, transport::Error> {
            Err(transport::Error::Timeout)
        }
        fn transact_logo_chunk(
            &mut self,
            plain: &[u8],
            _t: Duration,
        ) -> Result<Vec<u8>, transport::Error> {
            self.calls.push(("logo_chunk", plain.to_vec()));
            Ok(vec![0x07, 0x00, 0x00, 0x00])
        }
        fn transact_logo_flag(
            &mut self,
            frame: &[u8],
            _t: Duration,
        ) -> Result<Vec<u8>, transport::Error> {
            self.calls.push(("logo_flag", frame.to_vec()));
            Ok(vec![0x05, 0x00, 0x00, 0x00])
        }
    }

    /// A valid plaintext logo chunk (256 bytes at 0x300100, id 1).
    fn logo_chunk_plain() -> Vec<u8> {
        let mut f = vec![0x4A, 0x01, 0x01, 0x44];
        let mut h = [0x0030_0100u32, 256, 0xFFFF_FFFF]
            .iter()
            .flat_map(|w| w.to_le_bytes())
            .collect::<Vec<u8>>();
        let crc = powerz_protocol::crypto::crc32(&h);
        h.extend(crc.to_le_bytes());
        f.extend(h);
        f.extend((0..=255u8).collect::<Vec<u8>>());
        f
    }

    const LOGO_FLAG: [u8; 12] = [
        0x48, 0x01, 0xC0, 0x00, 0x1C, 0x00, 0x00, 0x01, 0x02, 0x00, 0x00, 0x00,
    ];

    fn logo_calls() -> Vec<(&'static str, Vec<u8>)> {
        vec![
            ("logo_chunk", logo_chunk_plain()),
            ("logo_flag", LOGO_FLAG.to_vec()),
        ]
    }

    const LT: Duration = Duration::from_millis(10);

    #[test]
    fn r1st8z_counting_pipe_forwards_the_logo_paths() {
        let mut p = CountingPipe {
            inner: LogoProbe::default(),
            counter: Arc::new(WriteCounter {
                after: None,
                long_writes: std::sync::atomic::AtomicUsize::new(0),
                stop: Arc::new(AtomicBool::new(false)),
            }),
        };
        p.transact_logo_chunk(&logo_chunk_plain(), LT).unwrap();
        p.transact_logo_flag(&LOGO_FLAG, LT).unwrap();
        assert_eq!(p.inner.calls, logo_calls());
    }

    #[test]
    fn r1st8z_ctrl_c_after_forwards_the_logo_paths() {
        let mut t = CtrlCAfter {
            inner: LogoProbe::default(),
            remaining: 5,
            stop: Arc::new(AtomicBool::new(false)),
        };
        t.transact_logo_chunk(&logo_chunk_plain(), LT).unwrap();
        t.transact_logo_flag(&LOGO_FLAG, LT).unwrap();
        assert_eq!(t.inner.calls, logo_calls());
    }
}
