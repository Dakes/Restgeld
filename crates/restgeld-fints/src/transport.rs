//! The one place that opens a connection (add-fints-sync, design D4).
//!
//! Every message to a bank passes here, so this is where "only the bank" and "read only" are
//! enforced: only `https`, only the address the connection was made for, only segments that
//! read, and a budget per job. It also keeps the answers of the current job, from which the
//! adapter takes the raw statements.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use fints_client::{
    FinTSError, TransportKind,
    transport::{BoxFuture, Transport},
};
use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig},
};

use crate::wire;

/// The segments a read-only client sends: envelope, dialog, approval, balance, statements.
const ALLOWED: [&str; 14] = [
    "HNHBK", "HNHBS", "HNVSK", "HNVSD", "HNSHK", "HNSHA", "HKIDN", "HKVVB", "HKSYN", "HKTAN", "HKSAL", "HKCAZ",
    "HKKAZ", "HKEND",
];

const TIMEOUT: Duration = Duration::from_secs(60);

/// How much one job may send and receive; the library's paging has no bound of its own.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    pub(crate) messages: usize,
    pub(crate) answer_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { messages: 500, answer_bytes: 64 * 1024 * 1024 }
    }
}

/// Why a message was not sent. Never carries message content.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Refusal {
    #[error("the bank's address is not https")]
    NotHttps,
    #[error("the message is for another address than the connected bank's")]
    OtherAddress,
    #[error("the message holds the segment {0}, which restgeld never sends")]
    Segment(String),
    #[error("the message cannot be read: {0}")]
    Unreadable(wire::Malformed),
    #[error("the bank's answer does not end: more than {0} messages in one job")]
    Messages(usize),
    #[error("the bank's answer is too large: more than {0} bytes in one job")]
    Bytes(usize),
}

impl From<Refusal> for FinTSError {
    fn from(refusal: Refusal) -> Self {
        Self::transport(TransportKind::Config, refusal.to_string())
    }
}

#[derive(Debug, Default)]
struct Job {
    messages: usize,
    answer_bytes: usize,
    answers: Vec<Vec<u8>>,
    /// The budget stopped the job: the bank's answer did not end within it.
    over_budget: bool,
}

/// Carries messages to one bank address and nowhere else.
#[derive(Debug)]
pub(crate) struct BankTransport {
    url: String,
    agent: Agent,
    limits: Limits,
    job: Mutex<Job>,
    /// For the check tool: segment names and return code numbers per message, when switched on.
    trace: Mutex<Option<Vec<String>>>,
}

impl BankTransport {
    /// A transport for `url`, trusting Mozilla's root CAs compiled into the app.
    pub(crate) fn new(url: &str) -> Result<Self, Refusal> {
        Self::with(url, RootCerts::WebPki, Limits::default())
    }

    fn with(url: &str, roots: RootCerts, limits: Limits) -> Result<Self, Refusal> {
        if !url.starts_with("https://") {
            return Err(Refusal::NotHttps);
        }
        let tls = TlsConfig::builder().root_certs(roots).unversioned_rustls_crypto_provider(crypto_provider()).build();
        let agent = Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .proxy(None)
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            .user_agent("restgeld")
            .tls_config(tls)
            .build()
            .new_agent();
        Ok(Self { url: url.to_owned(), agent, limits, job: Mutex::default(), trace: Mutex::default() })
    }

    fn job(&self) -> MutexGuard<'_, Job> {
        self.job.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts a job: a fresh budget, no answers kept.
    pub(crate) fn begin_job(&self) {
        *self.job() = Job::default();
    }

    /// The answers received since the job began, in order.
    pub(crate) fn take_answers(&self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.job().answers)
    }

    /// Whether the job's budget stopped it ([`Refusal::Messages`], [`Refusal::Bytes`]).
    pub(crate) fn over_budget(&self) -> bool {
        self.job().over_budget
    }

    /// Stops the job for its budget.
    fn over(&self, refusal: Refusal, note: &'static str) -> Refusal {
        self.job().over_budget = true;
        self.remark(note);
        refusal
    }

    /// Starts noting, per message, the segment names and return code numbers (never texts).
    pub(crate) fn trace(&self) {
        *self.trace.lock().unwrap_or_else(PoisonError::into_inner) = Some(Vec::new());
    }

    /// The lines noted since the last call.
    pub(crate) fn take_trace(&self) -> Vec<String> {
        self.trace.lock().unwrap_or_else(PoisonError::into_inner).as_mut().map_or_else(Vec::new, std::mem::take)
    }

    /// Notes a decision of restgeld's own among the messages, for the error log.
    pub(crate) fn remark(&self, text: &'static str) {
        if let Some(lines) = self.trace.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            lines.push(format!("note: {text}"));
        }
    }

    /// Notes restgeld's `label` and a text made safe by `debug::masked`, for the detailed error
    /// log.
    #[cfg(feature = "debug-log")]
    pub(crate) fn remark_masked(&self, label: &str, text: &str) {
        if let Some(lines) = self.trace.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            lines.push(format!("note: {label}: {}", crate::debug::masked(text)));
        }
    }

    fn note(&self, direction: &str, message: &[u8]) {
        if let Some(lines) = self.trace.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            lines.push(format!("{direction} {}", summary(message)));
            #[cfg(feature = "debug-log")]
            lines.extend(crate::debug::message(message).into_iter().map(|line| format!("    | {line}")));
        }
    }

    fn check(&self, url: &str, message: &[u8]) -> Result<(), Refusal> {
        if url != self.url {
            return Err(Refusal::OtherAddress);
        }
        for segment in wire::segments(message).map_err(Refusal::Unreadable)? {
            if !ALLOWED.contains(&segment.name()) {
                return Err(Refusal::Segment(segment.name().to_owned()));
            }
        }
        {
            let mut job = self.job();
            if job.messages < self.limits.messages {
                job.messages += 1;
                return Ok(());
            }
        }
        let note = "the bank's answer did not end within the job's budget of messages";
        Err(self.over(Refusal::Messages(self.limits.messages), note))
    }

    fn exchange(&self, url: &str, message: &[u8]) -> Result<Vec<u8>, FinTSError> {
        self.check(url, message)?;
        self.note("sent:", message);
        let mut response = self
            .agent
            .post(url)
            .header("Content-Type", "text/plain")
            .send(STANDARD.encode(message).as_bytes())
            .map_err(transport_error)?;
        let status = response.status().as_u16();
        if status != 200 {
            // The body of an error page is not ours to pass on.
            return Err(FinTSError::Http { status, message: String::new() });
        }
        let too_large = || {
            let note = "the bank's answer is larger than the job's budget of bytes";
            self.over(Refusal::Bytes(self.limits.answer_bytes), note)
        };
        // Base64 is a third larger than the answer; twice the budget is room enough.
        let limit = self.limits.answer_bytes.saturating_mul(2) as u64;
        let mut body = match response.body_mut().with_config().limit(limit).read_to_vec() {
            Ok(body) => body,
            Err(ureq::Error::BodyExceedsLimit(_)) => return Err(too_large().into()),
            Err(error) => return Err(transport_error(error)),
        };
        // Some banks wrap the base64 text into lines.
        body.retain(|byte| !byte.is_ascii_whitespace());
        let answer = STANDARD
            .decode(&body)
            .map_err(|_| FinTSError::transport(TransportKind::Decode, "the bank's answer is not base64"))?;
        self.note("got: ", &answer);

        {
            let mut job = self.job();
            job.answer_bytes += answer.len();
            if job.answer_bytes <= self.limits.answer_bytes {
                job.answers.push(answer.clone());
                return Ok(answer);
            }
        }
        Err(too_large().into())
    }
}

/// Whether `segment` has the shape of a `FinTS` segment: a header with number and version, and a
/// name of `H`, or `D` for the segments of the Deutsche Kreditwirtschaft, then `K` (customer),
/// `I` (bank) or `N` (envelope), three capitals and an `S` for a parameter segment (`HNHBK`,
/// `HKCAZ`, `HIRMG`, `HITANS`, `DIKKUS`).
fn segment_shaped(segment: &wire::Segment<'_>) -> bool {
    let name = segment.name().as_bytes();
    let named = (name.len() == 5 || (name.len() == 6 && name[5] == b'S'))
        && matches!(name[0], b'H' | b'D')
        && matches!(name[1], b'K' | b'I' | b'N')
        && name[2..5].iter().all(u8::is_ascii_uppercase);
    let elements = segment.elements().unwrap_or_default();
    let header = elements.first().and_then(|header| wire::members(header).ok()).unwrap_or_default();
    let number = |member: Option<&&[u8]>| member.is_some_and(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit));
    named && number(header.get(1)) && number(header.get(2))
}

/// One message as segment names, with the return code numbers after a feedback segment.
fn summary(message: &[u8]) -> String {
    let Ok(segments) = wire::segments(message) else { return "(unreadable)".to_owned() };
    let mut parts = Vec::new();
    for segment in segments {
        // Only what has the shape of a segment or a return code: a broken answer must not bring
        // a value of the bank's into the error log.
        let name = segment.name();
        let shaped = segment_shaped(&segment);
        let mut part = if shaped { name.to_owned() } else { "?".to_owned() };
        if shaped && matches!(name, "HIRMG" | "HIRMS") {
            for element in segment.elements().unwrap_or_default().iter().skip(1) {
                let code = wire::members(element).ok().and_then(|members| members.first().copied()).unwrap_or_default();
                let code = if code.len() == 4 && code.iter().all(u8::is_ascii_digit) { code } else { b"?" };
                part.push(' ');
                part.push_str(&String::from_utf8_lossy(code));
            }
        }
        parts.push(part);
    }
    parts.join(", ")
}

/// The TLS crypto of the app. rustls deprecates ring for lacking post-quantum key exchange;
/// its replacement aws-lc-rs needs NASM on the Windows runner (design D4).
#[allow(deprecated)]
fn crypto_provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Maps the HTTP client's errors to the library's, without any text from the bank.
#[allow(clippy::needless_pass_by_value)] // the signature `map_err` wants
fn transport_error(error: ureq::Error) -> FinTSError {
    use ureq::Error as E;
    // A failed handshake arrives as an I/O error that wraps the TLS error.
    let tls_inside = matches!(
        &error,
        E::Io(io) if io.get_ref().and_then(|inner| inner.downcast_ref::<rustls::Error>()).is_some()
    );
    let kind = match error {
        _ if tls_inside => TransportKind::Tls,
        E::Timeout(_) => return FinTSError::Timeout,
        E::StatusCode(status) => return FinTSError::Http { status, message: String::new() },
        E::BodyExceedsLimit(limit) => {
            return FinTSError::transport(TransportKind::Config, format!("the bank's answer is over {limit} bytes"));
        }
        E::HostNotFound => TransportKind::Dns,
        E::ConnectionFailed => TransportKind::Connect,
        E::Tls(_) | E::Rustls(_) | E::Pem(_) | E::TlsRequired => TransportKind::Tls,
        E::RequireHttpsOnly(_) | E::BadUri(_) | E::InvalidProxyUrl | E::ConnectProxyFailed(_) => TransportKind::Config,
        _ => TransportKind::Io,
    };
    let message = match kind {
        TransportKind::Dns => "the bank's server name was not found",
        TransportKind::Connect => "no connection to the bank's server",
        TransportKind::Tls => "the bank's certificate is not trusted or the secure connection failed",
        TransportKind::Config => "the request to the bank could not be made",
        _ => "the connection to the bank broke",
    };
    FinTSError::transport(kind, message)
}

impl Transport for BankTransport {
    // Blocking on purpose: the caller runs each step on a background thread (design D5).
    fn send<'a>(&'a self, url: &'a str, message: &'a [u8]) -> BoxFuture<'a, fints_client::Result<Vec<u8>>> {
        Box::pin(std::future::ready(self.exchange(url, message)))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
    };

    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use fints_client::{FinTSError, TransportKind, transport::Transport};
    use ureq::tls::{Certificate, RootCerts};

    use super::{BankTransport, Limits, Refusal};
    use crate::block_on;

    const INIT: &[u8] = b"HNHBK:1:3+000000000070+300+0+1'HKIDN:2:2+280:12345678+9999999999+0+0'HNHBS:3:1+1'";

    /// Makes the answer to a message from the message and the number of requests before it.
    pub(crate) type Script = Arc<dyn Fn(&[u8], usize) -> Vec<u8> + Send + Sync>;

    /// What the test bank answers to every request.
    #[derive(Clone)]
    pub(crate) enum Reply {
        Answer(Vec<u8>),
        Redirect,
        Script(Script),
    }

    /// A local HTTPS server with a certificate made for the test. Returns its address, the
    /// certificate and a counter of the requests it saw.
    pub(crate) fn bank(reply: Reply) -> (String, Vec<u8>, Arc<AtomicUsize>) {
        let key = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
        let certificate = key.cert.der().to_vec();
        let private = rustls::pki_types::PrivateKeyDer::try_from(key.signing_key.serialize_der()).unwrap();
        let config = rustls::ServerConfig::builder_with_provider(super::crypto_provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![key.cert.der().clone()], private)
            .unwrap();
        let config = Arc::new(config);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("https://localhost:{}/fints", listener.local_addr().unwrap().port());
        let requests = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&requests);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let (Ok(stream), Ok(tls)) = (stream, rustls::ServerConnection::new(Arc::clone(&config))) else {
                    continue;
                };
                // A thread per connection: the client may open a second one while the first idles.
                let (reply, seen) = (reply.clone(), Arc::clone(&seen));
                thread::spawn(move || serve(stream, tls, &reply, &seen));
            }
        });
        (url, certificate, requests)
    }

    fn serve(mut stream: TcpStream, mut tls: rustls::ServerConnection, reply: &Reply, seen: &AtomicUsize) {
        let mut stream = rustls::Stream::new(&mut tls, &mut stream);
        // One connection may carry several requests.
        while let Some(request) = read_request(&mut stream) {
            let before = seen.fetch_add(1, Ordering::SeqCst);
            let answer = match reply {
                Reply::Answer(answer) => Some(answer.clone()),
                Reply::Script(script) => Some(script(&STANDARD.decode(request).unwrap(), before)),
                Reply::Redirect => None,
            };
            let response = match answer {
                Some(answer) => {
                    // Wrapped into lines, as some banks do.
                    let body = STANDARD.encode(answer);
                    let lines: Vec<&str> =
                        body.as_bytes().chunks(20).map(|c| std::str::from_utf8(c).unwrap()).collect();
                    let body = lines.join("\r\n");
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len())
                }
                None => "HTTP/1.1 302 Found\r\nLocation: https://localhost:1/elsewhere\r\nContent-Length: 0\r\n\r\n"
                    .to_owned(),
            };
            if stream.write_all(response.as_bytes()).is_err() {
                break;
            }
        }
    }

    /// Reads one HTTP request and returns its body; `None` when the client closed the connection.
    fn read_request(stream: &mut impl Read) -> Option<Vec<u8>> {
        let mut request = Vec::new();
        let mut byte = [0u8];
        while !request.ends_with(b"\r\n\r\n") {
            if stream.read(&mut byte).ok()? == 0 {
                return None;
            }
            request.push(byte[0]);
        }
        let head = String::from_utf8_lossy(&request).to_lowercase();
        let length: usize = head.lines().find_map(|line| line.strip_prefix("content-length:"))?.trim().parse().ok()?;
        let mut body = vec![0u8; length];
        stream.read_exact(&mut body).ok()?;
        Some(body)
    }

    pub(crate) fn trusting(url: &str, certificate: &[u8], limits: Limits) -> BankTransport {
        let roots = RootCerts::Specific(Arc::new(vec![Certificate::from_der(certificate).to_owned()]));
        BankTransport::with(url, roots, limits).unwrap()
    }

    // bank-sync: Error log / Nothing personal in the log
    #[test]
    fn trace_holds_segment_names_and_code_numbers_only() {
        let answer = b"HNHBK:1:3+1'HIRMG:2:2+3060::Bitte beachten, Frau Mustermann+0010::Angenommen'\
            HIRMS:3:2:3+9942::PIN falsch'HIRMS:4:2:3+Erika::Mustermann'Mustermann:5:1+x'HNHBS:6:1+1'";
        assert_eq!(
            super::summary(answer),
            "HNHBK, HIRMG 3060 0010, HIRMS 9942, HIRMS ?, ?, HNHBS",
            "texts, a code that is no code and a name that is no segment name stay out"
        );
        // A stray quote in a text makes the rest of it a segment of its own: a short word in
        // capitals of the bank's is no segment name, nor is one without number and version.
        let broken = b"HNHBK:1:3+1'HIRMS:2:2:3+3040::Frau O'BRIEN:3:1'ERIKA+x'MUSTER:2:1'DIKKUS:4:1:3+1'\
            HITANS:5:7:4+1'HIRMS+9010::x'HKXX9:6:1+1'HIRMS:7:2:3+0020::y:'HNHBS:8:1+1'";
        assert_eq!(super::summary(broken), "HNHBK, HIRMS 3040, ?, ?, ?, DIKKUS, HITANS, ?, ?, HIRMS 0020, HNHBS");
        assert_eq!(super::summary(b"\xff\xfe"), "(unreadable)");
    }

    fn refusal(result: Result<Vec<u8>, FinTSError>) -> String {
        match result {
            Err(FinTSError::Transport { kind: TransportKind::Config, message }) => message,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn refuses_http() {
        assert_eq!(BankTransport::new("http://fints.musterbank.example/fints").unwrap_err(), Refusal::NotHttps);
    }

    #[test]
    fn message_and_answer_travel_as_base64() {
        let answer = b"HNHBK:1:3+000000000060+300+abc+1'HIRMG:2:2+0020::ok'HNHBS:3:1+1'".to_vec();
        let (url, certificate, requests) = bank(Reply::Answer(answer.clone()));
        let transport = trusting(&url, &certificate, Limits::default());
        assert_eq!(block_on(transport.send(&url, INIT)).unwrap(), answer);
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        // The answers of the job are kept for the adapter, and a new job starts empty.
        assert_eq!(transport.take_answers(), [answer]);
        assert_eq!(transport.take_answers(), Vec::<Vec<u8>>::new());
    }

    #[test]
    fn refuses_address_outside_directory() {
        let (url, certificate, requests) = bank(Reply::Answer(Vec::new()));
        let transport = trusting(&url, &certificate, Limits::default());
        let other = url.replace("/fints", "/other");
        let message = refusal(block_on(transport.send(&other, INIT)));
        assert_eq!(message, Refusal::OtherAddress.to_string());
        assert_eq!(requests.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn refuses_transfer_order() {
        let (url, certificate, requests) = bank(Reply::Answer(Vec::new()));
        let transport = trusting(&url, &certificate, Limits::default());
        // A transfer order inside the container, where real messages carry their orders.
        let inner = "HNSHK:2:4+PIN:1'HKCCS:3:1+DE00123456780000000001:MUSTDEXXXXX+urn?:x+@5@<xml>'HNSHA:4:2+1'";
        let order =
            format!("HNHBK:1:3+1+300+abc+2'HNVSK:998:3+PIN:1'HNVSD:999:1+@{}@{inner}'HNHBS:5:1+2'", inner.len());
        let message = refusal(block_on(transport.send(&url, order.as_bytes())));
        assert_eq!(message, Refusal::Segment("HKCCS".to_owned()).to_string());
        // An unreadable message is refused as well.
        refusal(block_on(transport.send(&url, b"HNHBK:1:3+@99@x'")));
        assert_eq!(requests.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn does_not_follow_redirect() {
        let (url, certificate, requests) = bank(Reply::Redirect);
        let transport = trusting(&url, &certificate, Limits::default());
        match block_on(transport.send(&url, INIT)) {
            Err(FinTSError::Http { status: 302, .. }) => {}
            other => panic!("expected the redirect as an error, got {other:?}"),
        }
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        assert_eq!(transport.take_answers(), Vec::<Vec<u8>>::new());
    }

    #[test]
    fn untrusted_certificate_is_tls_error() {
        let (url, _, requests) = bank(Reply::Answer(Vec::new()));
        // Mozilla's root CAs do not know the test certificate.
        let transport = BankTransport::new(&url).unwrap();
        match block_on(transport.send(&url, INIT)) {
            Err(FinTSError::Transport { kind: TransportKind::Tls, .. }) => {}
            other => panic!("expected a TLS error, got {other:?}"),
        }
        assert_eq!(requests.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn job_budget_stops_endless_paging() {
        let answer = b"HNHBK:1:3+1'HNHBS:2:1+1'".to_vec();
        let (url, certificate, requests) = bank(Reply::Answer(answer.clone()));
        let transport = trusting(&url, &certificate, Limits { messages: 2, answer_bytes: 1024 });
        transport.trace();
        block_on(transport.send(&url, INIT)).unwrap();
        block_on(transport.send(&url, INIT)).unwrap();
        assert!(!transport.over_budget());
        let message = refusal(block_on(transport.send(&url, INIT)));
        assert_eq!(message, Refusal::Messages(2).to_string());
        assert_eq!(requests.load(Ordering::SeqCst), 2);
        assert!(transport.over_budget());
        let note = "note: the bank's answer did not end within the job's budget of messages";
        assert!(transport.take_trace().iter().any(|line| line == note));
        // A new job has a new budget.
        transport.begin_job();
        assert!(!transport.over_budget());
        block_on(transport.send(&url, INIT)).unwrap();

        let small = trusting(&url, &certificate, Limits { messages: 9, answer_bytes: answer.len() + 1 });
        block_on(small.send(&url, INIT)).unwrap();
        let message = refusal(block_on(small.send(&url, INIT)));
        assert_eq!(message, Refusal::Bytes(answer.len() + 1).to_string());
        assert!(small.over_budget());
        // One answer far over the budget is not read to its end.
        let tiny = trusting(&url, &certificate, Limits { messages: 9, answer_bytes: 4 });
        let message = refusal(block_on(tiny.send(&url, INIT)));
        assert_eq!(message, Refusal::Bytes(4).to_string());
        assert!(tiny.over_budget());
        assert_eq!(tiny.take_answers(), Vec::<Vec<u8>>::new());
    }
}
