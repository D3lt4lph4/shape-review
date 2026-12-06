//! The secrets the program keeps: a value held in memory that is never printed ([`Secret`]), the
//! key that seals the platform tokens in the database ([`Key`], the file `<home>/secret.key`), and
//! sealing and opening a value with it ([`seal`], [`open`]).
//!
//! The cipher is XChaCha20-Poly1305 from the `chacha20poly1305` library, used through its
//! documented API. A sealed value is one format byte ([`FORMAT`]), a fresh random 24-byte nonce,
//! then the ciphertext and its 16-byte tag. The associated data is the format byte followed by
//! what the value is bound to (a platform's name): the binding is not stored, a sealed value
//! opens only with the same one, and a changed format byte does not open either. A value of
//! another format is refused before anything is tried, so that a later change of cipher or key
//! scheme can be told apart.
//!
//! The key file is created the first time it is needed and never replaced: a new key would leave
//! every stored token unreadable. No `Debug` output and no error of this module shows a key or a
//! value.

use anyhow::{anyhow, bail, Result};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

/// The name of the key file inside the home folder.
pub const KEY_FILE: &str = "secret.key";

/// The length of a key, in bytes.
pub const KEY_LEN: usize = 32;

/// The format of the values [`seal`] returns, stored as their first byte: XChaCha20-Poly1305
/// with the key of the home folder.
pub const FORMAT: u8 = 1;

/// The refusal of a sealed value whose format byte is not [`FORMAT`].
pub const NEWER_FORMAT: &str =
    "the value was sealed with a newer format than this program knows: update the program";

/// The length of the nonce stored after the format byte of a sealed value, in bytes.
pub const NONCE_LEN: usize = 24;

/// The length of the tag at the end of a sealed value, in bytes.
pub const TAG_LEN: usize = 16;

/// A secret value: shown as `<hidden>` when printed for debugging, and never serialized.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    /// Holds `value` as a secret.
    pub fn new(value: String) -> Secret {
        Secret(value)
    }

    /// The value, for the one place that sends it on.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<hidden>")
    }
}

/// The key that seals the tokens: [`KEY_LEN`] random bytes. Printed as `Key(<hidden>)`.
pub struct Key([u8; KEY_LEN]);

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(<hidden>)")
    }
}

impl Key {
    /// A new key of random bytes, kept nowhere.
    pub fn generate() -> Result<Key> {
        let mut bytes = [0u8; KEY_LEN];
        getrandom::getrandom(&mut bytes)
            .map_err(|e| anyhow!("could not get random bytes for a key: {e}"))?;
        Ok(Key(bytes))
    }

    /// The key of the home folder, from `<home>/secret.key`; created there when there is none.
    /// Two programs creating it at once end with one key: the file is written whole under
    /// another name, then linked to its own name only if that name is still free, and the
    /// program that loses reads the winner's. On Unix only its owner may read it. A file that
    /// cannot be read or does not hold exactly [`KEY_LEN`] bytes is an error, never replaced.
    pub fn load_or_create(home: &Path) -> Result<Key> {
        let path = home.join(KEY_FILE);
        if let Some(key) = Key::read_file(&path)? {
            return Ok(key);
        }
        std::fs::create_dir_all(home)
            .map_err(|e| anyhow!("could not create the folder {}: {e}", home.display()))?;
        let key = Key::generate()?;
        let temporary = temporary_name(&path)?;
        let linked = write_new(&temporary, &key.0).and_then(|()| {
            std::fs::hard_link(&temporary, &path).or_else(|e| match e.kind() {
                // Another program created it meanwhile: its key is the one.
                ErrorKind::AlreadyExists => Ok(()),
                _ => Err(e),
            })
        });
        let _ = std::fs::remove_file(&temporary);
        linked.map_err(|e| anyhow!("could not create the key file {}: {e}", path.display()))?;
        Key::read_file(&path)?
            .ok_or_else(|| anyhow!("the key file {} vanished as it was created", path.display()))
    }

    /// The key of the home folder, from `<home>/secret.key`; `None` when there is no such file,
    /// which is not created. The same errors as [`Key::load_or_create`].
    pub fn load(home: &Path) -> Result<Option<Key>> {
        Key::read_file(&home.join(KEY_FILE))
    }

    /// The key in the file at `path`; `None` when there is no such file.
    fn read_file(path: &Path) -> Result<Option<Key>> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => bail!("could not read the key file {}: {e}", path.display()),
        };
        let Ok(key) = <[u8; KEY_LEN]>::try_from(bytes.as_slice()) else {
            bail!(
                "the key file {} holds {} bytes, not {KEY_LEN}: put the right file back (a new key would leave every stored token unreadable)",
                path.display(),
                bytes.len()
            );
        };
        Ok(Some(Key(key)))
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new(&self.0.into())
    }
}

/// A name beside `path` for the key while it is written, unique to this call.
fn temporary_name(path: &Path) -> Result<PathBuf> {
    let mut random = [0u8; 8];
    getrandom::getrandom(&mut random)
        .map_err(|e| anyhow!("could not get random bytes for a file name: {e}"))?;
    let suffix: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{}.{suffix}.tmp", std::process::id()));
    Ok(PathBuf::from(name))
}

/// Writes `bytes` to a new file at `path`, readable only by its owner on Unix, and waits until
/// they are on the disk.
fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// The associated data of a sealed value: the format byte, then `bound_to`. The format byte has
/// a fixed length and comes first, so no other pair of format and binding gives the same bytes.
fn associated(format: u8, bound_to: &[u8]) -> Vec<u8> {
    let mut data = Vec::with_capacity(1 + bound_to.len());
    data.push(format);
    data.extend_from_slice(bound_to);
    data
}

/// Seals `plaintext` with `key`, bound to `bound_to`: the format byte [`FORMAT`], a fresh random
/// nonce, then the ciphertext and its tag.
pub fn seal(key: &Key, plaintext: &[u8], bound_to: &[u8]) -> Result<Vec<u8>> {
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::getrandom(&mut nonce)
        .map_err(|e| anyhow!("could not get random bytes for a nonce: {e}"))?;
    let aad = associated(FORMAT, bound_to);
    let payload = Payload {
        msg: plaintext,
        aad: &aad,
    };
    let sealed = key
        .cipher()
        .encrypt(&XNonce::from(nonce), payload)
        .map_err(|_| anyhow!("the value could not be sealed"))?;
    let mut stored = Vec::with_capacity(1 + NONCE_LEN + sealed.len());
    stored.push(FORMAT);
    stored.extend_from_slice(&nonce);
    stored.extend_from_slice(&sealed);
    Ok(stored)
}

/// Opens what [`seal`] returned, with the same key and bound to the same value. A value of
/// another format is refused with [`NEWER_FORMAT`]; otherwise the error says only that it cannot
/// be opened (another key, another binding, a changed byte).
pub fn open(key: &Key, stored: &[u8], bound_to: &[u8]) -> Result<Vec<u8>> {
    let Some((&format, rest)) = stored.split_first() else {
        bail!("the sealed value is empty");
    };
    if format != FORMAT {
        bail!(NEWER_FORMAT);
    }
    if rest.len() < NONCE_LEN + TAG_LEN {
        bail!("the sealed value is too short");
    }
    let (nonce, sealed) = rest.split_at(NONCE_LEN);
    let nonce = <[u8; NONCE_LEN]>::try_from(nonce).map_err(|_| anyhow!("no nonce"))?;
    let aad = associated(format, bound_to);
    let payload = Payload {
        msg: sealed,
        aad: &aad,
    };
    key.cipher()
        .decrypt(&XNonce::from(nonce), payload)
        .map_err(|_| anyhow!("the sealed value cannot be opened with this key"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    /// A temporary folder under `target/tmp`, deleted when dropped.
    struct Dir(PathBuf);

    impl Dir {
        fn new(label: &str) -> Dir {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("target")
                .join("tmp")
                .join(format!("secrets-{label}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Dir(path)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn fingerprint(key: &Key) -> String {
        Sha256::digest(key.0)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    #[test]
    fn a_sealed_value_opens_only_as_it_was_sealed() {
        let key = Key::generate().unwrap();
        let value = b"made-up-marker-value";
        let sealed = seal(&key, value, b"hub").unwrap();
        assert_eq!(sealed.len(), 1 + NONCE_LEN + value.len() + TAG_LEN);
        assert_eq!(sealed[0], FORMAT);
        assert!(!sealed.windows(value.len()).any(|w| w == value));
        assert_eq!(open(&key, &sealed, b"hub").unwrap(), value);
        // A fresh nonce each time.
        let again = seal(&key, value, b"hub").unwrap();
        assert_ne!(again, sealed);
        assert_ne!(again[1..1 + NONCE_LEN], sealed[1..1 + NONCE_LEN]);
        // Any changed byte, another key or another binding: refused.
        for at in [1, 1 + NONCE_LEN, sealed.len() - 1] {
            let mut changed = sealed.clone();
            changed[at] ^= 1;
            assert!(open(&key, &changed, b"hub").is_err(), "byte {at}");
        }
        assert!(open(&Key::generate().unwrap(), &sealed, b"hub").is_err());
        let refused = open(&key, &sealed, b"lab").unwrap_err().to_string();
        assert_eq!(refused, "the sealed value cannot be opened with this key");
        assert!(open(&key, &sealed[..NONCE_LEN + TAG_LEN], b"hub").is_err());
        assert!(open(&key, &[], b"hub").is_err());
    }

    #[test]
    fn a_value_of_another_format_is_refused_as_newer() {
        let key = Key::generate().unwrap();
        let sealed = seal(&key, b"made-up-marker-value", b"hub").unwrap();
        for format in [0u8, 2, 255] {
            let mut other = sealed.clone();
            other[0] = format;
            let refused = open(&key, &other, b"hub").unwrap_err().to_string();
            assert_eq!(refused, NEWER_FORMAT, "format {format}");
            assert!(refused.contains("sealed with a newer format"));
        }
    }

    #[test]
    fn the_format_byte_is_authenticated_with_the_binding() {
        let key = Key::generate().unwrap();
        let value = b"made-up-marker-value";
        // Sealed by hand as format 1 bound to "hub", but with only the binding as associated
        // data: it must not open, as the format byte is part of what is authenticated.
        let nonce = [7u8; NONCE_LEN];
        let payload = Payload {
            msg: &value[..],
            aad: b"hub",
        };
        let body = key.cipher().encrypt(&XNonce::from(nonce), payload).unwrap();
        let mut stored = vec![FORMAT];
        stored.extend_from_slice(&nonce);
        stored.extend_from_slice(&body);
        assert!(open(&key, &stored, b"hub").is_err());
        // With the format byte in front of the binding, as `seal` does, it opens.
        let aad = associated(FORMAT, b"hub");
        let payload = Payload {
            msg: &value[..],
            aad: &aad,
        };
        let body = key.cipher().encrypt(&XNonce::from(nonce), payload).unwrap();
        stored.truncate(1 + NONCE_LEN);
        stored.extend_from_slice(&body);
        assert_eq!(open(&key, &stored, b"hub").unwrap(), value);
    }

    #[test]
    fn nothing_secret_is_printed() {
        let key = Key::generate().unwrap();
        let printed = format!("{key:?}");
        assert_eq!(printed, "Key(<hidden>)");
        let secret = Secret::new("made-up-marker-value".into());
        assert_eq!(format!("{secret:?}"), "<hidden>");
        assert_eq!(secret.expose(), "made-up-marker-value");
    }

    #[test]
    fn the_key_file_is_created_once_then_read() {
        let dir = Dir::new("once");
        let home = dir.0.join("home");
        let first = Key::load_or_create(&home).unwrap();
        let file = home.join(KEY_FILE);
        assert_eq!(std::fs::read(&file).unwrap(), first.0);
        let second = Key::load_or_create(&home).unwrap();
        assert_eq!(first.0, second.0);
        // Nothing is left beside it.
        let names: Vec<String> = std::fs::read_dir(&home)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, [KEY_FILE]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn a_key_file_of_the_wrong_length_is_refused_and_kept() {
        let dir = Dir::new("length");
        let file = dir.0.join(KEY_FILE);
        for bytes in [Vec::new(), vec![7u8; KEY_LEN - 1], vec![7u8; KEY_LEN + 1]] {
            std::fs::write(&file, &bytes).unwrap();
            let refused = Key::load_or_create(&dir.0).unwrap_err().to_string();
            assert!(
                refused.contains(&format!("holds {} bytes, not 32", bytes.len())),
                "{refused}"
            );
            assert!(!refused.contains("\n"));
            assert_eq!(std::fs::read(&file).unwrap(), bytes, "never replaced");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_key_file_that_cannot_be_read_is_refused() {
        let dir = Dir::new("unreadable");
        // A folder in its place cannot be read as a file, even by root.
        std::fs::create_dir_all(dir.0.join(KEY_FILE)).unwrap();
        let refused = Key::load_or_create(&dir.0).unwrap_err().to_string();
        assert!(refused.contains("could not read the key file"), "{refused}");
    }

    #[test]
    fn threads_creating_the_key_together_end_with_one() {
        let dir = Dir::new("threads");
        let home = dir.0.join("home");
        let start = std::sync::Barrier::new(8);
        let keys: Vec<String> = std::thread::scope(|s| {
            let racers: Vec<_> = (0..8)
                .map(|_| {
                    s.spawn(|| {
                        start.wait();
                        fingerprint(&Key::load_or_create(&home).unwrap())
                    })
                })
                .collect();
            racers.into_iter().map(|r| r.join().unwrap()).collect()
        });
        assert!(keys.iter().all(|k| *k == keys[0]), "{keys:?}");
        assert_eq!(fingerprint(&Key::load(&home).unwrap().unwrap()), keys[0]);
        assert_eq!(std::fs::read_dir(&home).unwrap().count(), 1);
    }

    /// The variable that makes [`child_creates_the_key`] act: the home folder to use.
    const CHILD_HOME: &str = "SHAPE_SECRETS_TEST_CHILD_HOME";

    /// Run by [`processes_creating_the_key_together_end_with_one`] in other processes: creates
    /// or reads the key of the home folder and prints its fingerprint. Does nothing otherwise.
    #[test]
    fn child_creates_the_key() {
        let Some(home) = std::env::var_os(CHILD_HOME) else {
            return;
        };
        let key = Key::load_or_create(Path::new(&home)).unwrap();
        println!("fingerprint={}", fingerprint(&key));
    }

    #[test]
    fn processes_creating_the_key_together_end_with_one() {
        let dir = Dir::new("processes");
        let home = dir.0.join("home");
        let exe = std::env::current_exe().unwrap();
        let children: Vec<_> = (0..6)
            .map(|_| {
                std::process::Command::new(&exe)
                    .args([
                        "--exact",
                        "hosting::secrets::tests::child_creates_the_key",
                        "--nocapture",
                        "--test-threads",
                        "1",
                    ])
                    .env(CHILD_HOME, &home)
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped())
                    .spawn()
                    .unwrap()
            })
            .collect();
        let prints: Vec<String> = children
            .into_iter()
            .map(|c| {
                let out = c.wait_with_output().unwrap();
                assert!(out.status.success(), "{out:?}");
                let text = String::from_utf8_lossy(&out.stdout).into_owned();
                text.lines()
                    .find_map(|l| l.split_once("fingerprint=").map(|(_, f)| f.trim()))
                    .unwrap_or_else(|| panic!("no fingerprint in {text}"))
                    .to_string()
            })
            .collect();
        assert!(prints.iter().all(|p| *p == prints[0]), "{prints:?}");
        assert_eq!(fingerprint(&Key::load(&home).unwrap().unwrap()), prints[0]);
        assert_eq!(std::fs::read_dir(&home).unwrap().count(), 1);
    }
}
