use super::disk;
use crate::state::State;
use aes_gcm::{
    Aes256Gcm, Key, KeyInit, Nonce,
    aead::{Aead, Generate},
};
use rune::{AppHandle, credentials::Credentials};
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, SyncSender};
use tempfile::NamedTempFile;
use uuid::Uuid;

const FILE: &str = "connections-v1.bin";
const SERVICE: &str = "com.jakacos.armada.connections";

struct Vault {
    directory: PathBuf,
    credentials: Credentials,
    key: Option<(Uuid, Aes256Gcm)>,
}

impl Vault {
    fn open(directory: PathBuf, credentials: Credentials) -> io::Result<(Self, String)> {
        let mut vault = Self {
            directory,
            credentials,
            key: None,
        };
        let bytes = match fs::read(vault.directory.join(FILE)) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((vault, "null".into())),
            Err(e) => return Err(e),
        };
        let (account, body) = bytes
            .split_first_chunk::<16>()
            .ok_or(io::ErrorKind::InvalidData)?;
        let account = Uuid::from_bytes(*account);
        let (nonce, ciphertext) = body
            .split_first_chunk::<12>()
            .ok_or(io::ErrorKind::InvalidData)?;
        let key = vault
            .credentials
            .read_account(SERVICE, &account.to_string())
            .map_err(io::Error::other)?
            .ok_or(io::ErrorKind::NotFound)?;
        let cipher =
            Aes256Gcm::new_from_slice(key.secret()).map_err(|_| io::ErrorKind::InvalidData)?;
        let plain = cipher
            .decrypt(&Nonce::from(*nonce), ciphertext)
            .map_err(|_| io::ErrorKind::InvalidData)?;
        let document = String::from_utf8(plain).map_err(|_| io::ErrorKind::InvalidData)?;
        vault.key = Some((account, cipher));
        Ok((vault, document))
    }

    fn save(&mut self, document: &str) -> io::Result<()> {
        disk::ensure_directory(&self.directory)?;
        let mut temp = NamedTempFile::new_in(&self.directory)?;
        // Keychains cap secret size. Keep one random key there per profile, independent of host count.
        if self.key.is_none() {
            let id = Uuid::new_v4();
            let key = Key::<Aes256Gcm>::generate();
            self.credentials
                .write_account(SERVICE, &id.to_string(), &key)
                .map_err(io::Error::other)?;
            self.key = Some((id, Aes256Gcm::new(&key)));
        }
        let (account, cipher) = self.key.as_ref().expect("key installed");
        let nonce = Nonce::generate();
        let bytes = cipher
            .encrypt(&nonce, document.as_bytes())
            .map_err(|_| io::ErrorKind::InvalidData)?;
        temp.write_all(account.as_bytes())?;
        temp.write_all(&nonce)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        temp.persist(self.directory.join(FILE))?;
        Ok(())
    }
}

pub(crate) fn run(
    app: AppHandle<State>,
    load: SyncSender<Option<String>>,
    snapshots: Receiver<String>,
) {
    let warn = || app.update(|s, _| s.connections.temporary = true);
    let credentials = Credentials::system();
    if !credentials.is_persistent() {
        warn();
        let _ = load.send(None);
        return;
    }
    let Ok((mut vault, initial)) = disk::directory().and_then(|p| Vault::open(p, credentials))
    else {
        warn();
        let _ = load.send(None);
        return;
    };
    if load.send(Some(initial)).is_err() {
        return;
    }
    for document in snapshots {
        if vault.save(&document).is_err() {
            warn();
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogs_survive_restart_without_plaintext_or_replacing_an_unreadable_profile() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join(FILE);
        let store = Credentials::memory();
        let open = |store| Vault::open(root.path().into(), store);
        let (mut vault, initial) = open(store.clone()).unwrap();
        assert_eq!(initial, "null");
        assert!(!path.exists());
        let document = format!(r#"{{"token":"{}"}}"#, "sensitive".repeat(900));
        vault.save(&document).unwrap();
        let first = fs::read(&path).unwrap();
        assert!(!first.windows(9).any(|w| w == b"sensitive"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
        }
        assert!(open(Credentials::memory()).is_err());
        assert_eq!(fs::read(&path).unwrap(), first);
        let (mut restored, actual) = open(store.clone()).unwrap();
        assert_eq!(actual, document);
        restored.save(&document).unwrap();
        let mut damaged = fs::read(&path).unwrap();
        assert_eq!(&damaged[..16], &first[..16]);
        assert_ne!(&damaged[16..], &first[16..]);
        *damaged.last_mut().unwrap() ^= 1;
        fs::write(&path, &damaged).unwrap();
        assert!(open(store.clone()).is_err());
        assert_eq!(fs::read(&path).unwrap(), damaged);
        fs::write(&path, [0; 17]).unwrap();
        assert!(open(store).is_err());
    }
}
