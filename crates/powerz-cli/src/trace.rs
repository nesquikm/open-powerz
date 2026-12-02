//! `--trace`: a transport wrapper that logs every frame as hex (frames over
//! 512 bytes are shortened to their first bytes), and a port wrapper that
//! logs every PDM command written.

use std::io::{Read, Write};
use std::time::Duration;

use powerz_protocol::firmware::flash::{FlashTransport, Meter, MeterOpener};
use powerz_protocol::session::{ProbeFrame, ProbePipe, ProbeVariant};
use powerz_protocol::transport::{Error, TimeoutDirection, Transport};

/// The longest frame traced whole; longer ones are cut to [`TRACE_HEAD`] bytes.
const TRACE_WHOLE_MAX: usize = 512;

/// How many leading bytes of a cut frame are traced.
const TRACE_HEAD: usize = 64;

/// Wraps a transport and writes each frame sent as `> [<len>] <hex>`, each
/// frame received as `< [<len>] <hex>` and each frame the guard refused
/// before sending as `x [<len>] <hex>` (one line per frame) to `sink`. The
/// byte length comes right after the marker, so it survives cutting a line
/// after its first bytes. A frame over 512 bytes (`TRACE_WHOLE_MAX`) is
/// shortened to its first 64 bytes (`TRACE_HEAD`) plus ` … (+M bytes)`.
#[derive(Debug)]
pub struct TraceTransport<T, W> {
    inner: T,
    sink: W,
}

impl<T: Transport, W: Write> TraceTransport<T, W> {
    /// Trace `inner` into `sink`.
    pub fn new(inner: T, sink: W) -> TraceTransport<T, W> {
        TraceTransport { inner, sink }
    }

    /// The wrapped transport.
    pub fn inner(&self) -> &T {
        &self.inner
    }
}

impl<T: Transport, W: Write> TraceTransport<T, W> {
    /// Write one `marker [len] hex` line; trace I/O errors never fail the
    /// transport. A frame over [`TRACE_WHOLE_MAX`] bytes is cut to its first
    /// [`TRACE_HEAD`] bytes plus ` … (+M bytes)` naming what was left out.
    fn log(&mut self, marker: char, frame: &[u8]) {
        let shown = if frame.len() > TRACE_WHOLE_MAX {
            &frame[..TRACE_HEAD]
        } else {
            frame
        };
        let mut line = String::with_capacity(32 + shown.len() * 3);
        line.push(marker);
        line.push_str(&format!(" [{}]", frame.len()));
        for b in shown {
            line.push_str(&format!(" {b:02x}"));
        }
        if shown.len() < frame.len() {
            line.push_str(&format!(" … (+{} bytes)", frame.len() - shown.len()));
        }
        line.push('\n');
        let _ = self.sink.write_all(line.as_bytes());
        let _ = self.sink.flush();
    }

    /// Trace one request/reply exchange: `x` when the frame was refused
    /// before any byte was written (never "sent"), else `>` and, on
    /// success, `<` with the reply.
    fn log_exchange(
        &mut self,
        request: &[u8],
        result: Result<Vec<u8>, Error>,
    ) -> Result<Vec<u8>, Error> {
        match result {
            Err(
                e @ (Error::Forbidden { .. }
                | Error::UnsupportedOnHid
                | Error::UnsupportedOnCdc { .. }),
            ) => {
                self.log('x', request);
                Err(e)
            }
            result => {
                self.log('>', request);
                let reply = result?;
                self.log('<', &reply);
                Ok(reply)
            }
        }
    }
}

impl<T: Transport, W: Write> Transport for TraceTransport<T, W> {
    fn transact(&mut self, request: &[u8], timeout: Duration) -> Result<Vec<u8>, Error> {
        let result = self.inner.transact(request, timeout);
        self.log_exchange(request, result)
    }

    fn read(&mut self, timeout: Duration) -> Result<Vec<u8>, Error> {
        let frame = self.inner.read(timeout)?;
        self.log('<', &frame);
        Ok(frame)
    }

    /// The record-table write (the delete path), traced like [`transact`](Self::transact).
    fn transact_record_table(
        &mut self,
        request: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, Error> {
        let result = self.inner.transact_record_table(request, timeout);
        self.log_exchange(request, result)
    }

    /// The settings write, traced like [`transact`](Self::transact).
    fn transact_settings(&mut self, request: &[u8], timeout: Duration) -> Result<Vec<u8>, Error> {
        let result = self.inner.transact_settings(request, timeout);
        self.log_exchange(request, result)
    }

    /// A logo flash chunk, traced (plaintext) like [`transact`](Self::transact).
    fn transact_logo_chunk(&mut self, plain: &[u8], timeout: Duration) -> Result<Vec<u8>, Error> {
        let result = self.inner.transact_logo_chunk(plain, timeout);
        self.log_exchange(plain, result)
    }

    /// The startup-duration write (SET_DATA 0x1C) of the logo paths, traced like [`transact`](Self::transact).
    fn transact_logo_flag(&mut self, frame: &[u8], timeout: Duration) -> Result<Vec<u8>, Error> {
        let result = self.inner.transact_logo_flag(frame, timeout);
        self.log_exchange(frame, result)
    }

    fn recover(&mut self) -> Result<(), Error> {
        self.inner.recover()
    }

    /// ADCNEW requests (`02 <att>`, `01`, `03`) are traced like frames:
    /// `>` once written, `x` when refused before sending.
    fn adcnew_send(&mut self, request: powerz_protocol::adcnew::Request) -> Result<(), Error> {
        let bytes = request.encode();
        match self.inner.adcnew_send(request) {
            Err(e @ (Error::AdcnewNeedsCdc | Error::Forbidden { .. })) => {
                self.log('x', &bytes);
                Err(e)
            }
            result => {
                self.log('>', &bytes);
                result
            }
        }
    }

    fn adcnew_frames(&mut self) -> Result<Vec<powerz_protocol::adcnew::Frame>, Error> {
        self.inner.adcnew_frames()
    }

    fn adcnew_counters(&self) -> powerz_protocol::adcnew::AdcnewCounters {
        self.inner.adcnew_counters()
    }

    fn last_timeout_direction(&self) -> Option<TimeoutDirection> {
        self.inner.last_timeout_direction()
    }
}

/// A probe variant's frame, traced like [`Transport::transact`].
impl<T: ProbePipe, W: Write> ProbePipe for TraceTransport<T, W> {
    fn probe_variant(
        &mut self,
        variant: ProbeVariant,
        frame: &ProbeFrame,
        timeout: Duration,
    ) -> Result<Vec<u8>, Error> {
        let result = self.inner.probe_variant(variant, frame, timeout);
        self.log_exchange(frame.bytes(), result)
    }
}

/// The flash path's raw writes (jumps, the descriptor, payload blocks):
/// `>` once written, `x` when the flash guard refused them before sending.
impl<T: FlashTransport, W: Write> FlashTransport for TraceTransport<T, W> {
    fn write_raw(&mut self, data: &[u8], timeout: Duration) -> Result<(), Error> {
        match self.inner.write_raw(data, timeout) {
            Err(e @ Error::Forbidden { .. }) => {
                self.log('x', data);
                Err(e)
            }
            result => {
                self.log('>', data);
                result
            }
        }
    }
}

/// A [`MeterOpener`] whose opened pipes are traced to stderr, for
/// `firmware jump` and `firmware flash` with `--trace`.
#[derive(Debug)]
pub struct TracedOpener<O>(pub O);

impl<O: MeterOpener> MeterOpener for TracedOpener<O> {
    type Pipe = TraceTransport<O::Pipe, std::io::Stderr>;

    fn open(&mut self) -> Result<Option<Meter<Self::Pipe>>, Error> {
        Ok(self.0.open()?.map(|m| Meter {
            mode: m.mode,
            model: m.model,
            pipe: TraceTransport::new(m.pipe, std::io::stderr()),
        }))
    }
}

/// Wraps a PDM serial port and writes each command written to it as a
/// `> <command>` line to `sink`, and each chunk read as a `< <text>` line.
#[derive(Debug)]
pub struct TracePort<P, W> {
    inner: P,
    sink: W,
}

impl<P: Read + Write, W: Write> TracePort<P, W> {
    /// Trace `inner` into `sink`.
    pub fn new(inner: P, sink: W) -> TracePort<P, W> {
        TracePort { inner, sink }
    }
}

impl<P: Read, W: Write> Read for TracePort<P, W> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n > 0 {
            // Printable ASCII as is; `\n` and other bytes escaped, so binary
            // capability blocks and frames stay on one trace line.
            let text: String = buf
                .get(..n)
                .unwrap_or_default()
                .iter()
                .map(|&b| match b {
                    b'\n' => "\\n".to_string(),
                    0x20..=0x7e => (b as char).to_string(),
                    _ => format!("\\x{b:02x}"),
                })
                .collect();
            // Trace I/O errors never fail the port.
            let _ = writeln!(self.sink, "< {text}");
            let _ = self.sink.flush();
        }
        Ok(n)
    }
}

impl<P: Write, W: Write> Write for TracePort<P, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        let text = String::from_utf8_lossy(buf.get(..n).unwrap_or_default());
        // Trace I/O errors never fail the port.
        let _ = writeln!(self.sink, "> {}", text.trim_end());
        let _ = self.sink.flush();
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A port that answers every read with `reply` once.
    struct Echo {
        reply: Vec<u8>,
    }

    impl Read for Echo {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.reply.len().min(buf.len());
            buf[..n].copy_from_slice(&self.reply[..n]);
            self.reply.drain(..n);
            Ok(n)
        }
    }

    impl Write for Echo {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    // ---- AC-PR41FT.2: replies are visible in --trace, binary bytes escaped ----

    #[test]
    fn received_bytes_are_traced_as_escaped_text() {
        let mut sink = Vec::new();
        {
            let mut p = TracePort::new(
                Echo {
                    reply: b"pdo:4\x0b\nok\n".to_vec(),
                },
                &mut sink,
            );
            p.write_all(b"entry pd").unwrap();
            let mut buf = [0u8; 64];
            let _ = p.read(&mut buf).unwrap();
        }
        let text = String::from_utf8(sink).unwrap();
        assert_eq!(text, "> entry pd\n< pdo:4\\x0b\\nok\\n\n");
    }
    /// A flash pipe that refuses one raw frame type and counts recovers.
    #[derive(Default)]
    struct Pipe {
        refuse: Option<u8>,
        recovers: usize,
    }

    impl Transport for Pipe {
        fn transact(&mut self, _request: &[u8], _timeout: Duration) -> Result<Vec<u8>, Error> {
            Ok(vec![0x05, 0x01, 0x00, 0x00])
        }

        fn read(&mut self, _timeout: Duration) -> Result<Vec<u8>, Error> {
            Err(Error::Timeout)
        }

        fn recover(&mut self) -> Result<(), Error> {
            self.recovers += 1;
            Ok(())
        }
    }

    impl FlashTransport for Pipe {
        fn write_raw(&mut self, data: &[u8], _timeout: Duration) -> Result<(), Error> {
            match self.refuse {
                Some(ty) if data.first() == Some(&ty) => Err(Error::Forbidden { ty }),
                _ => Ok(()),
            }
        }
    }

    const T: Duration = Duration::from_millis(10);

    // ---- AC-V9SK56.8: raw writes of the flash path are traced ----

    #[test]
    fn raw_writes_are_traced_as_sent_and_refused_ones_as_refused() {
        let mut sink = Vec::new();
        {
            let pipe = Pipe {
                refuse: Some(0x42),
                ..Pipe::default()
            };
            let mut t = TraceTransport::new(pipe, &mut sink);
            t.write_raw(&[0x09, 0x01, 0x00, 0x00], T).unwrap();
            assert!(t.write_raw(&[0x42, 0x02], T).is_err());
        }
        let text = String::from_utf8(sink).unwrap();
        assert_eq!(text, "> [4] 09 01 00 00\nx [2] 42 02\n");
    }

    #[test]
    fn recover_reaches_the_wrapped_transport() {
        let mut t = TraceTransport::new(Pipe::default(), Vec::new());
        t.recover().unwrap();
        assert_eq!(t.inner().recovers, 1);
    }

    // ---- AC-R1ST8Z.6: wrappers forward the two logo paths ----

    /// Records which path each frame arrived on.
    #[derive(Default)]
    struct LogoProbe {
        calls: Vec<(&'static str, Vec<u8>)>,
    }

    impl Transport for LogoProbe {
        fn transact(&mut self, request: &[u8], _t: Duration) -> Result<Vec<u8>, Error> {
            self.calls.push(("transact", request.to_vec()));
            Ok(vec![0x07, 0x00, 0x00, 0x00])
        }
        fn read(&mut self, _t: Duration) -> Result<Vec<u8>, Error> {
            Err(Error::Timeout)
        }
        fn transact_logo_chunk(&mut self, plain: &[u8], _t: Duration) -> Result<Vec<u8>, Error> {
            self.calls.push(("logo_chunk", plain.to_vec()));
            Ok(vec![0x07, 0x00, 0x00, 0x00])
        }
        fn transact_logo_flag(&mut self, frame: &[u8], _t: Duration) -> Result<Vec<u8>, Error> {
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

    #[test]
    fn r1st8z_trace_transport_forwards_the_logo_paths() {
        let mut sink = Vec::new();
        {
            let mut t = TraceTransport::new(LogoProbe::default(), &mut sink);
            t.transact_logo_chunk(&logo_chunk_plain(), T).unwrap();
            t.transact_logo_flag(&LOGO_FLAG, T).unwrap();
            assert_eq!(t.inner().calls, logo_calls());
        }
        let text = String::from_utf8(sink).unwrap();
        assert_eq!(
            text.lines().filter(|l| l.starts_with('>')).count(),
            2,
            "{text}"
        );
    }
}

#[cfg(test)]
mod shortening_tests {
    //! FR 0F94CE: frames over 512 bytes are traced as their first 64 bytes
    //! and a note of how many were left out; shorter ones stay whole.

    use super::*;
    use powerz_protocol::session::{ProbeFrame, ProbeVariant};

    const T: Duration = Duration::from_millis(10);

    /// `n` bytes of a pattern that is not constant, so the head is checked.
    fn frame(n: usize, seed: u8) -> Vec<u8> {
        (0..n)
            .map(|i| (i as u8).wrapping_mul(7).wrapping_add(seed))
            .collect()
    }

    /// Space-separated lowercase hex, written by hand here.
    fn hex(bytes: &[u8]) -> String {
        bytes
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The expected whole line.
    fn whole(marker: char, bytes: &[u8]) -> String {
        format!("{marker} [{}] {}\n", bytes.len(), hex(bytes))
    }

    /// The expected shortened line.
    fn cut(marker: char, bytes: &[u8]) -> String {
        format!(
            "{marker} [{}] {} … (+{} bytes)\n",
            bytes.len(),
            hex(&bytes[..64]),
            bytes.len() - 64
        )
    }

    /// A pipe whose replies and refusals the test sets.
    #[derive(Default)]
    struct Long {
        reply: Vec<u8>,
        read: Vec<u8>,
        refuse: bool,
    }

    impl Long {
        fn answer(&self) -> Result<Vec<u8>, Error> {
            if self.refuse {
                Err(Error::Forbidden { ty: 0x7E })
            } else {
                Ok(self.reply.clone())
            }
        }
    }

    impl Transport for Long {
        fn transact(&mut self, _r: &[u8], _t: Duration) -> Result<Vec<u8>, Error> {
            self.answer()
        }
        fn read(&mut self, _t: Duration) -> Result<Vec<u8>, Error> {
            Ok(self.read.clone())
        }
        fn transact_record_table(&mut self, _r: &[u8], _t: Duration) -> Result<Vec<u8>, Error> {
            self.answer()
        }
        fn transact_settings(&mut self, _r: &[u8], _t: Duration) -> Result<Vec<u8>, Error> {
            self.answer()
        }
        fn transact_logo_chunk(&mut self, _p: &[u8], _t: Duration) -> Result<Vec<u8>, Error> {
            self.answer()
        }
        fn transact_logo_flag(&mut self, _f: &[u8], _t: Duration) -> Result<Vec<u8>, Error> {
            self.answer()
        }
    }

    impl FlashTransport for Long {
        fn write_raw(&mut self, data: &[u8], _t: Duration) -> Result<(), Error> {
            if self.refuse {
                Err(Error::Forbidden {
                    ty: data.first().copied().unwrap_or(0),
                })
            } else {
                Ok(())
            }
        }
    }

    impl ProbePipe for Long {
        fn probe_variant(
            &mut self,
            _v: ProbeVariant,
            _f: &ProbeFrame,
            _t: Duration,
        ) -> Result<Vec<u8>, Error> {
            self.answer()
        }
    }

    /// Run `f` on a traced `pipe` and return what was traced.
    fn traced(pipe: Long, f: impl FnOnce(&mut TraceTransport<Long, &mut Vec<u8>>)) -> String {
        let mut sink = Vec::new();
        {
            let mut t = TraceTransport::new(pipe, &mut sink);
            f(&mut t);
        }
        String::from_utf8(sink).unwrap()
    }

    // ---- AC-0F94CE.1: at most 512 bytes stays whole ----

    #[test]
    fn f94ce_a_sent_frame_of_512_bytes_is_printed_whole() {
        let data = frame(512, 1);
        let text = traced(Long::default(), |t| t.write_raw(&data, T).unwrap());
        assert_eq!(text, whole('>', &data));
    }

    #[test]
    fn f94ce_a_received_frame_of_512_bytes_is_printed_whole() {
        let data = frame(512, 2);
        let pipe = Long {
            read: data.clone(),
            ..Long::default()
        };
        let text = traced(pipe, |t| {
            t.read(T).unwrap();
        });
        assert_eq!(text, whole('<', &data));
    }

    #[test]
    fn f94ce_a_short_frame_is_printed_whole() {
        let data = frame(68, 3);
        let text = traced(Long::default(), |t| t.write_raw(&data, T).unwrap());
        assert_eq!(text, whole('>', &data));
    }

    // ---- AC-0F94CE.2: over 512 bytes is cut to 64 plus the note ----

    #[test]
    fn f94ce_a_frame_of_513_bytes_is_cut_to_64_and_the_count_left_out() {
        let data = frame(513, 4);
        let text = traced(Long::default(), |t| t.write_raw(&data, T).unwrap());
        assert_eq!(text, cut('>', &data));
        assert!(text.ends_with(" … (+449 bytes)\n"), "{text}");
    }

    #[test]
    fn f94ce_a_4080_byte_payload_block_keeps_its_length_and_names_4016_left_out() {
        let data = frame(4080, 5);
        let text = traced(Long::default(), |t| t.write_raw(&data, T).unwrap());
        assert!(text.starts_with("> [4080] "), "{text}");
        assert!(text.ends_with(" … (+4016 bytes)\n"), "{text}");
        assert_eq!(text, cut('>', &data));
    }

    // ---- AC-0F94CE.3: every marker, every path ----

    #[test]
    fn f94ce_transact_cuts_a_long_request_and_a_long_reply() {
        let req = frame(600, 6);
        let reply = frame(700, 7);
        let pipe = Long {
            reply: reply.clone(),
            ..Long::default()
        };
        let text = traced(pipe, |t| {
            t.transact(&req, T).unwrap();
        });
        assert_eq!(text, format!("{}{}", cut('>', &req), cut('<', &reply)));
    }

    #[test]
    fn f94ce_a_long_read_is_cut() {
        let data = frame(1000, 8);
        let pipe = Long {
            read: data.clone(),
            ..Long::default()
        };
        let text = traced(pipe, |t| {
            t.read(T).unwrap();
        });
        assert_eq!(text, cut('<', &data));
    }

    #[test]
    fn f94ce_a_long_refused_request_is_cut() {
        let req = frame(600, 9);
        let pipe = Long {
            refuse: true,
            ..Long::default()
        };
        let text = traced(pipe, |t| assert!(t.transact(&req, T).is_err()));
        assert_eq!(text, cut('x', &req));
    }

    #[test]
    fn f94ce_a_long_refused_raw_write_is_cut() {
        let data = frame(4080, 10);
        let pipe = Long {
            refuse: true,
            ..Long::default()
        };
        let text = traced(pipe, |t| assert!(t.write_raw(&data, T).is_err()));
        assert_eq!(text, cut('x', &data));
    }

    #[test]
    fn f94ce_a_long_probe_variant_reply_is_cut() {
        let reply = frame(600, 11);
        let pipe = Long {
            reply: reply.clone(),
            ..Long::default()
        };
        let connect = ProbeFrame::connect(1);
        let text = traced(pipe, |t| {
            t.probe_variant(ProbeVariant::InBeforeOut, &connect, T)
                .unwrap();
        });
        assert_eq!(
            text,
            format!("{}{}", whole('>', connect.bytes()), cut('<', &reply))
        );
    }

    #[test]
    fn f94ce_the_record_table_settings_and_logo_paths_cut_long_frames() {
        let req = frame(800, 12);
        let reply = frame(4, 13);
        let pipe = Long {
            reply: reply.clone(),
            ..Long::default()
        };
        let text = traced(pipe, |t| {
            t.transact_record_table(&req, T).unwrap();
            t.transact_settings(&req, T).unwrap();
            t.transact_logo_chunk(&req, T).unwrap();
            t.transact_logo_flag(&req, T).unwrap();
        });
        let one = format!("{}{}", cut('>', &req), whole('<', &reply));
        assert_eq!(text, one.repeat(4));
    }
}
