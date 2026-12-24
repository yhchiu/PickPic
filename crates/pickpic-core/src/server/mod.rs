//! Servers of the user's own to upload to.

mod ftp;
mod s3;
mod sftp;
mod tls;

use crate::i18n::t;
use crate::naming::{self, Context};
use crate::transfer::{Cancelled, Progress};
use crate::upload::{is_http, Source, Uploaded};
use anyhow::{bail, ensure, Result};
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Protocol {
    #[default]
    Sftp,
    /// Encrypted after a command.
    Ftps,
    /// Encrypted from the start, on a port of its own.
    FtpsImplicit,
    Ftp,
    S3,
}

impl Protocol {
    pub const ALL: [Self; 5] = [Self::Sftp, Self::Ftps, Self::FtpsImplicit, Self::Ftp, Self::S3];

    pub fn label(self) -> &'static str {
        match self {
            Self::Sftp => "SFTP",
            Self::Ftps => "FTPS",
            Self::FtpsImplicit => t("FTPS (implicit)", "FTPS（隱含式）"),
            Self::Ftp => t("FTP (not encrypted)", "FTP（未加密）"),
            Self::S3 => t("S3 (Amazon and compatible)", "S3（Amazon 與相容服務）"),
        }
    }

    /// Also the name in the settings.
    fn id(self) -> &'static str {
        match self {
            Self::Sftp => "sftp",
            Self::Ftps => "ftps",
            Self::FtpsImplicit => "ftps-implicit",
            Self::Ftp => "ftp",
            Self::S3 => "s3",
        }
    }

    /// The usual one.
    pub fn port(self) -> u16 {
        match self {
            Self::Sftp => 22,
            Self::Ftps | Self::Ftp => 21,
            Self::FtpsImplicit => 990,
            Self::S3 => 443,
        }
    }
}

/// How SFTP knows the user.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Login {
    #[default]
    Password,
    /// In a file, which may be protected by a password.
    Key,
    /// Kept by another program.
    Agent,
}

impl Login {
    pub const ALL: [Self; 3] = [Self::Password, Self::Key, Self::Agent];

    pub fn label(self) -> &'static str {
        match self {
            Self::Password => t("Password", "密碼"),
            Self::Key => t("Key file", "金鑰檔"),
            Self::Agent => t("ssh-agent or Pageant", "ssh-agent 或 Pageant"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Server {
    pub name: String,
    pub protocol: Protocol,
    /// Of S3, the address of the service; empty for that of Amazon.
    pub host: String,
    /// 0 for the usual one. That of S3 is part of the address.
    pub port: u16,
    /// Empty to log in to FTP as anybody. Of S3, the ID of the access key.
    pub user: String,
    pub login: Login,
    pub key_file: String,
    /// Of the host key or certificate that the user has confirmed.
    pub fingerprint: String,
    pub region: String,
    pub bucket: String,
    /// Names the bucket in the path instead of the host name.
    pub path_style: bool,
    /// Lets everybody read what is uploaded.
    pub public: bool,
    pub folder: String,
    /// A pattern, like the name.
    pub subfolder: String,
    /// Empty to keep the name of the file.
    pub file_name: String,
    /// Where `folder` is found on the web, for links; empty if it is not.
    pub address: String,
}

impl Default for Server {
    fn default() -> Self {
        Self {
            name: String::new(),
            protocol: Protocol::default(),
            host: String::new(),
            port: 0,
            user: String::new(),
            login: Login::default(),
            key_file: String::new(),
            fingerprint: String::new(),
            region: String::new(),
            bucket: String::new(),
            path_style: true,
            public: false,
            folder: String::new(),
            subfolder: String::new(),
            file_name: String::new(),
            address: String::new(),
        }
    }
}

/// What the user has to settle before an upload can succeed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// There is no password, or the server does not take it.
    Password { refused: bool },
    /// Nobody has confirmed yet that this is the right server, or it was another one
    /// that was confirmed.
    Identity { fingerprint: String, changed: bool },
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Password { refused: false } => t("the password is missing", "沒有密碼"),
            Self::Password { refused: true } => t("the password was refused", "密碼不正確"),
            Self::Identity { changed: false, .. } => t("the server is not confirmed yet", "尚未確認伺服器的身分"),
            Self::Identity { changed: true, .. } => {
                t(
                    "the server identifies itself differently than before. If you know why, forget its fingerprint in the settings",
                    "伺服器的指紋與先前確認的不同。若確定沒有問題，請到設定裡清除舊指紋",
                )
            }
        })
    }
}

impl std::error::Error for Problem {}

/// Where one file goes.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    /// Whether the folders start at the root instead of where the server puts the user.
    absolute: bool,
    folders: Vec<String>,
    name: String,
}

impl Place {
    /// Without a slash in front.
    fn path(&self) -> String {
        self.folders.iter().chain([&self.name]).map(String::as_str).collect::<Vec<_>>().join("/")
    }
}

/// A connection that is logged in.
trait Remote {
    /// Returns where the file can be found if there is no public address. If it is
    /// stopped on the way, it leaves nothing behind, or says so.
    fn send(&mut self, place: &Place, source: &mut Source) -> Result<String>;
    fn remove(&mut self, place: &Place) -> Result<()>;
}

/// The result of a test, if nothing kept it from uploading.
pub struct Tested {
    pub link: String,
    /// Why the link does not lead to the file, if it is one that should.
    pub unreachable: Option<String>,
    /// Why the file could not be removed again.
    pub left: Option<String>,
}

impl Server {
    /// What a password belongs to. It says to which server it may be sent, so it
    /// is never given to another one after a change of the settings.
    pub fn password_id(&self) -> Option<String> {
        let (user, protocol) = (self.user.trim(), self.protocol);
        match self.login {
            Login::Key if protocol == Protocol::Sftp => return Some(format!("key:{}", self.key_file.trim())),
            Login::Agent if protocol == Protocol::Sftp => return None,
            _ => {}
        }
        let place = if protocol == Protocol::S3 { self.host.trim().to_owned() } else { self.authority() };
        (!user.is_empty()).then(|| format!("{}://{user}@{place}", protocol.id()))
    }

    /// What a fingerprint belongs to.
    pub fn identity(&self) -> String {
        format!("{}://{}", self.protocol.id(), self.authority())
    }

    /// The port may also be entered behind the host, as in an address.
    fn host_and_port(&self) -> (String, u16) {
        let host = self.host.trim();
        let host = host.split_once("://").map_or(host, |(_, rest)| rest).trim_end_matches('/');
        let usual = if self.port == 0 { self.protocol.port() } else { self.port };
        let named = host.rsplit_once(':').filter(|(name, _)| !name.contains(':') || name.ends_with(']'));
        let (host, port) = match named.and_then(|(name, port)| Some((name, port.parse().ok()?))) {
            Some((name, port)) => (name, port),
            None => (host, usual),
        };
        (host.trim_start_matches('[').trim_end_matches(']').to_owned(), port)
    }

    /// Takes apart what was entered as the host.
    pub fn tidy(&mut self) {
        if self.protocol != Protocol::S3 {
            let (host, port) = self.host_and_port();
            (self.host, self.port) = (host, if port == self.protocol.port() { 0 } else { port });
        }
    }

    /// The host, and the port if it is not the usual one.
    fn authority(&self) -> String {
        let (host, port) = self.host_and_port();
        let host = if host.contains(':') { format!("[{host}]") } else { host };
        if port == self.protocol.port() {
            host
        } else {
            format!("{host}:{port}")
        }
    }

    /// For lists: where it is.
    pub fn summary(&self) -> String {
        match self.protocol {
            Protocol::S3 => format!("S3 · {}", self.bucket),
            other => format!("{} · {}", other.label(), self.authority()),
        }
    }

    fn connect(&self, password: Option<&str>, progress: &Progress) -> Result<Box<dyn Remote>> {
        if self.protocol != Protocol::S3 {
            ensure!(!self.host.trim().is_empty(), t("the host is missing", "沒有填寫主機"));
        }
        match self.protocol {
            Protocol::Sftp => {
                ensure!(!self.user.trim().is_empty(), t("the user is missing", "沒有填寫使用者"));
                Ok(Box::new(sftp::Sftp::connect(self, password, progress)?))
            }
            Protocol::Ftps | Protocol::FtpsImplicit | Protocol::Ftp => {
                Ok(Box::new(ftp::Ftp::connect(self, password, progress)?))
            }
            Protocol::S3 => {
                ensure!(!self.user.trim().is_empty(), t("the ID of the access key is missing", "沒有填寫存取金鑰 ID"));
                Ok(Box::new(s3::S3::new(self, password.ok_or(Problem::Password { refused: false })?)?))
            }
        }
    }

    /// Blocks, like everything that follows.
    pub fn log_in(&self, password: Option<&str>) -> Result<()> {
        self.connect(password, &Progress::default()).map(drop)
    }

    pub fn upload(&self, password: Option<&str>, source: &mut Source, ctx: &Context) -> Result<Uploaded> {
        let progress = source.progress();
        progress.check()?;
        let place = self.place(&source.name, ctx)?;
        let found = progress.outcome(self.send(password, source, &place, &progress))?;
        Ok(Uploaded { url: self.link(&place).unwrap_or(found), deletion_url: None })
    }

    fn send(&self, password: Option<&str>, source: &mut Source, place: &Place, progress: &Progress) -> Result<String> {
        let mut remote = self.connect(password, progress)?;
        progress.check()?;
        let found = remote.send(place, source)?;
        if progress.is_stopped() {
            match remote.remove(place) {
                Ok(()) => bail!(Cancelled { remains: false }),
                Err(e) => log::info!("{}: it is too late to cancel: {e:#}", self.name),
            }
        }
        Ok(found)
    }

    /// Uploads a small file, looks whether the link leads to it, and removes it.
    pub fn test(&self, password: Option<&str>, ctx: &Context) -> Result<Tested> {
        let content = format!("PickPic {}\n", naming::random_chars(b"0123456789abcdef", 16));
        let place = Place { name: "pickpic-test.txt".into(), ..self.place("pickpic-test.txt", ctx)? };
        let mut remote = self.connect(password, &Progress::default())?;
        let found = remote.send(&place, &mut Source::from_bytes("", content.clone().into_bytes()))?;
        let link = self.link(&place).unwrap_or(found);
        let expected = !self.address.trim().is_empty() || self.public;
        let unreachable = if expected { fetch(&link, &content).err().map(|e| format!("{e:#}")) } else { None };
        let left = remote.remove(&place).err().map(|e| format!("{e:#}"));
        Ok(Tested { link, unreachable, left })
    }

    /// An example of a link, for the settings.
    pub fn example(&self, ctx: &Context) -> Option<String> {
        self.link(&self.place("example.png", ctx).ok()?)
    }

    fn place(&self, name: &str, ctx: &Context) -> Result<Place> {
        let parts = |path: &str| -> Vec<String> {
            path.split(['/', '\\']).map(str::trim).filter(|p| !matches!(*p, "" | ".")).map(str::to_owned).collect()
        };
        let mut folders = parts(&self.folder);
        let subfolders = parts(&self.subfolder).into_iter().filter(|part| part != "..");
        folders.extend(subfolders.map(|part| naming::file_stem(&part, ctx)));
        let name = match (self.file_name.trim(), name.rsplit_once('.')) {
            ("", Some((stem, extension))) => format!("{}.{}", naming::sanitize(stem), naming::sanitize(extension)),
            ("", None) => naming::sanitize(name),
            (pattern, Some((_, extension))) => format!("{}.{extension}", naming::file_stem(pattern, ctx)),
            (pattern, None) => naming::file_stem(pattern, ctx),
        };
        let place = Place { absolute: self.folder.trim().starts_with(['/', '\\']), folders, name };
        // They would end a command of FTP and start another one.
        let clean = !place.path().contains(char::is_control);
        ensure!(clean, t("the folder contains control characters", "資料夾含有控制字元"));
        Ok(place)
    }

    /// With the public address, which stands for `folder`.
    fn link(&self, place: &Place) -> Option<String> {
        let address = self.address.trim().trim_end_matches('/');
        if address.is_empty() {
            return None;
        }
        let address = if address.contains("://") { address.to_owned() } else { format!("https://{address}") };
        let own = self.folder.split(['/', '\\']).filter(|part| !matches!(part.trim(), "" | ".")).count();
        let rest = place.folders[own..].iter().chain([&place.name]);
        Some(rest.fold(address, |link, part| link + "/" + &encode(part)))
    }
}

/// Percent-encodes everything that has a meaning in an address, slashes included.
fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out += &format!("%{b:02X}"),
        }
    }
    out
}

/// Fails unless the link leads to this text.
fn fetch(link: &str, expected: &str) -> Result<()> {
    ensure!(is_http(link), "{link}");
    let mut reply = crate::upload::agent().get(link).call()?;
    ensure!(reply.status().is_success(), "HTTP {}", reply.status().as_u16());
    let text = reply.body_mut().with_config().limit(4096).lossy_utf8(true).read_to_string();
    ensure!(text.is_ok_and(|text| text == expected), t("it leads to something else", "開啟後是別的內容"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timezone::Zone;
    use chrono::TimeZone;

    pub(super) fn context() -> Context {
        let time = chrono::FixedOffset::east_opt(8 * 3600).unwrap().with_ymd_and_hms(2026, 12, 24, 9, 5, 7).unwrap();
        Context { time, counter: 12, ..Context::now(300, 200, Zone::System) }
    }

    fn place(server: &Server, name: &str) -> (String, Option<String>) {
        let place = server.place(name, &context()).unwrap();
        (place.path(), server.link(&place))
    }

    #[test]
    fn files_go_to_the_folder_and_links_to_its_address() {
        let mut server = Server { folder: "/var/www//shots/".into(), ..Server::default() };
        assert_eq!(place(&server, "a b.png"), ("var/www/shots/a b.png".into(), None));
        server.subfolder = "%y/../%mo".into();
        server.address = "pictures.example/s/".into();
        let link = "https://pictures.example/s/2026/12/a%20b%E5%9C%96.png";
        assert_eq!(place(&server, "a b圖.png"), ("var/www/shots/2026/12/a b圖.png".into(), Some(link.into())));
        server.file_name = "shot-%i".into();
        server.address = "http://192.0.2.1:8080".into();
        assert_eq!(place(&server, "x.tar.gz").1.unwrap(), "http://192.0.2.1:8080/2026/12/shot-12.gz");
        assert!(server.place("a", &context()).unwrap().absolute);
        server.folder = "a\nDELE b".into();
        assert!(server.place("a", &context()).is_err());
        // Neither can the name of a local file leave the folder.
        server = Server::default();
        assert_eq!(place(&server, "..\\a/b\r\n.png").0, ".._a_b__.png");
        let long = "x".repeat(200) + ".png";
        assert!(place(&server, &long).0.ends_with("x.png"));
    }

    #[test]
    fn passwords_are_bound_to_the_server_and_not_to_its_name() {
        let server = Server { host: "files.example".into(), user: "me".into(), name: "A".into(), ..Server::default() };
        let renamed = Server { name: "B".into(), folder: "x".into(), ..server.clone() };
        assert_eq!(server.password_id(), renamed.password_id());
        for other in [
            Server { host: "evil.example".into(), ..server.clone() },
            Server { port: 2121, ..server.clone() },
            Server { protocol: Protocol::Ftp, ..server.clone() },
            Server { user: "you".into(), ..server.clone() },
        ] {
            assert_ne!(server.password_id(), other.password_id());
        }
        assert_eq!(Server { user: " ".into(), ..server.clone() }.password_id(), None);
        // The password of a key belongs to its file.
        let key = Server { login: Login::Key, key_file: "/k".into(), ..server.clone() };
        assert_eq!(key.password_id().unwrap(), "key:/k");
        assert_eq!(Server { login: Login::Agent, ..server }.password_id(), None);
    }

    #[test]
    fn hosts_may_be_entered_as_addresses() {
        let parts = |host: &str, port| {
            let server = Server { host: host.into(), port, ..Server::default() };
            (server.host_and_port(), server.authority())
        };
        let of = |host: &str, port, authority: &str| ((host.to_owned(), port), authority.to_owned());
        assert_eq!(parts(" files.example ", 0), of("files.example", 22, "files.example"));
        assert_eq!(parts("ftp://files.example:2121/", 0), of("files.example", 2121, "files.example:2121"));
        assert_eq!(parts("files.example", 2121), of("files.example", 2121, "files.example:2121"));
        assert_eq!(parts("2001:db8::1", 0), of("2001:db8::1", 22, "[2001:db8::1]"));
        assert_eq!(parts("[2001:db8::1]:2121", 0), of("2001:db8::1", 2121, "[2001:db8::1]:2121"));

        for host in ["sftp://files.example:2222/", "files.example:22", "[2001:db8::1]:2222", "2001:db8::1"] {
            let entered = Server { host: host.into(), ..Server::default() };
            let mut tidy = entered.clone();
            tidy.tidy();
            assert_eq!(tidy.identity(), entered.identity());
            assert_eq!((tidy.host.contains('/'), tidy.port), (false, if host.contains("2222") { 2222 } else { 0 }));
        }
    }

    /// Whatever it waits for, an answer to the connection included.
    #[test]
    fn connecting_can_be_stopped() {
        use crate::upload::tests::{cancelled, stop_soon};
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = silent.local_addr().unwrap().to_string();
        std::thread::scope(|scope| {
            for protocol in Protocol::ALL {
                let host = if protocol == Protocol::S3 { format!("https://{address}") } else { address.clone() };
                let server = Server { protocol, host, user: "me".into(), bucket: "b".into(), ..Server::default() };
                scope.spawn(move || {
                    let mut source = stop_soon(Source::from_bytes("a", vec![1; 10]));
                    let reason = cancelled(|| server.upload(Some("pw"), &mut source, &context()));
                    assert_eq!(reason, Cancelled { remains: false }, "{protocol:?}");
                });
            }
        });
    }

    #[test]
    fn a_missing_password_is_told_apart() {
        let server = Server { protocol: Protocol::S3, user: "me".into(), bucket: "b".into(), ..Server::default() };
        let error = server.log_in(None).unwrap_err().context("Upload failed");
        assert_eq!(error.downcast_ref(), Some(&Problem::Password { refused: false }));
    }
}
