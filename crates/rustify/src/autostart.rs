//! The per-user Run command is the only persisted startup preference.
use std::{io, path::Path};
use windows_registry::CURRENT_USER;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "Koldify";
const NORMAL: &str = "--autostart";
const MINIMIZED: &str = "--autostart-minimized";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Off,
    Normal,
    Minimized,
}

impl Mode {
    pub fn from_arg(arg: Option<&str>) -> Self {
        match arg {
            Some(NORMAL) => Self::Normal,
            Some(MINIMIZED) => Self::Minimized,
            _ => Self::Off,
        }
    }

    pub fn current() -> io::Result<Self> {
        read(RUN, &std::env::current_exe()?)
    }

    pub fn apply(self) -> io::Result<()> {
        write(RUN, &std::env::current_exe()?, self)
    }
}

fn parse(value: &str) -> Option<(&str, &str)> {
    value.strip_prefix('"')?.split_once("\" ")
}

fn command(path: &Path, mode: Mode) -> io::Result<Option<String>> {
    let arg = match mode {
        Mode::Off => return Ok(None),
        Mode::Normal => NORMAL,
        Mode::Minimized => MINIMIZED,
    };
    let path = path.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    let command = format!("\"{path}\" {arg}");
    if command.encode_utf16().count() > 260 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(Some(command))
}

fn read(key: &str, exe: &Path) -> io::Result<Mode> {
    let value = match CURRENT_USER.open(key).and_then(|k| k.get_string(NAME)) {
        Ok(value) => value,
        Err(error) => {
            let error = io::Error::from(error);
            return if error.kind() == io::ErrorKind::NotFound {
                Ok(Mode::Off)
            } else {
                Err(error)
            };
        }
    };
    let Some((path, arg)) = parse(&value) else {
        return Ok(Mode::Off);
    };
    if crate::setup::same_target(Path::new(path), exe) {
        Ok(Mode::from_arg(Some(arg)))
    } else {
        Ok(Mode::Off)
    }
}

fn write(key: &str, exe: &Path, mode: Mode) -> io::Result<()> {
    if let Some(command) = command(exe, mode)? {
        CURRENT_USER.create(key)?.set_string(NAME, command)?;
        return Ok(());
    }
    // An installed copy and a portable copy may coexist.
    if read(key, exe)? != Mode::Off {
        CURRENT_USER
            .options()
            .write()
            .open(key)?
            .remove_value(NAME)?;
    }
    Ok(())
}

pub fn clear_for(exe: &Path) -> io::Result<()> {
    write(RUN, exe, Mode::Off)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_and_update_launches_are_not_autostart() {
        for arg in [
            None,
            Some("--replace-instance"),
            Some("--install"),
            Some("--uninstall"),
        ] {
            assert_eq!(Mode::from_arg(arg), Mode::Off);
        }
    }

    #[test]
    fn parses_and_formats_the_run_command() {
        let value = r#""D:\Музыка и видео\Rustify portable.exe" --autostart-minimized"#;
        let (path, arg) = parse(value).unwrap();
        assert_eq!(
            Path::new(path),
            Path::new(r"D:\Музыка и видео\Koldify portable.exe")
        );
        assert_eq!(Mode::from_arg(Some(arg)), Mode::Minimized);
        assert_eq!(parse(r"C:\Koldify.exe --autostart"), None);
        assert_eq!(parse(r#""C:\Rustify.exe""#), None);
        assert_eq!(
            command(Path::new(r"C:\Koldify.exe"), Mode::Off).unwrap(),
            None
        );
        assert_eq!(
            command(Path::new(r"C:\Koldify\Koldify.exe"), Mode::Normal)
                .unwrap()
                .as_deref(),
            Some(r#""C:\Rustify\Rustify.exe" --autostart"#)
        );
        let long = format!(r"C:\{}\Koldify.exe", "a".repeat(260));
        assert!(command(Path::new(&long), Mode::Normal).is_err());
    }

    #[test]
    fn startup_round_trip() -> io::Result<()> {
        let key = format!(r"Software\KoldifyTest-{}", uuid::Uuid::new_v4());
        let installed = Path::new(r"C:\Program Files\Koldify\Koldify.exe");
        let portable = Path::new(r"D:\Музыка и видео\Koldify portable.exe");
        assert_eq!(read(&key, installed)?, Mode::Off);
        write(&key, installed, Mode::Normal)?;
        assert_eq!(read(&key, installed)?, Mode::Normal);
        write(&key, portable, Mode::Minimized)?;
        write(&key, installed, Mode::Off)?;
        assert_eq!(read(&key, installed)?, Mode::Off);
        assert_eq!(read(&key, portable)?, Mode::Minimized);
        assert_eq!(
            CURRENT_USER.open(&key)?.get_string(NAME)?,
            r#""D:\Музыка и видео\Rustify portable.exe" --autostart-minimized"#
        );
        write(&key, portable, Mode::Off)?;
        write(&key, portable, Mode::Off)?;
        assert_eq!(read(&key, portable)?, Mode::Off);
        assert!(CURRENT_USER.open(&key)?.get_string(NAME).is_err());
        CURRENT_USER.remove_tree(key)?;
        Ok(())
    }
}
