//! Uploads through custom uploader definitions in ShareX's `.sxcu` format.
//!
//! Supported syntax: `{name}` and `{name:arg|arg}` with nesting and `\` escapes,
//! plus the older `$name:arg$` form of files written before ShareX 13.7.1.

use anyhow::{anyhow, bail, ensure, Context as _, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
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
        Ok(Self { name, size, data: Box::new(file) })
    }

    pub fn from_bytes(name: impl Into<String>, bytes: Vec<u8>) -> Self {
        Self { name: name.into(), size: bytes.len() as u64, data: Box::new(Cursor::new(bytes)) }
    }

    /// From the beginning, and no more than `size`, even if the file has grown.
    pub(crate) fn reader(&mut self) -> std::io::Result<impl Read + '_> {
        self.data.seek(SeekFrom::Start(0))?;
        Ok((&mut self.data).take(self.size))
    }
}

struct Response {
    status: u16,
    url: String,
    headers: Vec<(String, String)>,
    body: String,
}

/// What a template may refer to.
#[derive(Default)]
struct Env<'a> {
    file_name: &'a str,
    response: Option<&'a Response>,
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
        let file_name = &source.name.clone();
        let env = Env { file_name, response: None };
        let mut url = expand(&self.request_url, &env)?;
        let parameters = self.pairs(&self.parameters, &env)?;
        if !parameters.is_empty() {
            url.push(if url.contains('?') { '&' } else { '?' });
            url.push_str(&form_encode(&parameters));
        }
        let body = self.body(file_name, &env)?;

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

        let reply = if body.with_file {
            let size = (body.before.len() + body.after.len()) as u64 + source.size;
            let mut content = body.before.as_slice().chain(source.reader()?).chain(body.after.as_slice());
            // Without its length it would be sent in chunks, which some servers refuse.
            let request = request.header("Content-Length", size);
            agent().run(request.body(ureq::SendBody::from_reader(&mut content))?)
        } else {
            agent().run(request.body(body.before)?)
        };
        let mut reply = reply.map_err(|e| anyhow!("{}: {e}", host_of(&url)))?;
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
        let env = Env { file_name, response: Some(response) };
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

    fn body(&self, file_name: &str, env: &Env) -> Result<Body> {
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
                out.extend_from_slice(
                    format!(
                        "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: {mime}\r\n\r\n",
                        quote(form_name),
                        quote(file_name)
                    )
                    .as_bytes(),
                );
                Body {
                    content_type: Some(format!("multipart/form-data; boundary={boundary}")),
                    before: out,
                    with_file: true,
                    after: format!("\r\n--{boundary}--\r\n").into_bytes(),
                }
            }
            "Binary" => Body { with_file: true, ..text(mime, String::new()) },
            "FormURLEncoded" => {
                text("application/x-www-form-urlencoded", form_encode(&self.pairs(&self.arguments, env)?))
            }
            "JSON" => text("application/json", expand(&self.data, env)?),
            "XML" => text("text/xml", expand(&self.data, env)?),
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
                        let args = split_args(&raw).iter().map(|a| expand(a, env)).collect::<Result<Vec<_>>>()?;
                        out += &call(&name.to_ascii_lowercase(), &args, env)?;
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
        "input" => String::new(),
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
mod tests {
    use super::*;
    use std::io::{Read, Write};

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
        expand(template, &Env { file_name: "a b.png", response: Some(&response) }).unwrap()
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
        let env = Env { file_name: "", response: Some(&response) };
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
            uploader.upload(&mut source).unwrap();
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
