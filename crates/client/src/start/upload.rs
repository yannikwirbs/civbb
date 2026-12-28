//! Putting a package file at the hub from the start screen (ADR 0273): dropped onto the window or named by its path, read and
//! sent on a thread of its own, beside what else is asked, one at a time.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;

use civbb_format::{FORMAT_VERSION, Package as File};
use civbb_hub_client::{Hub, PACKAGE, Package};

use super::work::{Answer, Job};
use super::{Field, Order, Page, Start, sentence, tidy};

impl Start {
    /// Sends the package in `path` to the hub and shows the page of the avatars, unless the player is on the way into an
    /// instance. The one way in, for a dropped file and the page's button.
    pub fn upload(&mut self, path: PathBuf) {
        if self.account.is_none() {
            self.note = "Sign in to a hub first, then give it the file again.".into();
            return;
        }
        if !self.going {
            if self.inside.is_some() {
                self.open(true);
            }
            if self.page != Page::Avatars {
                self.avatars.first = 0;
                self.turn(Page::Avatars);
                if !self.busy() && !self.avatars.listed {
                    self.ask(Job::Avatars);
                }
            }
        }
        let name = name(&path);
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("civpkg")) {
            self.note = format!(
                "{name} is no .civpkg file. The export window in Unity (Tools > CIVBB > Export avatar) makes one."
            );
        } else if let Some(sending) = &self.avatars.sending {
            self.note = format!("{sending} is still on its way. Give the next one once it is there.");
        } else {
            self.note.clear();
            (self.avatars.sending, self.focus) = (Some(name), None);
            // Not through `ask`: nothing waits for it.
            self.orders.push_back(Order::Ask(Job::Upload(path)));
        }
    }

    /// Sends the file whose path was typed or pasted.
    pub(super) fn upload_typed(&mut self) {
        if self.page != Page::Avatars || self.avatars.removing || self.avatars.sending.is_some() {
            return;
        }
        match pasted(self.line(Field::Package)) {
            Some(path) => self.upload(path),
            None => self.note = "Which file? Paste its path, or drop it onto the window.".into(),
        }
    }

    /// Takes what came of an upload, on whatever page the player is.
    pub(super) fn upload_answer(&mut self, done: Result<Package, String>) {
        let name = self.avatars.sending.take().unwrap_or_else(|| "The file".into());
        match done {
            Ok(package) => {
                self.lines[Field::Package as usize].set("");
                let known = self.avatars_add(package).unwrap_or(name);
                self.note = format!("{known} is at the hub. Choose it to wear it.");
            }
            Err(why) => self.note = sentence(&why),
        }
        if self.page == Page::Avatars && !self.avatars.removing {
            self.focus = Some(Field::Package);
        }
    }
}

/// The path in what was typed: Explorer's "Copy as path" puts quotes around it.
fn pasted(text: &str) -> Option<PathBuf> {
    let path = text.trim().trim_matches('"').trim();
    (!path.is_empty()).then(|| path.into())
}

/// The file's name, without where it is.
fn name(path: &Path) -> String {
    let name = path.file_name().map(|n| tidy(&n.to_string_lossy()));
    name.filter(|n| !n.is_empty()).unwrap_or_else(|| "The file".into())
}

/// The bytes of the package in `path`, if the hub may want them: whatever else is wrong with them, it says.
fn read(path: &Path) -> Result<Vec<u8>, String> {
    let name = name(path);
    let unread = |e| format!("{name} can't be read: {e}");
    let about = std::fs::metadata(path).map_err(unread)?;
    if !about.is_file() {
        return Err(format!("{name} is not a file"));
    }
    if about.len() > PACKAGE {
        let most = PACKAGE >> 20;
        return Err(format!("{name} is larger than {most} MB, the most a package can be"));
    }
    let bytes = std::fs::read(path).map_err(unread)?;
    match File::peek_version(&bytes) {
        Err(_) => Err(format!("{name} is no avatar package")),
        Ok(v) if v < FORMAT_VERSION => Err(format!(
            "{name} was built for an older version of CIVBB: build it again"
        )),
        Ok(v) if v > FORMAT_VERSION => Err(format!("{name} is for a newer version of CIVBB than this one")),
        Ok(_) => Ok(bytes),
    }
}

/// Reads and sends the file on a thread of its own; [`Answer::Uploaded`] says what came of it.
pub(super) fn send(hub: Option<Arc<Hub>>, path: PathBuf, answered: Sender<Answer>) {
    let back = answered.clone();
    let work = move || {
        let done = hub.ok_or_else(|| "which hub?".to_owned()).and_then(|hub| {
            let bytes = read(&path)?;
            let refused = |e| format!("{} was not uploaded: {e}", name(&path));
            hub.upload(&bytes).map_err(refused)
        });
        // Nobody is left to tell once the screen is gone.
        let _ = back.send(Answer::Uploaded(Box::new(done)));
    };
    if let Err(e) = std::thread::Builder::new().name("civbb-upload".into()).spawn(work) {
        let _ = answered.send(Answer::Uploaded(Box::new(Err(e.to_string()))));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use civbb_format::package::{ContentKind, Header, Platform};
    use civbb_format::{BlobId, SigningKey};

    use super::*;

    /// A package without blobs, which says it is of `format_version`.
    fn package(format_version: u32) -> Vec<u8> {
        let header = Header {
            format_version,
            compiler: "test".into(),
            kind: ContentKind::Avatar,
            platform: Platform::Desktop,
            root: BlobId([0; 32]),
            cost: None,
        };
        File {
            header,
            blobs: BTreeMap::new(),
        }
        .encode_signed(&SigningKey::from_bytes(&[7; 32]))
    }

    #[test]
    fn a_pasted_path_loses_its_quotes_and_spaces() {
        let path = Some(PathBuf::from(r"C:\My avatars\fox.civpkg"));
        assert_eq!(pasted(r#"  "C:\My avatars\fox.civpkg" "#), path);
        assert_eq!(pasted(r"C:\My avatars\fox.civpkg"), path);
        assert_eq!(pasted(r#" "" "#), None);
    }

    #[test]
    fn only_a_package_of_this_version_is_sent() {
        let folder = std::env::temp_dir().join(format!("civbb-upload-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("folder.civpkg")).expect("a folder");
        let file = |name: &str, bytes: &[u8]| {
            let path = folder.join(name);
            std::fs::write(&path, bytes).expect("written");
            path
        };
        let good = package(FORMAT_VERSION);
        assert_eq!(read(&file("good.civpkg", &good)), Ok(good));
        let large = folder.join("large.civpkg");
        let made = std::fs::File::create(&large).expect("made");
        made.set_len(PACKAGE + 1).expect("sized");
        drop(made);
        for (path, why) in [
            (folder.join("gone.civpkg"), "gone.civpkg can't be read: "),
            (folder.join("folder.civpkg"), "folder.civpkg is not a file"),
            (large, "large.civpkg is larger than 256 MB"),
            (file("text.civpkg", b"hello"), "text.civpkg is no avatar package"),
            (
                file("old.civpkg", &package(FORMAT_VERSION - 1)),
                "old.civpkg was built for an older version",
            ),
            (
                file("new.civpkg", &package(FORMAT_VERSION + 1)),
                "new.civpkg is for a newer version",
            ),
        ] {
            let refused = read(&path).expect_err(why);
            assert!(refused.starts_with(why), "{refused}");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}
