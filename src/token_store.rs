use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

fn base_dir() -> io::Result<PathBuf> {
    dirs::data_dir()
        .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "No se encontró el directorio de datos"))
}

fn current(base: &Path) -> PathBuf {
    base.join("meribot").join("token.txt")
}
fn previous(base: &Path) -> PathBuf {
    base.join("moltbot").join("token.txt")
}

pub fn token_path() -> io::Result<PathBuf> {
    Ok(current(&base_dir()?))
}

fn check_dir(dir: &Path) -> io::Result<()> {
    match fs::symlink_metadata(dir) {
        Ok(meta) if !meta.is_dir() || meta.is_symlink() => Err(io::Error::new(
            ErrorKind::InvalidInput,
            "Directorio de token inválido",
        )),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

// None means absent. A present empty file is an explicit logout.
fn read(path: &Path) -> io::Result<Option<String>> {
    check_dir(path.parent().unwrap())?;
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
        Ok(meta) if !meta.is_file() || meta.is_symlink() => {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Archivo de token inválido",
            ));
        }
        Ok(_) => {}
    }
    Ok(Some(fs::read_to_string(path)?.trim().to_owned()))
}

static NEXT: AtomicU64 = AtomicU64::new(0);

fn publish(base: &Path, value: &str, replace: bool) -> io::Result<()> {
    let dest = current(base);
    let dir = dest.parent().unwrap();
    check_dir(dir)?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(
        ".session-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    let written = file
        .write_all(value.trim().as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);
    let result = written.and_then(|_| {
        if replace {
            fs::rename(&tmp, &dest)
        } else {
            // Publish a complete independent copy without replacing a concurrent login.
            fs::hard_link(&tmp, &dest)
        }
    });
    if !replace || result.is_err() {
        fs::remove_file(tmp)?;
    }
    result
}

fn load(base: &Path) -> io::Result<Option<String>> {
    let dest = current(base);
    if let Some(value) = read(&dest)? {
        return Ok(Some(value).filter(|s| !s.is_empty()));
    }
    let Some(old) = read(&previous(base))?.filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if publish(base, &old, false).is_err() {
        // Another writer wins. On read-only or incompatible storage keep legacy access.
        if let Some(value) = read(&dest)? {
            return Ok(Some(value).filter(|s| !s.is_empty()));
        }
    }
    Ok(Some(old))
}

pub fn save_token(token: &str) -> io::Result<()> {
    publish(&base_dir()?, token, true)
}
pub fn load_token() -> io::Result<Option<String>> {
    load(&base_dir()?)
}
pub fn delete_token() -> io::Result<()> {
    // Do not resurrect the preserved legacy credential on the next invocation.
    publish(&base_dir()?, "", true)
}
pub fn clear_token() -> io::Result<()> {
    delete_token()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn isolated(test: impl FnOnce(&Path)) {
        let root = std::env::temp_dir().join(format!(
            "meri-store-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(previous(&root).parent().unwrap()).unwrap();
        test(&root);
        fs::remove_dir_all(root).unwrap();
    }
    fn seed(base: &Path) -> String {
        let value = format!("fixture-{}", std::process::id());
        fs::write(previous(base), format!(" {value}\n")).unwrap();
        value
    }

    #[test]
    fn missing_and_blank_do_not_migrate() {
        isolated(|base| {
            assert_eq!(load(base).unwrap(), None);
            fs::write(previous(base), "  ").unwrap();
            assert_eq!(load(base).unwrap(), None);
            assert!(!current(base).exists());
        })
    }
    #[test]
    fn migrates_once_and_keeps_source_independent() {
        isolated(|base| {
            let value = seed(base);
            assert_eq!(load(base).unwrap(), Some(value.clone()));
            assert_eq!(fs::read_to_string(current(base)).unwrap(), value);
            assert_eq!(
                fs::read_to_string(previous(base)).unwrap(),
                format!(" {value}\n")
            );
            fs::write(previous(base), "").unwrap();
            assert_eq!(load(base).unwrap(), Some(value));
        })
    }
    #[test]
    fn current_wins_even_during_concurrent_migration() {
        isolated(|base| {
            let old = seed(base);
            let new = format!("{old}-new");
            publish(base, &new, true).unwrap();
            assert!(publish(base, &old, false).is_err());
            assert_eq!(load(base).unwrap(), Some(new));
        })
    }
    #[test]
    fn logout_blocks_reimport_and_allows_login() {
        isolated(|base| {
            let old = seed(base);
            load(base).unwrap();
            publish(base, "", true).unwrap();
            assert_eq!(load(base).unwrap(), None);
            assert_eq!(read(&previous(base)).unwrap(), Some(old.clone()));
            let new = format!("{old}-new");
            publish(base, &new, true).unwrap();
            assert_eq!(load(base).unwrap(), Some(new));
        })
    }
    #[test]
    fn broken_current_never_silently_selects_legacy() {
        isolated(|base| {
            seed(base);
            fs::create_dir_all(current(base)).unwrap();
            assert!(load(base).is_err());
        })
    }
}
