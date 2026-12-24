//! Passwords kept by the keyring of the desktop, through the Secret Service that
//! GNOME, KDE and KeePassXC offer.

use anyhow::{ensure, Context as _, Result};
use std::collections::HashMap;
use std::path::Path;
use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

const SERVICE: &str = "org.freedesktop.secrets";
const ROOT: &str = "/org/freedesktop/secrets";

/// Session, parameters, value and its type.
type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

pub struct Vault(());

fn attributes(id: &str) -> HashMap<&str, &str> {
    HashMap::from([("application", "pickpic"), ("server", id)])
}

struct Service {
    bus: Connection,
    /// Secrets travel over the bus of this user as they are. Encrypting them
    /// would not help against programs that can listen there.
    session: OwnedObjectPath,
}

impl Service {
    fn open() -> Result<Self> {
        let bus = Connection::session().context("there is no session bus")?;
        let service = Proxy::new(&bus, SERVICE, ROOT, "org.freedesktop.Secret.Service")?;
        let (_, session): (OwnedValue, OwnedObjectPath) =
            service.call("OpenSession", &("plain", Value::from(""))).context("there is no keyring")?;
        Ok(Self { bus, session })
    }

    fn proxy<'a>(&self, path: &'a ObjectPath, interface: &'a str) -> Result<Proxy<'a>> {
        Ok(Proxy::new(&self.bus, SERVICE, path, interface)?)
    }

    fn service(&self) -> Result<Proxy<'static>> {
        Ok(Proxy::new(&self.bus, SERVICE, ROOT, "org.freedesktop.Secret.Service")?)
    }

    /// Lets the keyring ask the user, usually for the password that opens it.
    fn prompt(&self, path: &ObjectPath) -> Result<OwnedValue> {
        let rule = format!("type='signal',interface='org.freedesktop.Secret.Prompt',member='Completed',path='{path}'");
        // Subscribe first: the answer may arrive before the call returns.
        let mut answers = MessageIterator::for_match_rule(rule.as_str(), &self.bus, Some(4))?;
        let _: () = self.proxy(path, "org.freedesktop.Secret.Prompt")?.call("Prompt", &(""))?;
        let answer = answers.next().context("the keyring went away")??;
        let (dismissed, result): (bool, OwnedValue) = answer.body().deserialize()?;
        ensure!(!dismissed, "the keyring was not opened");
        Ok(result)
    }

    /// The item with this password, and whether it is still locked.
    fn search(&self, id: &str) -> Result<Option<(OwnedObjectPath, bool)>> {
        let (open, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) =
            self.service()?.call("SearchItems", &(attributes(id),))?;
        let locked = locked.into_iter().map(|item| (item, true));
        Ok(open.into_iter().map(|item| (item, false)).chain(locked).next())
    }

    fn unlock(&self, path: &ObjectPath) -> Result<()> {
        let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) = self.service()?.call("Unlock", &(vec![path],))?;
        if prompt.as_str() != "/" {
            self.prompt(&prompt)?;
        }
        Ok(())
    }

    /// Where new passwords go. A desktop that has none yet lets the user create it.
    fn collection(&self) -> Result<OwnedObjectPath> {
        let service = self.service()?;
        let found: OwnedObjectPath = service.call("ReadAlias", &("default",))?;
        if found.as_str() != "/" {
            return Ok(found);
        }
        let label = HashMap::from([("org.freedesktop.Secret.Collection.Label", Value::from("Default"))]);
        let (created, prompt): (OwnedObjectPath, OwnedObjectPath) =
            service.call("CreateCollection", &(label, "default"))?;
        if prompt.as_str() == "/" {
            return Ok(created);
        }
        Ok(OwnedObjectPath::try_from(self.prompt(&prompt)?)?)
    }
}

impl Vault {
    /// The directory is only needed on Windows.
    pub fn new(_dir: &Path) -> Self {
        Self(())
    }

    /// The password for `id`. A locked keyring is opened if it may `ask` the user.
    pub fn find(&self, id: &str, ask: bool) -> Result<Option<String>> {
        let service = Service::open()?;
        let Some((item, locked)) = service.search(id)? else { return Ok(None) };
        if locked {
            ensure!(ask, "the keyring is locked");
            service.unlock(&item)?;
        }
        let item = service.proxy(&item, "org.freedesktop.Secret.Item")?;
        let (_, _, value, _): Secret = item.call("GetSecret", &(&service.session,))?;
        Ok(Some(String::from_utf8(value)?))
    }

    /// Fails if there is no keyring; nothing is written elsewhere then.
    pub fn keep(&self, id: &str, secret: &str) -> Result<()> {
        let service = Service::open()?;
        let collection = service.collection()?;
        service.unlock(&collection)?;
        let properties = HashMap::from([
            ("org.freedesktop.Secret.Item.Label", Value::from(format!("PickPic: {id}"))),
            ("org.freedesktop.Secret.Item.Attributes", Value::from(attributes(id))),
        ]);
        let content = (&service.session, Vec::<u8>::new(), secret.as_bytes(), "text/plain; charset=utf8");
        let (_, prompt): (OwnedObjectPath, OwnedObjectPath) = service
            .proxy(&collection, "org.freedesktop.Secret.Collection")?
            .call("CreateItem", &(properties, content, true))?;
        if prompt.as_str() != "/" {
            service.prompt(&prompt)?;
        }
        Ok(())
    }

    pub fn forget(&self, id: &str) -> Result<()> {
        let service = Service::open()?;
        if let Some((item, _)) = service.search(id)? {
            let prompt: OwnedObjectPath = service.proxy(&item, "org.freedesktop.Secret.Item")?.call("Delete", &())?;
            if prompt.as_str() != "/" {
                service.prompt(&prompt)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run by `tools/test-servers.sh`, which starts a keyring.
    #[test]
    #[ignore = "needs a keyring"]
    fn passwords_are_kept_replaced_and_forgotten() {
        let (vault, id) = (Vault::new(Path::new("")), "sftp://me@files.example:22");
        assert_eq!(vault.find(id, false).unwrap(), None);
        vault.forget(id).unwrap();
        vault.keep(id, "first").unwrap();
        vault.keep(id, "密碼 \"2\"").unwrap();
        vault.keep("ftp://me@files.example:21", "other").unwrap();
        assert_eq!(vault.find(id, false).unwrap().as_deref(), Some("密碼 \"2\""));
        vault.forget(id).unwrap();
        assert_eq!(vault.find(id, false).unwrap(), None);
        assert_eq!(vault.find("ftp://me@files.example:21", false).unwrap().as_deref(), Some("other"));
    }
}
