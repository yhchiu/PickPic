//! The part of FTP that uploads need, with and without TLS.

use super::{encode, tls, Place, Problem, Protocol, Remote, Server};
use crate::i18n::t;
use crate::transfer::{Cancelled, Progress};
use crate::upload::Source;
use anyhow::{anyhow, bail, ensure, Context as _, Result};
use rustls::{ClientConnection, StreamOwned};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

const CONNECT: Duration = Duration::from_secs(20);
/// Without anything happening.
const PATIENCE: Duration = Duration::from_secs(90);

enum Stream {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Read for Stream {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(buffer),
            Self::Tls(stream) => stream.read(buffer),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.write(bytes),
            Self::Tls(stream) => stream.write(bytes),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(stream) => stream.flush(),
            Self::Tls(stream) => stream.flush(),
        }
    }
}

impl Stream {
    /// Tells the other side that everything was sent. With TLS it could not be told
    /// from a broken connection otherwise.
    fn finish(mut self) -> std::io::Result<()> {
        if let Self::Tls(stream) = &mut self {
            stream.conn.send_close_notify();
        }
        self.flush()?;
        let socket = match &mut self {
            Self::Plain(stream) => stream,
            Self::Tls(stream) => &mut stream.sock,
        };
        socket.shutdown(Shutdown::Write)?;
        // Closing it with something unread, such as the tickets of TLS, would reset
        // the connection and take away what the server has not read yet.
        socket.set_read_timeout(Some(Duration::from_secs(10)))?;
        let _ = std::io::copy(socket, &mut std::io::sink());
        Ok(())
    }
}

struct Reply {
    code: u16,
    text: String,
}

impl Reply {
    fn is_done(&self) -> bool {
        (200..300).contains(&self.code)
    }

    fn ok(self) -> Result<Self> {
        ensure!(self.is_done(), "{} {}", self.code, self.text);
        Ok(self)
    }
}

pub struct Ftp {
    control: BufReader<Stream>,
    /// Where data connections go, whatever address the server claims to have:
    /// behind a router it often does not know the right one.
    peer: IpAddr,
    tls: Option<tls::Client>,
    /// Scheme, host and port.
    base: String,
}

fn open(addresses: impl Iterator<Item = SocketAddr>) -> std::io::Result<TcpStream> {
    let mut result = Err(std::io::ErrorKind::NotFound.into());
    for address in addresses {
        result = TcpStream::connect_timeout(&address, CONNECT);
        if let Ok(stream) = &result {
            stream.set_read_timeout(Some(PATIENCE))?;
            stream.set_write_timeout(Some(PATIENCE))?;
            stream.set_nodelay(true)?;
            break;
        }
    }
    result
}

/// Ends it at once, without sending what the system still holds. Other threads
/// that are waiting for it notice as well.
fn abort(socket: &TcpStream) {
    let _ = socket2::SockRef::from(socket).set_linger(Some(Duration::ZERO));
    let _ = socket.shutdown(Shutdown::Both);
}

impl Ftp {
    pub fn connect(server: &Server, password: Option<&str>, progress: &Progress) -> Result<Self> {
        let (host, port) = server.host_and_port();
        let connected = (host.as_str(), port).to_socket_addrs().and_then(open);
        let stream = connected.map_err(|e| anyhow!("{host}:{port}: {e}"))?;
        let peer = stream.peer_addr()?.ip();
        let socket = stream.try_clone()?;
        let _watch = progress.on_stop(move |_| abort(&socket));
        let tls = match server.protocol {
            Protocol::Ftp => None,
            _ => Some(tls::Client::new(&host, &server.fingerprint)?),
        };
        let implicit = tls.as_ref().filter(|_| server.protocol == Protocol::FtpsImplicit);
        let stream = match implicit {
            Some(tls) => Stream::Tls(Box::new(tls.wrap(stream)?)),
            None => Stream::Plain(stream),
        };
        let scheme = if implicit.is_some() { "ftps" } else { "ftp" };
        let base = format!("{scheme}://{}", server.authority());
        let mut ftp = Self { control: BufReader::new(stream), peer, tls, base };
        let mut greeting = ftp.reply()?;
        while greeting.code < 200 {
            greeting = ftp.reply()?;
        }
        greeting.ok()?;
        if ftp.tls.is_some() {
            ftp.secure()?;
        }
        ftp.log_in(server.user.trim(), password)?;
        // Many servers use this encoding anyway and do not know the command.
        ftp.command("OPTS UTF8 ON")?;
        ftp.command("TYPE I")?.ok()?;
        Ok(ftp)
    }

    /// Encrypts this connection, unless it is already, and those for data.
    fn secure(&mut self) -> Result<()> {
        if let Stream::Plain(stream) = self.control.get_ref() {
            let stream = stream.try_clone()?;
            let reply = self.command("AUTH TLS")?;
            let refused = || t("the server does not encrypt connections", "伺服器不支援加密連線");
            reply.ok().with_context(refused)?;
            // Whatever came along was not protected and may be from somebody else.
            ensure!(self.control.buffer().is_empty(), "unexpected data before the encryption");
            let tls = self.tls.as_ref().context("no encryption")?;
            self.control = BufReader::new(Stream::Tls(Box::new(tls.wrap(stream)?)));
        }
        self.command("PBSZ 0")?.ok()?;
        self.command("PROT P")?.ok().map(drop)
    }

    fn log_in(&mut self, user: &str, password: Option<&str>) -> Result<()> {
        let anonymous = user.is_empty();
        let reply = self.command(&format!("USER {}", if anonymous { "anonymous" } else { user }))?;
        if reply.code != 331 {
            return reply.ok().map(drop);
        }
        let password = if anonymous { "guest@" } else { password.ok_or(Problem::Password { refused: false })? };
        let reply = self.command(&format!("PASS {password}"))?;
        if reply.code == 530 && !anonymous {
            log::info!("the login was refused: {}", reply.text);
            bail!(Problem::Password { refused: true });
        }
        reply.ok().map(drop)
    }

    fn command(&mut self, command: &str) -> Result<Reply> {
        // A line break would start another command.
        ensure!(!command.contains(['\r', '\n', '\0']), "a command must be a single line");
        let stream = self.control.get_mut();
        stream.write_all(format!("{command}\r\n").as_bytes())?;
        stream.flush()?;
        self.reply()
    }

    fn line(&mut self) -> Result<String> {
        let mut line = Vec::new();
        (&mut self.control).take(8192).read_until(b'\n', &mut line).context("no answer from the server")?;
        ensure!(line.ends_with(b"\n"), t("the server closed the connection", "伺服器中斷了連線"));
        Ok(String::from_utf8_lossy(&line).trim_end().to_owned())
    }

    fn reply(&mut self) -> Result<Reply> {
        let first = self.line()?;
        let code = first.get(..3).and_then(|c| c.parse().ok()).with_context(|| format!("not FTP: {first}"))?;
        let mut last = first.clone();
        // "230-" starts one with several lines, which ends with "230 ".
        if first[3..].starts_with('-') {
            let end = format!("{code} ");
            while !last.starts_with(&end) {
                last = self.line()?;
            }
        }
        Ok(Reply { code, text: last.get(4..).unwrap_or_default().to_owned() })
    }

    /// Goes there, creating what is missing.
    fn enter(&mut self, place: &Place) -> Result<()> {
        if place.absolute {
            self.command("CWD /")?.ok()?;
        }
        for folder in &place.folders {
            if self.command(&format!("CWD {folder}"))?.is_done() {
                continue;
            }
            let made = self.command(&format!("MKD {folder}"))?.ok();
            let entered = self.command(&format!("CWD {folder}"))?.ok();
            entered.or_else(|e| made.and(Err(e))).with_context(|| folder.clone())?;
        }
        Ok(())
    }

    /// Opens a connection for data.
    fn passive(&mut self) -> Result<TcpStream> {
        let reply = self.command("EPSV")?;
        let port = if reply.is_done() {
            reply.text.split('|').nth(3).and_then(|port| port.parse().ok())
        } else {
            let text = self.command("PASV")?.ok()?.text;
            let numbers: Vec<u16> = text.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
            numbers.last_chunk().map(|[high, low]| (high << 8) | low)
        };
        let port = port.context("the server did not say where to send the data")?;
        open([SocketAddr::new(self.peer, port)].into_iter())
            .with_context(|| t("no connection for the data", "無法建立資料連線"))
    }

    fn store(&mut self, name: &str, source: &mut Source) -> Result<()> {
        let (stream, progress) = (self.passive()?, source.progress());
        // From here on, a file with this name that was there before is gone.
        progress.check()?;
        let reply = self.command(&format!("STOR {name}"))?;
        ensure!((100..200).contains(&reply.code), "{} {}", reply.code, reply.text);
        let socket = stream.try_clone()?;
        let watch = progress.on_stop(move |_| abort(&socket));
        let send = || {
            let mut stream = match &self.tls {
                Some(tls) => Stream::Tls(Box::new(tls.wrap(stream)?)),
                None => Stream::Plain(stream),
            };
            let mut buffer = vec![0; 1 << 16];
            let mut reader = source.reader()?;
            loop {
                match reader.read(&mut buffer)? {
                    0 => return Ok(stream.finish()?),
                    n => stream.write_all(&buffer[..n])?,
                }
            }
        };
        let sent = send();
        drop(watch);
        // If it was interrupted, the server knows why.
        let stored = match (sent, self.reply()) {
            (Ok(()), reply) => reply.and_then(Reply::ok).map(drop),
            (Err(_), Ok(reply)) if !reply.is_done() => Err(anyhow!("{} {}", reply.code, reply.text)),
            (Err(e), _) => Err(e),
        };
        match stored {
            Err(reason) if progress.is_stopped() => {
                let removed = self.command(&format!("DELE {name}")).and_then(Reply::ok);
                log::info!("stopped: {reason:#}; removed: {:?}", removed.as_ref().map(|reply| reply.code));
                bail!(Cancelled { remains: removed.is_err() })
            }
            stored => stored,
        }
    }
}

impl Remote for Ftp {
    fn send(&mut self, place: &Place, source: &mut Source) -> Result<String> {
        self.enter(place)?;
        let shown = self.command("PWD")?;
        self.store(&place.name, source)?;
        // 257 "/folder with ""quotes""" and more
        let folder = shown.text.strip_prefix('"').filter(|_| shown.is_done()).and_then(|rest| rest.rsplit_once('"'));
        let folder = folder.map_or_else(|| place.folders.join("/"), |(path, _)| path.replace("\"\"", "\""));
        let parts = folder.split('/').filter(|part| !part.is_empty()).chain([place.name.as_str()]);
        Ok(parts.fold(self.base.clone(), |link, part| link + "/" + &encode(part)))
    }

    /// Only for a file that was just sent: its folder is still the current one.
    fn remove(&mut self, place: &Place) -> Result<()> {
        self.command(&format!("DELE {}", place.name))?.ok().map(drop)
    }
}

impl Drop for Ftp {
    fn drop(&mut self) {
        let _ = self.control.get_mut().write_all(b"QUIT\r\n");
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::context;
    use super::*;
    use std::net::TcpListener;

    type Session = std::thread::JoinHandle<(Vec<String>, Vec<u8>)>;

    /// Answers each line with the reply that belongs to its first word, and
    /// returns what it was told and sent.
    fn serve(replies: &'static [(&'static str, &'static str)]) -> (u16, Session) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let data = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let data_port = data.local_addr().unwrap().port();
        let thread = std::thread::spawn(move || {
            let mut control = BufReader::new(listener.accept().unwrap().0);
            let (mut commands, mut content) = (Vec::new(), Vec::new());
            control.get_mut().write_all(b"220-Welcome\r\n 220 is not the end\r\n220-\r\n220 Ready\r\n").unwrap();
            for line in [""; 100] {
                let mut line = line.to_owned();
                if control.read_line(&mut line).unwrap_or_default() == 0 {
                    break;
                }
                let line = line.trim_end().to_owned();
                let word = line.split(' ').next().unwrap();
                let reply = replies.iter().find(|(command, _)| *command == line || *command == word);
                let reply = reply.map_or("200 Fine", |(_, reply)| *reply);
                let port = format!("{},{}", data_port >> 8, data_port & 255);
                control.get_mut().write_all(format!("{}\r\n", reply.replace("PORT", &port)).as_bytes()).unwrap();
                if word == "STOR" && reply.starts_with('1') {
                    let end = data.accept().unwrap().0.read_to_end(&mut content);
                    let reply: &[u8] = if end.is_ok() { b"226 Stored\r\n" } else { b"426 Broken\r\n" };
                    control.get_mut().write_all(reply).unwrap();
                }
                commands.push(line);
            }
            (commands, content)
        });
        (port, thread)
    }

    fn server(port: u16) -> Server {
        Server { protocol: Protocol::Ftp, host: "127.0.0.1".into(), port, folder: "/a/b c".into(), ..Server::default() }
    }

    /// One without extended passive mode, behind a router, that still lacks a folder.
    #[test]
    fn copes_with_an_old_server() {
        let (port, thread) = serve(&[
            ("USER", "331 Password"),
            ("OPTS", "500 What?"),
            ("EPSV", "500 What?"),
            ("PASV", "227 Entering Passive Mode (10,9,8,7,PORT)"),
            ("CWD b c", "550 No such folder"),
            ("PWD", "257 \"/a/b \"\"c\" is current"),
            ("STOR", "150 Go"),
        ]);
        // It never lets anybody into "b c", so this fails after creating it.
        let mut source = Source::from_bytes("x.png", b"content".to_vec());
        let error = server(port).upload(None, &mut source, &context()).unwrap_err();
        assert_eq!(format!("{error:#}"), "b c: 550 No such folder");
        let (commands, _) = thread.join().unwrap();
        assert_eq!(commands[..2], ["USER anonymous", "PASS guest@"]);
        assert_eq!(commands[4..], ["CWD /", "CWD a", "CWD b c", "MKD b c", "CWD b c", "QUIT"]);

        let (port, thread) = serve(&[
            ("EPSV", "500 What?"),
            ("PASV", "227 Entering Passive Mode (10,9,8,7,PORT)"),
            ("PWD", "257 \"/a/b \"\"c\" is current"),
            ("STOR", "150 Go"),
        ]);
        let mut source = Source::from_bytes("x.png", b"content".to_vec());
        let link = server(port).upload(None, &mut source, &context()).unwrap().url;
        assert_eq!(link, format!("ftp://127.0.0.1:{port}/a/b%20%22c/x.png"));
        assert_eq!(thread.join().unwrap().1, b"content");
    }

    #[test]
    fn what_was_sent_before_a_stop_is_removed() {
        use crate::upload::tests::{cancelled, stopping};
        let attempt = |replies| {
            let (port, thread) = serve(replies);
            let reason = cancelled(|| server(port).upload(None, &mut stopping("x.mp4"), &context()));
            let (commands, content) = thread.join().unwrap();
            assert!(content.len() < 5_000_000, "{} bytes arrived", content.len());
            (reason, commands[commands.len() - 3..].join(", "))
        };
        const EPSV: (&str, &str) = ("EPSV", "500 What?");
        const PASV: (&str, &str) = ("PASV", "227 Entering Passive Mode (10,9,8,7,PORT)");
        const STOR: (&str, &str) = ("STOR", "150 Go");
        let clean = (Cancelled { remains: false }, "STOR x.mp4, DELE x.mp4, QUIT".into());
        assert_eq!(attempt(&[EPSV, PASV, STOR]), clean);
        // One that lets nobody remove anything.
        let kept = attempt(&[EPSV, PASV, STOR, ("DELE", "550 No")]);
        assert_eq!(kept, (Cancelled { remains: true }, clean.1));
    }

    #[test]
    fn reasons_come_from_the_server() {
        let attempt = |replies, user: &str| {
            let (port, thread) = serve(replies);
            let server = Server { user: user.into(), ..server(port) };
            let error = server.upload(Some("pw"), &mut Source::from_bytes("x", Vec::new()), &context()).unwrap_err();
            thread.join().unwrap();
            error
        };
        // Before the password was sent, it cannot be the reason.
        assert_eq!(attempt(&[("USER", "530 Use encryption")], "me").to_string(), "530 Use encryption");
        let refused = attempt(&[("USER", "331 Password"), ("PASS", "530 No")], "me");
        assert_eq!(refused.downcast_ref(), Some(&Problem::Password { refused: true }));
        assert_eq!(
            attempt(&[("EPSV", "229 (|||x|)")], "").to_string(),
            "the server did not say where to send the data"
        );
        assert!(attempt(&[], "me\r\nDELE x").to_string().contains("single line"));
    }
}
