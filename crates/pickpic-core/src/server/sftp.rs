//! Uploads over SSH.

use super::{encode, Login, Place, Problem, Remote, Server};
use crate::i18n::t;
use crate::transfer::{Cancelled, Progress};
use crate::upload::Source;
use anyhow::{anyhow, bail, ensure, Context as _, Result};
use russh::client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::agent::client::{AgentClient, AgentStream};
use russh::keys::{Error as KeyError, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::{Disconnect, MethodKind};
use russh_sftp::client::{Config as SftpConfig, SftpSession};
use russh_sftp::protocol::OpenFlags;
use std::future::Future;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::runtime::Runtime;

const CONNECT: Duration = Duration::from_secs(20);
/// Without anything happening.
const PATIENCE: Duration = Duration::from_secs(90);
/// To remove what was sent of a file that is not wanted any more. It has to wait
/// for what is still on the way.
const TIDY: Duration = Duration::from_secs(20);
/// As much as fits into one packet together with its header.
const CHUNK: usize = 32_000;

pub struct Sftp {
    /// The connection only makes progress while something waits on this.
    runtime: Runtime,
    session: Handle<Check>,
    files: SftpSession,
    base: String,
}

/// Compares the key of the server with the one that the user has confirmed.
struct Check {
    confirmed: String,
    /// The fingerprint of a key that was not accepted.
    refused: Arc<Mutex<Option<String>>>,
}

impl client::Handler for Check {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, russh::Error> {
        let found = key.public_key().fingerprint(HashAlg::Sha256).to_string();
        let accepted = found == self.confirmed;
        if !accepted {
            *self.refused.lock().unwrap() = Some(found);
        }
        Ok(accepted)
    }
}

type Agent = AgentClient<Box<dyn AgentStream + Send + Unpin>>;

#[cfg(unix)]
async fn agent() -> Result<Agent, KeyError> {
    Ok(AgentClient::connect_env().await?.dynamic())
}

/// That of Windows 10, or else the one of PuTTY.
#[cfg(windows)]
async fn agent() -> Result<Agent, KeyError> {
    match AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent").await {
        Ok(agent) => Ok(agent.dynamic()),
        Err(_) => Ok(AgentClient::connect_pageant().await?.dynamic()),
    }
}

fn load_key(file: &str, passphrase: Option<&str>) -> Result<PrivateKey> {
    ensure!(!file.trim().is_empty(), t("no key file is chosen", "沒有選擇金鑰檔"));
    let mut path = PathBuf::from(file.trim());
    if let (Ok(rest), Some(home)) = (path.strip_prefix("~"), std::env::home_dir()) {
        path = home.join(rest);
    }
    match russh::keys::load_secret_key(&path, None) {
        Ok(key) => Ok(key),
        Err(KeyError::KeyIsEncrypted) => {
            let passphrase = passphrase.ok_or(Problem::Password { refused: false })?;
            russh::keys::load_secret_key(&path, Some(passphrase)).map_err(|e| {
                log::info!("cannot decrypt the key: {e}");
                Problem::Password { refused: true }.into()
            })
        }
        Err(e) => Err(anyhow!("{}: {e}", path.display())),
    }
}

async fn log_in(session: &mut Handle<Check>, server: &Server, password: Option<&str>) -> Result<()> {
    let user = server.user.trim();
    match server.login {
        Login::Password => {
            let password = password.ok_or(Problem::Password { refused: false })?;
            let AuthResult::Failure { remaining_methods, .. } = session.authenticate_password(user, password).await?
            else {
                return Ok(());
            };
            if remaining_methods.contains(&MethodKind::KeyboardInteractive) && answer(session, user, password).await? {
                return Ok(());
            }
            let possible = [MethodKind::Password, MethodKind::KeyboardInteractive];
            let possible = remaining_methods.is_empty() || possible.iter().any(|m| remaining_methods.contains(m));
            ensure!(possible, t("the server does not accept passwords", "伺服器不接受密碼登入"));
            bail!(Problem::Password { refused: true })
        }
        Login::Key => {
            let key = Arc::new(load_key(&server.key_file, password)?);
            let hash = session.best_supported_rsa_hash().await?.flatten();
            let result = session.authenticate_publickey(user, PrivateKeyWithHashAlg::new(key, hash)).await?;
            ensure!(result.success(), t("the server does not accept this key", "伺服器不接受這把金鑰"));
            Ok(())
        }
        Login::Agent => {
            let missing = || t("no ssh-agent is running", "ssh-agent 沒有執行");
            let mut agent = agent().await.with_context(missing)?;
            let keys = agent.request_identities().await.with_context(missing)?;
            ensure!(!keys.is_empty(), t("the ssh-agent has no keys", "ssh-agent 裡沒有金鑰"));
            let hash = session.best_supported_rsa_hash().await?.flatten();
            for key in keys {
                let key = key.public_key().into_owned();
                let attempt = session.authenticate_publickey_with(user, key, hash, &mut agent).await;
                if attempt.map_err(|e| anyhow!("ssh-agent: {e}"))?.success() {
                    return Ok(());
                }
            }
            bail!(t("the server accepts none of the keys in the ssh-agent", "伺服器不接受 ssh-agent 裡的任何金鑰"))
        }
    }
}

/// Some servers ask for the password as if they were talking to the user.
async fn answer(session: &mut Handle<Check>, user: &str, password: &str) -> Result<bool> {
    let mut step = session.authenticate_keyboard_interactive_start(user, None).await?;
    // One round for the password; the second has no questions with some servers.
    for _ in 0..3 {
        let prompts = match step {
            KeyboardInteractiveAuthResponse::Success => return Ok(true),
            KeyboardInteractiveAuthResponse::Failure { .. } => return Ok(false),
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => prompts,
        };
        let more = t("the server asks for more than a password", "伺服器要求密碼以外的驗證");
        ensure!(prompts.len() <= 1, "{more}");
        let answers = prompts.iter().map(|_| password.to_owned()).collect();
        step = session.authenticate_keyboard_interactive_respond(answers).await?;
    }
    Ok(matches!(step, KeyboardInteractiveAuthResponse::Success))
}

/// Gives up the work as soon as the upload is stopped.
async fn unless_stopped<T>(progress: &Progress, work: impl Future<Output = Result<T>>) -> Result<T> {
    let stopped = async {
        while !progress.is_stopped() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::select! {
        result = work => result,
        () = stopped => Err(Cancelled { remains: false }.into()),
    }
}

impl Sftp {
    pub fn connect(server: &Server, password: Option<&str>, progress: &Progress) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        match runtime.block_on(unless_stopped(progress, Self::open(server, password))) {
            Ok((session, files)) => {
                Ok(Self { runtime, session, files, base: format!("sftp://{}", server.authority()) })
            }
            Err(e) => {
                // Dropping it would wait for a name that is still being looked up.
                runtime.shutdown_background();
                Err(e)
            }
        }
    }

    async fn open(server: &Server, password: Option<&str>) -> Result<(Handle<Check>, SftpSession)> {
        let (host, port) = server.host_and_port();
        let place = format!("{host}:{port}");
        let stream = tokio::time::timeout(CONNECT, tokio::net::TcpStream::connect((host, port))).await;
        let stream =
            stream.unwrap_or_else(|_| Err(std::io::ErrorKind::TimedOut.into())).map_err(|e| anyhow!("{place}: {e}"))?;
        stream.set_nodelay(true)?;
        let refused = Arc::new(Mutex::new(None));
        let confirmed = server.fingerprint.trim().to_owned();
        let changed = !confirmed.is_empty();
        let mut config = client::Config::default();
        config.inactivity_timeout = Some(PATIENCE);
        let connected = client::connect_stream(Arc::new(config), stream, Check { confirmed, refused: refused.clone() });
        let mut session = match tokio::time::timeout(PATIENCE, connected).await {
            Ok(Ok(session)) => session,
            other => {
                if let Some(fingerprint) = refused.lock().unwrap().take() {
                    bail!(Problem::Identity { fingerprint, changed });
                }
                match other {
                    Ok(Err(e)) => bail!("{place}: {e}"),
                    _ => bail!("{place}: {}", std::io::Error::from(std::io::ErrorKind::TimedOut)),
                }
            }
        };
        log_in(&mut session, server, password).await?;
        let channel = session.channel_open_session().await?;
        let unavailable = || t("the server does not offer SFTP", "伺服器沒有提供 SFTP");
        channel.request_subsystem(true, "sftp").await.with_context(unavailable)?;
        let config = SftpConfig { request_timeout_secs: PATIENCE.as_secs(), ..SftpConfig::default() };
        let files = SftpSession::new_with_config(channel.into_stream(), config).await.with_context(unavailable)?;
        Ok((session, files))
    }
}

/// The folder as the server knows it, starting at the root or at home.
fn folder(place: &Place) -> String {
    match (place.absolute, place.folders.join("/")) {
        (true, folders) => format!("/{folders}"),
        (false, folders) if folders.is_empty() => ".".into(),
        (false, folders) => folders,
    }
}

async fn create(files: &SftpSession, folder: &str) -> Result<()> {
    if files.metadata(folder).await.is_err() {
        for (end, _) in folder.match_indices('/').chain([(folder.len(), "")]).filter(|(end, _)| *end > 0) {
            let part = &folder[..end];
            if files.metadata(part).await.is_err() {
                files.create_dir(part).await.with_context(|| part.to_owned())?;
            }
        }
    }
    Ok(())
}

async fn send(files: &SftpSession, place: &Place, source: &mut Source) -> Result<String> {
    let (folder, progress) = (folder(place), source.progress());
    unless_stopped(&progress, create(files, &folder)).await?;
    // From here on, a file with this name that was there before is gone.
    progress.check()?;
    let path = format!("{folder}/{}", place.name);
    let flags = OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE;
    let mut file = files.open_with_flags(&path, flags).await.with_context(|| path.clone())?;
    let copy = async {
        let (mut buffer, mut reader) = (vec![0; CHUNK], source.reader()?);
        loop {
            match reader.read(&mut buffer)? {
                0 => break,
                n => file.write_all(&buffer[..n]).await?,
            }
        }
        // Waits until everything is confirmed.
        Ok(file.shutdown().await?)
    };
    let sent = unless_stopped(&progress, copy).await;
    if sent.is_err() && progress.is_stopped() {
        let remove = async {
            // Some servers do not remove files that are open.
            let _ = file.shutdown().await;
            files.remove_file(&path).await
        };
        let removed = tokio::time::timeout(TIDY, remove).await;
        log::info!("removing what was sent: {removed:?}");
        bail!(Cancelled { remains: !matches!(removed, Ok(Ok(()))) });
    }
    sent?;
    Ok(files.canonicalize(&path).await.unwrap_or(path))
}

impl Remote for Sftp {
    fn send(&mut self, place: &Place, source: &mut Source) -> Result<String> {
        let path = self.runtime.block_on(send(&self.files, place, source))?;
        let parts = path.split('/').filter(|part| !part.is_empty());
        Ok(parts.fold(self.base.clone(), |link, part| link + "/" + &encode(part)))
    }

    fn remove(&mut self, place: &Place) -> Result<()> {
        let path = format!("{}/{}", folder(place), place.name);
        Ok(self.runtime.block_on(self.files.remove_file(&path))?)
    }
}

impl Drop for Sftp {
    fn drop(&mut self) {
        let farewell = self.session.disconnect(Disconnect::ByApplication, "", "");
        let _ = self.runtime.block_on(async { tokio::time::timeout(Duration::from_secs(2), farewell).await });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_start_at_the_root_or_at_home() {
        let place = |absolute, folders: &[&str]| Place {
            absolute,
            folders: folders.iter().map(|&f| f.to_owned()).collect(),
            name: "x".into(),
        };
        assert_eq!(folder(&place(true, &["a", "b c"])), "/a/b c");
        assert_eq!(folder(&place(false, &["a", "b"])), "a/b");
        assert_eq!((folder(&place(false, &[])), folder(&place(true, &[]))), (".".into(), "/".into()));
    }
}
