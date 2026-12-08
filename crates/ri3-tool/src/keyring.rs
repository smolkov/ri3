//! Forge tokens in the desktop keyring, through the Secret Service
//! D-Bus API (`org.freedesktop.secrets`), with the `plain` session: the
//! token passes over the user's own session bus only.

use std::collections::HashMap;

use zbus::blocking::Connection;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use crate::error::{Result, ToolError};

const DEST: &str = "org.freedesktop.secrets";
const SERVICE_PATH: &str = "/org/freedesktop/secrets";
const SERVICE: &str = "org.freedesktop.Secret.Service";
const COLLECTION: &str = "org.freedesktop.Secret.Collection";

type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

fn fail(e: impl std::fmt::Display) -> ToolError {
    ToolError::new(format!("the keyring: {e}")).hint(
        "is a keyring running (GNOME Keyring, KeePassXC)? Else set `token = \"env:…\"` \
         or a file in [backup.github] or [backup.gitlab]",
    )
}

fn attributes(service: &str) -> HashMap<&'static str, String> {
    HashMap::from([
        ("application", "ri3-tool".to_owned()),
        ("service", service.to_owned()),
    ])
}

struct Keyring {
    conn: Connection,
    session: OwnedObjectPath,
}

impl Keyring {
    fn open() -> Result<Self> {
        let conn = Connection::session().map_err(fail)?;
        let reply = conn
            .call_method(
                Some(DEST),
                SERVICE_PATH,
                Some(SERVICE),
                "OpenSession",
                &("plain", Value::from("")),
            )
            .map_err(fail)?;
        let (_, session): (OwnedValue, OwnedObjectPath) =
            reply.body().deserialize().map_err(fail)?;
        Ok(Self { conn, session })
    }

    fn call<B, R>(&self, path: &str, iface: &str, method: &str, body: &B) -> Result<R>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
        R: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
    {
        let reply = self
            .conn
            .call_method(Some(DEST), path, Some(iface), method, body)
            .map_err(fail)?;
        reply.body().deserialize().map_err(fail)
    }
}

/// The token stored for `service` (`github`, `gitlab`), if any.
pub fn get(service: &str) -> Result<Option<String>> {
    let k = Keyring::open()?;
    let (unlocked, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = k.call(
        SERVICE_PATH,
        SERVICE,
        "SearchItems",
        &(attributes(service),),
    )?;
    if unlocked.is_empty() {
        if locked.is_empty() {
            return Ok(None);
        }
        return Err(ToolError::new("the keyring is locked")
            .hint("unlock it (log in to the desktop once), then run the command again"));
    }
    let secrets: HashMap<OwnedObjectPath, Secret> =
        k.call(SERVICE_PATH, SERVICE, "GetSecrets", &(unlocked, &k.session))?;
    Ok(secrets
        .into_values()
        .next()
        .and_then(|(_, _, value, _)| String::from_utf8(value).ok()))
}

/// Stores `token` for `service`, replacing an old one.
pub fn set(service: &str, token: &str) -> Result<()> {
    let k = Keyring::open()?;
    let (collection,): (OwnedObjectPath,) =
        k.call(SERVICE_PATH, SERVICE, "ReadAlias", &("default",))?;
    if collection.as_str() == "/" {
        return Err(ToolError::new("the keyring has no default collection")
            .hint("create one in the keyring app (Seahorse, KeePassXC)"));
    }
    let label = format!("ri3-tool {service} token");
    let mut props: HashMap<&str, Value> = HashMap::new();
    props.insert("org.freedesktop.Secret.Item.Label", Value::from(label));
    props.insert(
        "org.freedesktop.Secret.Item.Attributes",
        Value::from(attributes(service)),
    );
    let session = ObjectPath::try_from(k.session.as_str()).map_err(fail)?;
    let secret = (
        session,
        Vec::<u8>::new(),
        token.as_bytes().to_vec(),
        "text/plain",
    );
    let (_item, prompt): (OwnedObjectPath, OwnedObjectPath) = k.call(
        collection.as_str(),
        COLLECTION,
        "CreateItem",
        &(props, secret, true),
    )?;
    if prompt.as_str() != "/" {
        return Err(ToolError::new("the keyring asks to be unlocked first")
            .hint("unlock it (log in to the desktop once), then run `ri3-tool login` again"));
    }
    Ok(())
}
