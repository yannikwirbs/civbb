//! Stands in for the client's front end (#276) when trying a hub by hand: makes an account or signs in, opens an instance or
//! follows a link to one, and writes what `civbb-client view --ticket` needs to join.

use std::error::Error;
use std::fs;
use std::path::Path;
use std::time::Duration;

use civbb_hub_client::{Hub, Kind, Link, device_key};
use civbb_protocol::hex;
use serde_json::json;

const USAGE: &str = "usage: visit <name> [--invite <code for a new account>] [--link <link to an instance>] [--hub <address>]

The hub is the link's, or else http://127.0.0.1:7780. Without --link it takes the first instance that <name> may join, or opens one.
Keeps the account's key in out/<name>.key and writes out/<name>.ticket, which lets one client join within a minute.";

fn main() {
    if let Err(e) = visit() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn visit() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((name, flags)) = args.split_first().filter(|(name, _)| !name.starts_with('-')) else {
        return Err(USAGE.into());
    };
    let (mut invite, mut link, mut address) = (None, None, None);
    for pair in flags.chunks(2) {
        match pair {
            [flag, value] if flag == "--invite" => invite = Some(value),
            [flag, value] if flag == "--link" => link = Some(value.parse::<Link>()?),
            [flag, value] if flag == "--hub" => address = Some(value.as_str()),
            _ => return Err(USAGE.into()),
        }
    }
    let out = Path::new("out");
    fs::create_dir_all(out)?;
    let key = out.join(format!("{name}.key"));
    if !key.exists() {
        let mut seed = [0; 32];
        getrandom::fill(&mut seed).map_err(|e| e.to_string())?;
        fs::write(&key, hex::encode(&seed))?;
    }
    let address = address.or(link.as_ref().map(Link::hub));
    let hub = Hub::new(address.unwrap_or("http://127.0.0.1:7780"), device_key(&key)?)?;
    let me = match invite {
        Some(invite) => hub.register(name, invite)?,
        None => hub.account()?,
    };

    let instance = match link {
        Some(link) => hub.enter(&link)?,
        None => match hub.instances()?.into_iter().next() {
            Some(first) => first,
            None => hub.open_instance(Kind::InviteOnly)?,
        },
    };
    println!("instance of {} on {}", instance.owner.name, instance.node);
    if instance.owner == me {
        let link = hub.link(instance.id, 10, Duration::from_secs(24 * 60 * 60))?;
        println!("link for ten others, for a day: {link}");
    }
    let ticket = hub.ticket(instance.id)?;
    // As the hub writes it, which is what the client reads.
    let json = json!({
        "token": hex::encode(&ticket.token.0),
        "address": ticket.address,
        "certificate": hex::encode(&ticket.certificate),
    });
    let path = out.join(format!("{name}.ticket"));
    fs::write(&path, json.to_string())?;
    println!("within a minute: civbb-client view ... --ticket {}", path.display());
    Ok(())
}
