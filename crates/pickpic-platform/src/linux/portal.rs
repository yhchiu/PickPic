//! Requests to the desktop portal, which asks the user before it lets a program see
//! the screen.

use anyhow::{bail, ensure, Context as _, Result};
use std::collections::HashMap;
use zbus::blocking::{Connection, MessageIterator};
use zbus::export::serde::Serialize;
use zbus::message::Message;
use zbus::zvariant::{DynamicType, OwnedObjectPath, OwnedValue, Value};

const SERVICE: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";

pub type Options<'a> = HashMap<&'a str, Value<'a>>;
pub type Answer = HashMap<String, OwnedValue>;

pub struct Portal {
    pub bus: Connection,
    interface: &'static str,
}

/// Unique, and valid as part of a path.
pub fn token() -> String {
    format!("pickpic{}", pickpic_core::naming::random_chars(b"0123456789abcdef", 12))
}

impl Portal {
    pub fn new(interface: &'static str) -> Result<Self> {
        Ok(Self { bus: Connection::session()?, interface })
    }

    /// Calls a method whose arguments `body` makes of the options, and waits for the
    /// user to answer. `None` means that the user declined.
    pub fn request<'a, B: Serialize + DynamicType>(
        &self,
        method: &str,
        mut options: Options<'a>,
        body: impl FnOnce(Options<'a>) -> B,
    ) -> Result<Option<Answer>> {
        let token = token();
        let sender = self.bus.unique_name().context("no bus name")?.trim_start_matches(':').replace('.', "_");
        let request = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
        // Subscribe first: the answer may arrive before the call returns.
        let rule =
            format!("type='signal',interface='org.freedesktop.portal.Request',member='Response',path='{request}'");
        let mut answers = MessageIterator::for_match_rule(rule.as_str(), &self.bus, Some(4))?;
        options.insert("handle_token", token.into());
        let actual: OwnedObjectPath = self.call(method, &body(options))?.body().deserialize()?;
        ensure!(actual.as_str() == request, "the portal is too old to track requests");
        let answer = answers.next().context("the portal went away")??;
        let (code, results): (u32, Answer) = answer.body().deserialize()?;
        match code {
            0 => Ok(Some(results)),
            1 => Ok(None),
            // The portal does not tell why, but the log of the desktop may.
            _ => bail!("the desktop did not answer the request ({method})"),
        }
    }

    /// Calls a method that answers at once.
    pub fn call<B: Serialize + DynamicType>(&self, method: &str, body: &B) -> Result<Message> {
        Ok(self.bus.call_method(Some(SERVICE), PATH, Some(self.interface), method, body)?)
    }

    /// A property that is a number; `None` if this portal does not have it.
    pub fn number(&self, name: &str) -> Option<u32> {
        let interface = Some("org.freedesktop.DBus.Properties");
        let reply = self.bus.call_method(Some(SERVICE), PATH, interface, "Get", &(self.interface, name)).ok()?;
        reply.body().deserialize::<OwnedValue>().ok()?.downcast_ref().ok()
    }
}
