//! One verified file at a time, under the destination package lock.
//! Legacy trees are read-only and never used as executable search paths.
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};

pub fn import(source: &Path, target: &Path, name: &str, size: u64, hash: &str) -> io::Result<()> {
    let from = source.join(name);
    let to = target.join(name);
    if !from
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() == size)
    {
        return Ok(());
    }
    let valid =
        |path: &Path| -> io::Result<bool> {
            let mut input = fs::File::open(path)?;
            if input.metadata()?.len() != size {
                return Ok(false);
            }
            let mut digest = Sha256::new();
            Ok(io::copy(&mut input, &mut digest)? == size
                && format!("{:x}", digest.finalize()) == hash)
        };
    if valid(&to).unwrap_or(false) {
        return Ok(());
    }
    let tmp = target.join(format!(".{name}.import"));
    if tmp.exists() {
        fs::remove_file(&tmp)?;
    }
    let result = (|| {
        let mut file = fs::File::create_new(&tmp)?;
        io::copy(&mut fs::File::open(from)?, &mut file)?;
        file.sync_all()?;
        drop(file);
        if !valid(&tmp)? {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        fs::rename(&tmp, to)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[test]
fn import_recovers_without_overwriting_valid_models() {
    let dir = std::env::temp_dir().join(format!("translator-import-{}", std::process::id()));
    let old = dir.join("old");
    let new = dir.join("shared");
    fs::create_dir_all(&old).unwrap();
    fs::create_dir_all(&new).unwrap();
    let hash = format!("{:x}", Sha256::digest(b"good"));
    let run = || import(&old, &new, "model", 4, &hash);
    fs::write(old.join("model"), b"fake").unwrap();
    assert!(run().is_err());
    assert!(!new.join("model").exists());
    fs::write(new.join(".model.import"), b"interrupted").unwrap();
    fs::write(new.join("model"), b"bad").unwrap();
    fs::write(old.join("model"), b"good").unwrap();
    run().unwrap();
    assert_eq!(fs::read(old.join("model")).unwrap(), b"good");
    fs::write(old.join("model"), b"fake").unwrap();
    run().unwrap();
    assert_eq!(fs::read(new.join("model")).unwrap(), b"good");
    assert!(!new.join(".model.import").exists());
    for name in [old.join("model"), new.join("model")] {
        fs::remove_file(name).unwrap();
    }
    for path in [old, new, dir] {
        fs::remove_dir(path).unwrap();
    }
}
