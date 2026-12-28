//! Uploads through custom uploader definitions in ShareX's `.sxcu` format.
//!
//! Supported syntax: `{name}` and `{name:arg|arg}` with nesting and `\` escapes,
//! plus the older `$name:arg$` form of files written before ShareX 13.7.1.

use crate::transfer::{Cancelled, Progress, Stage};
use anyhow::{anyhow, bail, ensure, Context as _, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::io::{Cursor, Read, Seek, SeekFrom, Take};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const MAX_RESPONSE: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Uploader {
    pub version: String,
    pub name: String,
    pub destination_type: String,
    pub request_method: String,
    #[serde(rename = "RequestURL")]
    pub request_url: String,
    pub parameters: Map<String, Value>,
    pub headers: Map<String, Value>,
    pub body: String,
    pub arguments: Map<String, Value>,
    pub file_form_name: String,
    pub data: String,
    pub regex_list: Vec<String>,
    #[serde(rename = "URL")]
    pub url: String,
    #[serde(rename = "ThumbnailURL")]
    pub thumbnail_url: String,
    #[serde(rename = "DeletionURL")]
    pub deletion_url: String,
    pub error_message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Uploaded {
    pub url: String,
    pub deletion_url: Option<String>,
}

/// What is to be sent. It is read while it is sent, as recordings can be large.
pub struct Source {
    pub name: String,
    pub size: u64,
    data: Box<dyn Data>,
    /// If it is text, which some services want as such rather than in a file.
    text: Option<String>,
    progress: Arc<Progress>,
}

trait Data: Read + Seek + Send {}
impl<T: Read + Seek + Send> Data for T {}

impl Source {
    pub fn open(path: &Path) -> Result<Self> {
        let name = path.file_name().context("not a file")?.to_string_lossy().into_owned();
        let open = || {
            let file = std::fs::File::open(path)?;
            let size = file.metadata()?.len();
            std::io::Result::Ok((file, size))
        };
        let (file, size) = open().with_context(|| format!("cannot read {}", path.display()))?;
        Ok(Self { name, size, data: Box::new(file), text: None, progress: Arc::default() })
    }

    pub fn from_bytes(name: impl Into<String>, bytes: Vec<u8>) -> Self {
        let size = bytes.len() as u64;
        Self { name: name.into(), size, data: Box::new(Cursor::new(bytes)), text: None, progress: Arc::default() }
    }

    pub fn from_text(name: impl Into<String>, text: String) -> Self {
        Self { text: Some(text.clone()), ..Self::from_bytes(name, text.into_bytes()) }
    }

    /// Tells this how much of it was sent.
    pub fn watched_by(self, progress: Arc<Progress>) -> Self {
        Self { progress, ..self }
    }

    pub(crate) fn progress(&self) -> Arc<Progress> {
        self.progress.clone()
    }

    /// To send it. Fails as soon as the upload is stopped.
    pub(crate) fn reader(&mut self) -> std::io::Result<Reader<'_>> {
        self.progress.begin(self.size);
        Ok(Reader { sends: true, ..self.preview()? })
    }

    /// To look at it before it is sent.
    pub(crate) fn preview(&mut self) -> std::io::Result<Reader<'_>> {
        self.data.seek(SeekFrom::Start(0))?;
        Ok(Reader { data: (&mut self.data).take(self.size), progress: &self.progress, sends: false })
    }
}

/// From the beginning, and no more than there was, even if the file has grown.
pub(crate) struct Reader<'a> {
    data: Take<&'a mut Box<dyn Data>>,
    progress: &'a Progress,
    sends: bool,
}

/// Little enough for the progress to be smooth with a slow connection.
const STEP: usize = 1 << 15;

impl Read for Reader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.progress.check().map_err(std::io::Error::other)?;
        let room = buffer.len().min(STEP);
        let read = self.data.read(&mut buffer[..room])?;
        if self.sends {
            self.progress.advance(read);
        }
        Ok(read)
    }
}

struct Response {
    status: u16,
    url: String,
    headers: Vec<(String, String)>,
    body: String,
}

/// What a template may refer to.
#[derive(Clone, Copy, Default)]
struct Env<'a> {
    file_name: &'a str,
    /// The text to upload, if it is one.
    input: &'a str,
    response: Option<&'a Response>,
    within: Within,
}

/// What the result is a part of, where the name and the text must not end anything.
#[derive(Clone, Copy, Default)]
enum Within {
    #[default]
    Nothing,
    Address,
    Json,
    Xml,
}

impl Within {
    fn escape(self, text: String) -> String {
        match self {
            Within::Nothing => text,
            Within::Address => {
                let keep = |b: &u8| b.is_ascii_alphanumeric() || b"-._~".contains(b);
                text.bytes().map(|b| if keep(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
            }
            Within::Json => {
                let quoted = Value::String(text).to_string();
                quoted[1..quoted.len() - 1].to_owned()
            }
            Within::Xml => {
                let entity = |c: char| match c {
                    '&' => "&amp;".to_owned(),
                    '<' => "&lt;".to_owned(),
                    '>' => "&gt;".to_owned(),
                    '"' => "&quot;".to_owned(),
                    '\'' => "&apos;".to_owned(),
                    c => c.to_string(),
                };
                text.chars().map(entity).collect()
            }
        }
    }
}

impl Uploader {
    pub fn parse(json: &str) -> Result<Self> {
        let mut uploader: Self =
            serde_json::from_str(json.trim_start_matches('\u{feff}')).context("not a valid .sxcu file")?;
        ensure!(is_http(&uploader.request_url), "RequestURL must be an http or https address");
        if uploader.name.trim().is_empty() {
            uploader.name = host_of(&uploader.request_url).to_owned();
        }
        if uploader.uses_legacy_syntax() {
            uploader.modernise();
        }
        Ok(uploader)
    }

    pub fn imgur(client_id: &str) -> Self {
        let text = |s: &str| Value::String(s.to_owned());
        Self {
            version: "14.0.0".into(),
            name: "Imgur".into(),
            request_method: "POST".into(),
            request_url: "https://api.imgur.com/3/image".into(),
            headers: Map::from_iter([("Authorization".to_owned(), text(&format!("Client-ID {}", client_id.trim())))]),
            body: "MultipartFormData".into(),
            file_form_name: "image".into(),
            url: "{json:data.link}".into(),
            deletion_url: "https://imgur.com/delete/{json:data.deletehash}".into(),
            error_message: "{json:data.error}".into(),
            ..Self::default()
        }
    }

    /// Whether it has a place for text, rather than for files only.
    fn takes_text(&self) -> bool {
        let refers = |s: &str| s.to_ascii_lowercase().contains("{input}");
        let maps = [&self.parameters, &self.headers, &self.arguments];
        let mut values = maps.into_iter().flat_map(Map::values).filter_map(Value::as_str);
        refers(&self.request_url) || refers(&self.data) || values.any(refers)
    }

    /// `{}` syntax arrived with 13.7.1; files without a version predate it unless
    /// they contain no `$…$` at all.
    fn uses_legacy_syntax(&self) -> bool {
        let version: Vec<u32> = self.version.split('.').map(|p| p.parse().unwrap_or(0)).collect();
        version < vec![13, 7, 1]
    }

    fn modernise(&mut self) {
        let regexes = std::mem::take(&mut self.regex_list);
        let convert = |s: &mut String| *s = modernise(s, &regexes);
        for field in [
            &mut self.request_url,
            &mut self.data,
            &mut self.url,
            &mut self.thumbnail_url,
            &mut self.deletion_url,
            &mut self.error_message,
        ] {
            convert(field);
        }
        for map in [&mut self.parameters, &mut self.headers, &mut self.arguments] {
            for value in map.values_mut() {
                if let Value::String(s) = value {
                    convert(s);
                }
            }
        }
    }

    /// Sends the file and extracts the links from the reply. Blocks.
    pub fn upload(&self, source: &mut Source) -> Result<Uploaded> {
        let progress = source.progress();
        progress.check()?;
        progress.outcome(self.send(source, &progress))
    }

    fn send(&self, source: &mut Source, progress: &Progress) -> Result<Uploaded> {
        let file_name = &source.name.clone();
        let text = source.text.take().filter(|_| self.takes_text());
        let env = Env { file_name, input: text.as_deref().unwrap_or_default(), ..Env::default() };
        let mut url = expand(&self.request_url, &Env { within: Within::Address, ..env })?;
        let parameters = self.pairs(&self.parameters, &env)?;
        if !parameters.is_empty() {
            url.push(if url.contains('?') { '&' } else { '?' });
            url.push_str(&form_encode(&parameters));
        }
        // Sent as text, it is not sent as a file as well, unless there is a field for it.
        let with_file = text.is_none() || !self.file_form_name.is_empty();
        let body = self.body(file_name, with_file, &env)?;

        let method = if self.request_method.is_empty() { "POST" } else { &self.request_method };
        let mut request = ureq::http::Request::builder()
            .method(method.to_ascii_uppercase().as_str())
            .uri(&url)
            .header("User-Agent", "PickPic");
        let headers = self.pairs(&self.headers, &env)?;
        let has_type = headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("content-type"));
        if let Some(content_type) = body.content_type.filter(|_| !has_type) {
            request = request.header("Content-Type", content_type);
        }
        for (name, value) in &headers {
            request = request.header(name, value);
        }

        let host = host_of(&url);
        let mut reply = if body.with_file {
            let size = (body.before.len() + body.after.len()) as u64 + source.size;
            let mut content = body.before.as_slice().chain(source.reader()?).chain(body.after.as_slice());
            // Without its length it would be sent in chunks, which some servers refuse.
            let request = request.header("Content-Length", size);
            run(request.body(ureq::SendBody::from_reader(&mut content))?, host, progress)?
        } else {
            run(request.body(body.before)?, host, progress)?
        };
        let final_url = {
            use ureq::ResponseExt;
            reply.get_uri().to_string()
        };
        let response = Response {
            status: reply.status().as_u16(),
            url: final_url,
            headers: reply
                .headers()
                .iter()
                .map(|(k, v)| (k.to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned()))
                .collect(),
            body: reply.body_mut().with_config().limit(MAX_RESPONSE).lossy_utf8(true).read_to_string()?,
        };
        self.interpret(file_name, &response)
    }

    fn interpret(&self, file_name: &str, response: &Response) -> Result<Uploaded> {
        let env = Env { file_name, response: Some(response), ..Env::default() };
        if !(200..300).contains(&response.status) {
            let detail = Some(&self.error_message)
                .filter(|m| !m.is_empty())
                .and_then(|m| expand(m, &env).ok())
                .filter(|m| !m.trim().is_empty())
                .unwrap_or_else(|| response.body.chars().take(200).collect());
            bail!("HTTP {}: {}", response.status, detail.trim());
        }
        let url = if self.url.is_empty() { response.body.trim().to_owned() } else { expand(&self.url, &env)? };
        ensure!(is_http(&url), "the server's reply did not contain a link");
        let deletion_url = expand(&self.deletion_url, &env).ok().filter(|u| is_http(u));
        Ok(Uploaded { url, deletion_url })
    }

    fn pairs(&self, map: &Map<String, Value>, env: &Env) -> Result<Vec<(String, String)>> {
        map.iter()
            .map(|(k, v)| {
                let text = match v {
                    Value::String(s) => expand(s, env)?,
                    Value::Null => String::new(),
                    other => other.to_string(),
                };
                Ok((k.clone(), text))
            })
            .collect()
    }

    fn body(&self, file_name: &str, with_file: bool, env: &Env) -> Result<Body> {
        let mime = crate::output::mime_of(Path::new(file_name));
        let text = |kind: &str, text: String| Body::text(Some(kind.to_owned()), text);
        Ok(match self.body.as_str() {
            "" | "MultipartFormData" => {
                let boundary = format!("----PickPic{}", crate::naming::random_chars(b"0123456789abcdef", 32));
                let form_name = if self.file_form_name.is_empty() { "file" } else { &self.file_form_name };
                let quote = |s: &str| s.replace('"', "%22").replace(['\r', '\n'], " ");
                let mut out = Vec::new();
                for (name, value) in self.pairs(&self.arguments, env)? {
                    out.extend_from_slice(
                        format!(
                            "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{value}\r\n",
                            quote(&name)
                        )
                        .as_bytes(),
                    );
                }
                let content_type = Some(format!("multipart/form-data; boundary={boundary}"));
                if !with_file {
                    out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
                    return Ok(Body { content_type, before: out, with_file, after: Vec::new() });
                }
                out.extend_from_slice(
                    format!(
                        "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: {mime}\r\n\r\n",
                        quote(form_name),
                        quote(file_name)
                    )
                    .as_bytes(),
                );
                Body { content_type, before: out, with_file, after: format!("\r\n--{boundary}--\r\n").into_bytes() }
            }
            "Binary" => Body { with_file: true, ..text(mime, String::new()) },
            "FormURLEncoded" => {
                text("application/x-www-form-urlencoded", form_encode(&self.pairs(&self.arguments, env)?))
            }
            "JSON" => text("application/json", expand(&self.data, &Env { within: Within::Json, ..*env })?),
            "XML" => text("text/xml", expand(&self.data, &Env { within: Within::Xml, ..*env })?),
            "None" => Body::text(None, String::new()),
            other => bail!("unsupported body type {other:?}"),
        })
    }
}

/// What a request consists of: the file, unless there is none, between two parts.
struct Body {
    content_type: Option<String>,
    before: Vec<u8>,
    with_file: bool,
    after: Vec<u8>,
}

impl Body {
    fn text(content_type: Option<String>, text: String) -> Self {
        Self { content_type, before: text.into_bytes(), with_file: false, after: Vec::new() }
    }
}

/// Large files may take as long as they need, as long as something happens.
pub(crate) fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().unversioned_rustls_crypto_provider(crypto()).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .allow_non_standard_methods(true)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_per_write(Some(Duration::from_secs(60)))
        .timeout_per_read(Some(Duration::from_secs(120)))
        .build()
        .into()
}

/// Sends a request, unless the upload is stopped before all of it was sent.
/// Afterwards only the reply can tell what became of it.
pub(crate) fn run(
    request: ureq::http::Request<impl ureq::AsSendBody>,
    host: &str,
    progress: &Progress,
) -> Result<ureq::http::Response<ureq::Body>> {
    let agent = agent();
    let own = agent.clone();
    let _watch = progress.on_stop(move |progress| {
        if progress.stage() != Stage::Waiting {
            own.shutdown();
        }
    });
    agent.run(request).map_err(|e| match progress.is_stopped() {
        true => Cancelled { remains: progress.stage() == Stage::Waiting }.into(),
        false => anyhow!("{host}: {e}"),
    })
}

/// Deprecated for lacking post-quantum algorithms, but the alternative does not
/// run on Windows 7.
#[allow(deprecated)]
pub(crate) fn crypto() -> std::sync::Arc<rustls::crypto::CryptoProvider> {
    std::sync::Arc::new(rustls::crypto::ring::default_provider())
}

/// Imports an uploader file into the settings directory.
pub fn import(source: &Path, dir: &Path) -> Result<Uploader> {
    let text = std::fs::read_to_string(source).with_context(|| format!("cannot read {}", source.display()))?;
    let uploader = Uploader::parse(&text)?;
    let target = dir.join(crate::naming::sanitize(&uploader.name) + ".sxcu");
    crate::config::write_private(&target, text.as_bytes())?;
    Ok(uploader)
}

/// All imported uploaders, sorted by name, with the file each came from.
pub fn list(dir: &Path) -> Vec<(PathBuf, Uploader)> {
    let mut found: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e.eq_ignore_ascii_case("sxcu")))
        .filter_map(|path| match std::fs::read_to_string(&path).map_err(Into::into).and_then(|t| Uploader::parse(&t)) {
            Ok(uploader) => Some((path, uploader)),
            Err(e) => {
                log::warn!("skipping {}: {e:#}", path.display());
                None
            }
        })
        .collect();
    found.sort_by(|a, b| a.1.name.cmp(&b.1.name));
    found
}

pub fn is_http(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://")) && !url.contains(char::is_whitespace)
}

fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#', '$', '{']).next().unwrap_or(rest);
    authority.rsplit('@').next().unwrap_or(authority)
}

fn form_encode(pairs: &[(String, String)]) -> String {
    let encode = |s: &str| {
        let mut out = String::new();
        for b in s.bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
                _ => out += &format!("%{b:02X}"),
            }
        }
        out
    };
    pairs.iter().map(|(k, v)| format!("{}={}", encode(k), encode(v))).collect::<Vec<_>>().join("&")
}

const FUNCTIONS: &[&str] = &[
    "response",
    "responseurl",
    "header",
    "json",
    "xml",
    "regex",
    "filename",
    "input",
    "base64",
    "random",
    "select",
    "prompt",
    "inputbox",
    "outputbox",
];

/// Expands a template. Braces that do not start a known function are literal, so
/// unescaped JSON bodies work too.
fn expand(template: &str, env: &Env) -> Result<String> {
    let chars: Vec<char> = template.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' if i + 1 < chars.len() => {
                out.push(chars[i + 1]);
                i += 2;
            }
            '{' => {
                let name: String = chars[i + 1..].iter().take_while(|c| c.is_ascii_alphanumeric()).collect();
                let after = i + 1 + name.len();
                let known = FUNCTIONS.contains(&name.to_ascii_lowercase().as_str());
                let end = matching_brace(&chars, i);
                match end {
                    Some(end) if known && (chars[after] == ':' || after == end) => {
                        let raw: String = chars[(after + 1).min(end)..end].iter().collect();
                        let inner = Env { within: Within::Nothing, ..*env };
                        let args = split_args(&raw).iter().map(|a| expand(a, &inner)).collect::<Result<Vec<_>>>()?;
                        let name = name.to_ascii_lowercase();
                        let result = call(&name, &args, env)?;
                        // Other functions may well give a part of an address.
                        let foreign = matches!(name.as_str(), "filename" | "input");
                        out += &if foreign { env.within.escape(result) } else { result };
                        i = end + 1;
                    }
                    _ => {
                        out.push('{');
                        i += 1;
                    }
                }
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    Ok(out)
}

fn matching_brace(chars: &[char], open: usize) -> Option<usize> {
    let (mut depth, mut i) = (0, open);
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 1,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Splits on `|` outside nested braces, leaving escapes for the recursive call.
fn split_args(raw: &str) -> Vec<String> {
    let mut args = vec![String::new()];
    let (mut depth, mut chars) = (0, raw.chars());
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                args.last_mut().expect("never empty").push('\\');
                args.last_mut().expect("never empty").extend(chars.next());
                continue;
            }
            '{' => depth += 1,
            '}' => depth -= 1,
            '|' if depth == 0 => {
                args.push(String::new());
                continue;
            }
            _ => {}
        }
        args.last_mut().expect("never empty").push(c);
    }
    args
}

fn call(name: &str, args: &[String], env: &Env) -> Result<String> {
    let arg = |i: usize| args.get(i).map(String::as_str).unwrap_or("");
    let response = || env.response.ok_or_else(|| anyhow!("{{{name}}} is only available after the upload"));
    Ok(match name {
        "filename" => env.file_name.to_owned(),
        "input" => env.input.to_owned(),
        "response" => response()?.body.clone(),
        "responseurl" => response()?.url.clone(),
        "header" => {
            let headers = &response()?.headers;
            headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(arg(0))).map(|(_, v)| v.clone()).unwrap_or_default()
        }
        "json" => {
            let (input, path) = if args.len() > 1 { (arg(0), arg(1)) } else { (response()?.body.as_str(), arg(0)) };
            json_path(input, path)?
        }
        "regex" => {
            // One argument: pattern. Two: pattern and group. Three: input first.
            let (input, pattern, group) = match args.len() {
                0 | 1 => (response()?.body.as_str(), arg(0), ""),
                2 => (response()?.body.as_str(), arg(0), arg(1)),
                _ => (arg(0), arg(1), arg(2)),
            };
            let regex = regex::Regex::new(pattern).context("unsupported regular expression")?;
            let found = regex.captures(input).ok_or_else(|| anyhow!("the reply does not match {pattern:?}"))?;
            let group = match (group, group.parse::<usize>()) {
                ("", _) => found.get(usize::from(found.len() > 1)),
                (_, Ok(n)) => found.get(n),
                (name, _) => found.name(name),
            };
            group.map(|m| m.as_str().to_owned()).unwrap_or_default()
        }
        "base64" => base64(arg(0).as_bytes()),
        "random" => {
            let pick = crate::naming::random_chars(b"0123456789", 6).parse::<usize>().unwrap_or(0);
            args.get(pick % args.len().max(1)).cloned().unwrap_or_default()
        }
        // Interactive functions fall back to their default choice.
        "select" => arg(0).to_owned(),
        "prompt" | "inputbox" => arg(1).to_owned(),
        "outputbox" => args.last().cloned().unwrap_or_default(),
        _ => bail!("{{{name}}} is not supported"),
    })
}

/// Follows paths such as `data.files[0].url` or `$['data'].link`.
fn json_path(input: &str, path: &str) -> Result<String> {
    let root: Value = serde_json::from_str(input).context("the reply is not JSON")?;
    let normalised = path.trim_start_matches('$').replace(['[', ']'], ".").replace(['\'', '"'], "");
    let mut value = &root;
    for key in normalised.split('.').filter(|k| !k.is_empty()) {
        value = match value {
            Value::Array(items) => key.parse::<usize>().ok().and_then(|i| items.get(i)),
            other => other.get(key),
        }
        .ok_or_else(|| anyhow!("the reply has no {path:?}"))?;
    }
    Ok(match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    })
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            out.push(if i <= chunk.len() { ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// Rewrites `$json:path$` as `{json:path}`, resolving references to `RegexList`.
fn modernise(text: &str, regexes: &[String]) -> String {
    let escape = |s: &str| {
        s.chars().fold(String::new(), |mut out, c| {
            if "{}|\\".contains(c) {
                out.push('\\');
            }
            out.push(c);
            out
        })
    };
    let mut out = String::new();
    let mut parts = text.split('$').peekable();
    let mut inside = false;
    while let Some(part) = parts.next() {
        let name = part.split(':').next().unwrap_or("").to_ascii_lowercase();
        if inside && parts.peek().is_some() && FUNCTIONS.contains(&name.as_str()) {
            let args = part.split_once(':').map_or("", |(_, a)| a);
            if name == "regex" {
                let (index, group) = args.split_once([',', '|']).unwrap_or((args, ""));
                let pattern = index.parse::<usize>().ok().and_then(|i| regexes.get(i.wrapping_sub(1)));
                out += &format!("{{regex:{}|{group}}}", escape(pattern.map_or(args, |p| p)));
            } else if args.is_empty() {
                out += &format!("{{{name}}}");
            } else {
                out += &format!("{{{name}:{args}}}");
            }
            inside = false;
        } else {
            if inside {
                out.push('$');
            }
            out += &part.replace('\\', "\\\\").replace('{', "\\{").replace('}', "\\}");
            inside = true;
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::time::Instant;

    /// Endless zeros, during which the user stops the upload.
    struct Stopping(Arc<Progress>, usize);

    impl Read for Stopping {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            self.1 += buffer.len();
            if self.1 > 1_000_000 {
                self.0.stop();
            }
            buffer.fill(0);
            Ok(buffer.len())
        }
    }

    impl Seek for Stopping {
        fn seek(&mut self, _: SeekFrom) -> std::io::Result<u64> {
            Ok(0)
        }
    }

    /// A large file whose upload is stopped after the first megabyte.
    pub fn stopping(name: &str) -> Source {
        let progress = Arc::new(Progress::default());
        let data = Box::new(Stopping(progress.clone(), 0));
        Source { name: name.into(), size: 1 << 40, data, text: None, progress }
    }

    /// Stops it after a moment.
    pub fn stop_soon(source: Source) -> Source {
        let progress = Arc::new(Progress::default());
        let own = progress.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            own.stop();
        });
        source.watched_by(progress)
    }

    /// Why it was given up, which has to be soon.
    pub fn cancelled(run: impl FnOnce() -> Result<Uploaded>) -> Cancelled {
        let start = Instant::now();
        let error = run().unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(5), "it took {:?}", start.elapsed());
        *error.downcast_ref().unwrap_or_else(|| panic!("{error:#}"))
    }

    fn response(body: &str) -> Response {
        Response {
            status: 200,
            url: "https://up.example/done".into(),
            headers: vec![("Location".into(), "https://up.example/h".into())],
            body: body.into(),
        }
    }

    fn eval(template: &str, body: &str) -> String {
        let response = response(body);
        expand(template, &Env { file_name: "a b.png", response: Some(&response), ..Env::default() }).unwrap()
    }

    #[test]
    fn expands_response_functions() {
        let body = r#"{"data":{"link":"https://i.example/x","files":[{"id":7}]}}"#;
        assert_eq!(eval("{json:data.link}", body), "https://i.example/x");
        assert_eq!(
            eval("https://i.example/{json:data.files[0].id}?n={filename}", body),
            "https://i.example/7?n=a b.png"
        );
        assert_eq!(eval("{json:$['data'].link}", body), "https://i.example/x");
        assert_eq!(eval("{header:location}", ""), "https://up.example/h");
        assert_eq!(eval("{responseurl}", ""), "https://up.example/done");
        assert_eq!(eval(r"{regex:id=(\\d+)}", "id=42;"), "42");
        assert_eq!(eval(r"{regex:id=(?<n>\\d+)|n}", "id=42;"), "42");
        assert_eq!(eval("{base64:{filename}}", ""), "YSBiLnBuZw==");
    }

    #[test]
    fn literal_braces_and_escapes() {
        assert_eq!(eval(r#"{"name":"{filename}"}"#, ""), r#"{"name":"a b.png"}"#);
        assert_eq!(eval(r"\{filename\}", ""), "{filename}");
        assert_eq!(eval("{unclosed", ""), "{unclosed");
    }

    #[test]
    fn missing_fields_are_errors_not_empty_links() {
        let response = response("{}");
        let env = Env { response: Some(&response), ..Env::default() };
        assert!(expand("{json:data.link}", &env).is_err());
        assert!(expand("{response}", &Env::default()).is_err());
    }

    #[test]
    fn converts_the_older_dollar_syntax() {
        let uploader = Uploader::parse(
            r#"{"Version":"12.4.1","RequestURL":"https://up.example/$filename$","RegexList":["href=\"(.+?)\""],
                "URL":"$json:data.link$","DeletionURL":"$regex:1,1$","Data":"costs $5 {x}"}"#,
        )
        .unwrap();
        assert_eq!(uploader.name, "up.example");
        assert_eq!(uploader.request_url, "https://up.example/{filename}");
        assert_eq!(uploader.url, "{json:data.link}");
        assert_eq!(eval(&uploader.deletion_url, r#"<a href="https://d.example">"#), "https://d.example");
        assert_eq!(eval(&uploader.data, ""), "costs $5 {x}");
    }

    #[test]
    fn rejects_non_http_targets() {
        assert!(Uploader::parse(r#"{"RequestURL":"file:///etc/passwd"}"#).is_err());
        let uploader = Uploader { url: "{response}".into(), ..Uploader::default() };
        assert!(uploader.interpret("a", &response("javascript:alert(1)")).is_err());
    }

    /// Accepts one request, answers with `body`, and returns the raw request.
    fn serve(status: &'static str, body: &'static str) -> (String, std::thread::JoinHandle<Vec<u8>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let (mut request, mut chunk) = (Vec::new(), [0u8; 65536]);
            let mut expected = None;
            while expected.is_none_or(|length| request.len() < length) {
                let n = stream.read(&mut chunk).unwrap();
                assert!(n > 0, "the request ended early");
                request.extend_from_slice(&chunk[..n]);
                if let Some(head) = request.windows(4).position(|w| w == b"\r\n\r\n").filter(|_| expected.is_none()) {
                    let text = String::from_utf8_lossy(&request[..head]).to_lowercase();
                    let length = text.split("content-length: ").nth(1).unwrap().lines().next().unwrap();
                    expected = Some(head + 4 + length.trim().parse::<usize>().unwrap());
                }
            }
            let length = body.len();
            write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}").unwrap();
            request
        });
        (base, thread)
    }

    #[test]
    fn multipart_upload_end_to_end() {
        let (base, server) = serve("200 OK", r#"{"url":"https://i.example/1","del":"https://i.example/d/1"}"#);
        let uploader = Uploader::parse(&format!(
            r#"{{"Version":"14.0.0","Name":"t","RequestURL":"{base}/up","Parameters":{{"q":"a&b"}},
               "Headers":{{"X-Token":"abc"}},"Body":"MultipartFormData","Arguments":{{"k":"v"}},
               "FileFormName":"img","URL":"{{json:url}}","DeletionURL":"{{json:del}}"}}"#
        ))
        .unwrap();
        let uploaded = uploader.upload(&mut Source::from_bytes("shot.png", b"\x89PNG\x00\xff".to_vec())).unwrap();
        assert_eq!(uploaded.url, "https://i.example/1");
        assert_eq!(uploaded.deletion_url.as_deref(), Some("https://i.example/d/1"));

        let request = server.join().unwrap();
        let text = String::from_utf8_lossy(&request);
        assert!(text.starts_with("POST /up?q=a%26b HTTP/1.1"), "{text}");
        assert!(text.to_lowercase().contains("x-token: abc"));
        assert!(text.contains("name=\"img\"; filename=\"shot.png\"\r\nContent-Type: image/png"));
        assert!(request.windows(6).any(|w| w == b"\x89PNG\x00\xff"));
    }

    #[test]
    fn text_goes_where_the_service_wants_it() {
        const TEXT: &str = "say \"hi\" & <b>中</b>\nC:\\";
        let send = |definition: &str| {
            let (base, server) = serve("200 OK", "https://p.example/1");
            let json = format!(r#"{{"Version":"14.0.0","RequestURL":"{base}/{{input}}",{definition}}}"#);
            let json = if definition.contains("{input}") { json.replacen("/{input}", "/up", 1) } else { json };
            let uploader = Uploader::parse(&json).unwrap();
            uploader.upload(&mut Source::from_text("a note.txt", TEXT.to_owned())).unwrap();
            String::from_utf8(server.join().unwrap()).unwrap()
        };
        let form = send(r#""Body":"MultipartFormData","Arguments":{"content":"{input}","lang":"text"}"#);
        assert!(form.contains(&format!("name=\"content\"\r\n\r\n{TEXT}\r\n")), "{form}");
        assert!(!form.contains("filename="), "{form}");
        // As a file as well, if the service has a field for that.
        let both = send(r#""Body":"MultipartFormData","FileFormName":"f","Arguments":{"title":"{input}"}"#);
        assert!(both.contains("name=\"f\"; filename=\"a note.txt\"\r\nContent-Type: text/plain"), "{both}");
        let json = send(r#""Body":"JSON","Data":"{\"text\":\"{input}\",\"raw\":\"{base64:{input}}\"}""#);
        let value: Value = serde_json::from_str(json.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(value["text"], TEXT);
        // Functions get it as it is.
        assert_eq!(value["raw"], "c2F5ICJoaSIgJiA8Yj7kuK08L2I+CkM6XA==");
        let xml = send(r#""Body":"XML","Data":"<t>{input}</t>""#);
        assert!(xml.ends_with("<t>say &quot;hi&quot; &amp; &lt;b&gt;中&lt;/b&gt;\nC:\\</t>"), "{xml}");
        let address = send(r#""Body":"None""#);
        assert!(
            address.starts_with("POST /say%20%22hi%22%20%26%20%3Cb%3E%E4%B8%AD%3C%2Fb%3E%0AC%3A%5C HTTP"),
            "{address}"
        );
    }

    #[test]
    fn text_is_a_file_where_only_files_are_expected() {
        let (base, server) = serve("200 OK", "https://i.example/1");
        let uploader = Uploader { request_url: base, ..Uploader::default() };
        uploader.upload(&mut Source::from_text("note.txt", "short".into())).unwrap();
        let request = String::from_utf8(server.join().unwrap()).unwrap();
        assert!(request.contains("filename=\"note.txt\"\r\nContent-Type: text/plain\r\n\r\nshort\r\n"), "{request}");
    }

    fn small() -> Source {
        Source::from_bytes("a.png", b"x".to_vec())
    }

    #[test]
    fn files_arrive_whole_and_with_their_length() {
        let content: Vec<u8> = (0..3_000_000u32).map(|i| ((i * 31) >> 7) as u8).collect();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("film.mp4");
        std::fs::write(&path, &content).unwrap();
        for body in ["Binary", "MultipartFormData"] {
            let (base, server) = serve("200 OK", "https://i.example/1");
            let uploader = Uploader { request_url: base, body: body.into(), ..Uploader::default() };
            let mut source = Source::open(&path).unwrap();
            // What is added in the meantime does not belong to it.
            std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"more").unwrap();
            let progress = Arc::new(Progress::default());
            source = source.watched_by(progress.clone());
            uploader.upload(&mut source).unwrap();
            assert_eq!((progress.sent(), progress.size()), (3_000_000, 3_000_000));
            std::fs::write(&path, &content).unwrap();

            let request = server.join().unwrap();
            let head = request.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
            assert!(!String::from_utf8_lossy(&request[..head]).to_lowercase().contains("transfer-encoding"));
            let sent = &request[head..];
            if body == "Binary" {
                assert!(sent == content);
            } else {
                let start = sent.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
                assert!(sent[start..].starts_with(&content) && sent[start + content.len()..].starts_with(b"\r\n--"));
            }
        }
        assert!(Source::open(&dir.path().join("missing")).is_err());
    }

    #[test]
    fn server_errors_are_reported() {
        let (base, server) = serve("403 Forbidden", r#"{"error":"bad token"}"#);
        let uploader = Uploader { request_url: base, error_message: "{json:error}".into(), ..Uploader::default() };
        let error = uploader.upload(&mut small()).unwrap_err().to_string();
        assert_eq!(error, "HTTP 403: bad token");
        server.join().unwrap();
    }

    #[test]
    fn stopped_uploads_end_at_once() {
        // The rest is never sent.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let uploader = |listener: &std::net::TcpListener, scheme: &str| Uploader {
            request_url: format!("{scheme}://{}/", listener.local_addr().unwrap()),
            body: "Binary".into(),
            ..Uploader::default()
        };
        let own = uploader(&listener, "http");
        let server = std::thread::spawn(move || {
            let mut received = Vec::new();
            let _ = listener.accept().unwrap().0.read_to_end(&mut received);
            received.len()
        });
        assert_eq!(cancelled(|| own.upload(&mut stopping("film.mp4"))), Cancelled { remains: false });
        assert!((1..3_000_000).contains(&server.join().unwrap()));

        // Neither does it wait for a server that does nothing: one that does not
        // take the file, and one that does not even greet.
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let large = Source::from_bytes("a", vec![0; 50_000_000]);
        assert!(!cancelled(|| uploader(&silent, "http").upload(&mut stop_soon(large))).remains);
        assert!(!cancelled(|| uploader(&silent, "https").upload(&mut stop_soon(small()))).remains);

        // Stopped before the start, it does not even connect.
        let mut source = small();
        source.progress().stop();
        let nowhere = Uploader { request_url: "http://127.0.0.1:9/".into(), ..Uploader::default() };
        assert!(!cancelled(|| nowhere.upload(&mut source)).remains);
    }

    #[test]
    fn it_can_be_too_late_to_stop() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let request_url = format!("http://{}/", listener.local_addr().unwrap());
        let mut source = small();
        let progress = source.progress();
        // Has everything, and takes its time to answer.
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            while progress.stage() != Stage::Waiting {
                std::thread::sleep(Duration::from_millis(5));
            }
            progress.stop();
            std::thread::sleep(Duration::from_millis(200));
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 19\r\n\r\nhttps://i.example/1").unwrap();
            std::thread::sleep(Duration::from_millis(200));
        });
        let uploader = Uploader { request_url, ..Uploader::default() };
        assert_eq!(uploader.upload(&mut source).unwrap().url, "https://i.example/1");
        server.join().unwrap();
    }

    /// Certificates are checked against the bundled roots, so the outdated store
    /// of an old Windows does not matter. The handshake also proves that the
    /// cryptography works on the platform running the test.
    #[test]
    fn https_reaches_the_handshake() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut hello = [0u8; 3];
            listener.accept().unwrap().0.read_exact(&mut hello).unwrap();
            hello
        });
        let uploader = Uploader { request_url: format!("https://{address}/"), ..Uploader::default() };
        assert!(uploader.upload(&mut small()).is_err());
        assert_eq!(server.join().unwrap()[..2], [22, 3], "a TLS handshake record");
    }

    #[test]
    fn import_and_list() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("in.sxcu");
        std::fs::write(&source, "\u{feff}{\"Name\":\"My/Host\",\"RequestURL\":\"https://up.example\"}").unwrap();
        let store = dir.path().join("uploaders");
        import(&source, &store).unwrap();
        std::fs::write(store.join("broken.sxcu"), "{").unwrap();
        let found = list(&store);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1.name, "My/Host");
    }
}
