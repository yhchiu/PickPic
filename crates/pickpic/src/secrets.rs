//! Passwords for servers: in memory while the program runs, and with the system
//! once they have worked.

use anyhow::Result;
use pickpic_core::server::Server;
use pickpic_platform::Vault;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// What keeps them for longer.
trait Keeper: Send {
    fn find(&self, id: &str, ask: bool) -> Result<Option<String>>;
    fn keep(&self, id: &str, secret: &str) -> Result<()>;
    fn forget(&self, id: &str) -> Result<()>;
}

impl Keeper for Vault {
    fn find(&self, id: &str, ask: bool) -> Result<Option<String>> {
        Vault::find(self, id, ask)
    }

    fn keep(&self, id: &str, secret: &str) -> Result<()> {
        Vault::keep(self, id, secret)
    }

    fn forget(&self, id: &str) -> Result<()> {
        Vault::forget(self, id)
    }
}

/// How far a password has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Entered, but no server has taken it yet.
    Entered,
    /// It works, but the system cannot keep it.
    Fleeting,
    Kept,
}

pub struct Secrets {
    known: Mutex<HashMap<String, (String, State)>>,
    /// Locked while it asks the user something, so it asks only one thing at a time.
    /// Gone once it has failed or the user has turned it down, which should not
    /// happen again and again.
    keeper: Mutex<Option<Box<dyn Keeper>>>,
}

impl Secrets {
    pub fn new(dir: &Path) -> Arc<Self> {
        Self::with(Box::new(Vault::new(dir)))
    }

    fn with(keeper: Box<dyn Keeper>) -> Arc<Self> {
        Arc::new(Self { known: Mutex::default(), keeper: Mutex::new(Some(keeper)) })
    }

    /// Of a password that is known already.
    pub fn state(&self, id: &str) -> Option<State> {
        self.known.lock().unwrap().get(id).map(|(_, state)| *state)
    }

    /// Uses this one from now on.
    pub fn enter(&self, id: &str, password: String) {
        self.known.lock().unwrap().insert(id.to_owned(), (password, State::Entered));
    }

    /// Takes back one that was entered but not used yet.
    pub fn withdraw(&self, id: &str) {
        let mut known = self.known.lock().unwrap();
        if known.get(id).is_some_and(|(_, state)| *state == State::Entered) {
            known.remove(id);
        }
    }

    /// Blocks, for as long as the user needs to open the keyring if it may `ask`.
    pub fn find(&self, id: &str, ask: bool) -> Option<String> {
        let known = |id| self.known.lock().unwrap().get(id).map(|(password, _)| password.clone());
        if let Some(password) = known(id) {
            return Some(password);
        }
        let mut keeper = self.keeper.lock().unwrap();
        // Another thread may have found it meanwhile.
        if let Some(password) = known(id) {
            return Some(password);
        }
        match keeper.as_ref()?.find(id, ask) {
            Ok(password) => {
                let password = password?;
                self.known.lock().unwrap().insert(id.to_owned(), (password.clone(), State::Kept));
                Some(password)
            }
            Err(e) => {
                log::info!("cannot look for a password: {e:#}");
                // Otherwise it may just be locked.
                if ask {
                    *keeper = None;
                }
                None
            }
        }
    }

    /// Blocks, as above.
    fn keep(&self, id: &str, password: &str) {
        let new = |known: &HashMap<String, (String, State)>| {
            known.get(id).is_some_and(|(own, state)| own == password && *state == State::Entered)
        };
        let mut keeper = self.keeper.lock().unwrap();
        if !new(&self.known.lock().unwrap()) {
            return;
        }
        let state = match keeper.as_ref().map(|keeper| keeper.keep(id, password)) {
            Some(Ok(())) => State::Kept,
            failure => {
                let reason = failure.and_then(Result::err).map(|e| format!(": {e:#}")).unwrap_or_default();
                log::info!("a password is only known until the program ends{reason}");
                *keeper = None;
                State::Fleeting
            }
        };
        let mut known = self.known.lock().unwrap();
        if new(&known) {
            known.insert(id.to_owned(), (password.to_owned(), state));
        }
    }

    pub fn forget(&self, id: &str) {
        let keeper = self.keeper.lock().unwrap();
        self.known.lock().unwrap().remove(id);
        if let Some(Err(e)) = keeper.as_ref().map(|keeper| keeper.forget(id)) {
            log::info!("cannot forget a password: {e:#}");
        }
    }

    /// Runs something with the password for this server, and keeps it if it works.
    pub fn using<T>(
        self: &Arc<Self>,
        server: &Server,
        ask: bool,
        run: impl FnOnce(Option<&str>) -> Result<T>,
    ) -> Result<T> {
        let id = server.password_id();
        let password = id.as_ref().and_then(|id| self.find(id, ask));
        let result = run(password.as_deref())?;
        if let (Some(id), Some(password)) = (id, password) {
            // The keyring may have a question, which should not hold up the result.
            let own = self.clone();
            std::thread::spawn(move || own.keep(&id, &password));
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::{bail, ensure};
    use std::time::Duration;

    #[derive(Clone, Default)]
    struct Fake {
        kept: Arc<Mutex<HashMap<String, String>>>,
        missing: bool,
        asked: Arc<Mutex<u32>>,
    }

    impl Keeper for Fake {
        fn find(&self, id: &str, ask: bool) -> Result<Option<String>> {
            *self.asked.lock().unwrap() += ask as u32;
            ensure!(!self.missing, "no keyring");
            Ok(self.kept.lock().unwrap().get(id).cloned())
        }

        fn keep(&self, id: &str, secret: &str) -> Result<()> {
            ensure!(!self.missing, "no keyring");
            self.kept.lock().unwrap().insert(id.into(), secret.into());
            Ok(())
        }

        fn forget(&self, id: &str) -> Result<()> {
            self.kept.lock().unwrap().remove(id);
            Ok(())
        }
    }

    fn server() -> (Server, String) {
        let server = Server { host: "files.example".into(), user: "me".into(), ..Server::default() };
        let id = server.password_id().unwrap();
        (server, id)
    }

    fn wait_for(secrets: &Secrets, id: &str, state: State) {
        for _ in 0..500 {
            if secrets.state(id) == Some(state) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("{:?} instead of {state:?}", secrets.state(id));
    }

    #[test]
    fn passwords_are_kept_once_they_have_worked() {
        let (fake, (server, id)) = (Fake::default(), server());
        let secrets = Secrets::with(Box::new(fake.clone()));
        assert!(secrets.using(&server, true, |password| Ok(password.is_none())).unwrap());
        secrets.enter(&id, "wrong".into());
        assert!(secrets.using(&server, true, |_| -> Result<()> { bail!("refused") }).is_err());
        assert_eq!((secrets.state(&id), fake.kept.lock().unwrap().len()), (Some(State::Entered), 0));
        secrets.enter(&id, "right".into());
        assert_eq!(secrets.using(&server, true, |p| Ok(p.map(str::to_owned))).unwrap().unwrap(), "right");
        wait_for(&secrets, &id, State::Kept);
        // After a restart.
        let secrets = Secrets::with(Box::new(fake.clone()));
        assert_eq!(secrets.state(&id), None);
        assert_eq!(secrets.find(&id, false).unwrap(), "right");
        assert_eq!(secrets.state(&id), Some(State::Kept));
        secrets.forget(&id);
        assert_eq!((secrets.find(&id, false), fake.kept.lock().unwrap().len()), (None, 0));
    }

    #[test]
    fn what_was_entered_can_be_taken_back() {
        let (fake, (_, id)) = (Fake::default(), server());
        fake.kept.lock().unwrap().insert(id.clone(), "old".into());
        let secrets = Secrets::with(Box::new(fake));
        secrets.enter(&id, "new".into());
        assert_eq!(secrets.find(&id, false).unwrap(), "new");
        secrets.withdraw(&id);
        assert_eq!(secrets.find(&id, false).unwrap(), "old");
        secrets.withdraw(&id);
        assert_eq!(secrets.state(&id), Some(State::Kept));
    }

    #[test]
    fn without_a_keyring_they_stay_in_memory() {
        let (server, id) = server();
        let fake = Fake { missing: true, ..Fake::default() };
        let secrets = Secrets::with(Box::new(fake.clone()));
        assert_eq!((secrets.find(&id, false), secrets.find(&id, true), secrets.find(&id, true)), (None, None, None));
        assert_eq!(*fake.asked.lock().unwrap(), 1);
        secrets.enter(&id, "right".into());
        secrets.using(&server, true, |_| Ok(())).unwrap();
        wait_for(&secrets, &id, State::Fleeting);
        assert_eq!(secrets.find(&id, true).unwrap(), "right");
    }
}
