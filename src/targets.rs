//! The send targets file: the servers and mounts `send` may connect to.
//!
//! A person keeps this list by hand. stream-tools only reads it: it never
//! creates, changes or suggests editing it automatically. `--check-only` and
//! `--on-air` refuse any target that isn't listed.
//!
//! One target per line: `host:port/mount`, then optionally whitespace and a
//! free-text label. `#` at the start of a line or after whitespace starts a
//! comment; blank lines are ignored.
//!
//! ```text
//! # staging server, test mounts only
//! radio.example.com:8000/testdj    Staging DJ input
//! [2001:db8::7]:8000/test          IPv6 test server
//! ```
//!
//! A key's host matches whatever its case; the port is always written out,
//! and the mount matches exactly, case and all. The scheme isn't part of the
//! key (send refuses http:// to port 443 and https:// to port 80 instead).
//!
//! On Unix the file, and the directory it's in, must belong to the effective
//! user or root and must not be writable by anyone else (a sticky directory
//! may be). It is opened without blocking and checked with fstat.

use std::ffi::OsString;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use url::{Host, Position, Url};

use crate::state::cap;

/// The environment variable that names the targets file.
pub const ENV_VAR: &str = "STREAM_TOOLS_TARGETS";
/// Where the file is under `$XDG_CONFIG_HOME` (or `~/.config`).
pub const CONFIG_NAME: &str = "stream-tools/send-targets";
/// The largest targets file we read.
pub const MAX_FILE_BYTES: u64 = 64 * 1024;
/// Labels longer than this (after cleaning) are cut.
pub const MAX_LABEL_CHARS: usize = 80;

/// A target's canonical key, `host:port/mount`: the host in lower case (an
/// IPv6 address in brackets), the port always explicit, the mount exactly as
/// it goes into the request line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    host: String,
    port: u16,
    mount: String,
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}{}", self.host, self.port, self.mount)
    }
}

/// A host the way the URL parser writes it: lower case, IDNA (punycode),
/// IPv4 dotted, IPv6 compressed and in brackets.
fn host_string<S: AsRef<str>>(h: &Host<S>) -> String {
    match h {
        Host::Domain(d) => d.as_ref().to_ascii_lowercase(),
        Host::Ipv4(a) => a.to_string(),
        Host::Ipv6(a) => format!("[{a}]"),
    }
}

impl Key {
    /// The key for a source URL: its host, its port (or the scheme's default)
    /// and its path, which is the mount `send` puts in the request line.
    pub fn from_url(url: &Url) -> Option<Key> {
        Some(Key {
            host: host_string(&url.host()?),
            port: url.port_or_known_default()?,
            mount: url[Position::BeforePath..Position::AfterPath].to_string(),
        })
    }

    /// Parse `host:port/mount`, as written in the targets file or given to
    /// `--confirm`. The host is canonicalised as in a URL; the port must be
    /// there; the mount is kept exactly.
    pub fn parse(s: &str) -> Result<Key, String> {
        if s.contains("://") {
            return Err("leave out the scheme: write host:port/mount".into());
        }
        if s.contains(['#', '?']) {
            // a URL's mount never holds them: "host:8000/live#old" must not list /live
            return Err("a target can't contain '#' or '?' (a comment needs a space before its '#')".into());
        }
        let (host, port, mount) = if let Some(rest) = s.strip_prefix('[') {
            let end = rest
                .find(']')
                .ok_or("an IPv6 address needs its closing bracket: [2001:db8::1]:8000/mount")?;
            let after = &rest[end + 1..];
            let after = after
                .strip_prefix(':')
                .ok_or("the port is missing: write host:port/mount (the port is always written out)")?;
            let slash = after.find('/').ok_or("the mount is missing: write host:port/mount")?;
            (&s[..end + 2], &after[..slash], &after[slash..])
        } else {
            let slash = s.find('/').ok_or("the mount is missing: write host:port/mount")?;
            let (authority, mount) = s.split_at(slash);
            let (host, port) = authority
                .rsplit_once(':')
                .ok_or("the port is missing: write host:port/mount (the port is always written out)")?;
            if host.contains(':') {
                return Err("an IPv6 address goes in brackets: [2001:db8::1]:8000/mount".into());
            }
            (host, port, mount)
        };
        if host.is_empty() || host == "[]" {
            return Err("the host is missing: write host:port/mount".into());
        }
        let host = Host::parse(host).map_err(|e| format!("invalid host: {e}"))?;
        if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
            return Err("the port must be a number from 1 to 65535".into());
        }
        let port = match port.parse::<u16>() {
            Ok(p) if p > 0 => p,
            _ => return Err("the port must be a number from 1 to 65535".into()),
        };
        if mount.len() < 2 {
            return Err("the mount is missing: write host:port/mount".into());
        }
        if mount.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err("the mount must not contain spaces or control characters".into());
        }
        Ok(Key {
            host: host_string(&host),
            port,
            mount: mount.to_string(),
        })
    }

    /// Is `s` this key written out exactly as `Display` writes it, apart
    /// from the host's case? For `--confirm`, which must spell the target
    /// the way the plan shows it: no other form of the same address (such
    /// as `2130706433` for `127.0.0.1`, or an uncompressed IPv6 address).
    pub fn spelled_by(&self, s: &str) -> bool {
        let canon = self.to_string();
        let h = self.host.len();
        s.len() == canon.len()
            && s.get(..h).is_some_and(|g| g.eq_ignore_ascii_case(&self.host))
            && s.get(h..) == canon.get(h..)
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn mount(&self) -> &str {
        &self.mount
    }
}

/// One line of the targets file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub key: Key,
    /// Cleaned and capped: it is printed, and the file is data, not code.
    pub label: Option<String>,
}

/// A line without its comment: from a `#` at the start of the line or after
/// whitespace. A `#` inside a word (`host:8000/live#old`) is not a comment,
/// so it stays, and the key parser refuses it.
fn strip_comment(line: &str) -> &str {
    let mut prev_space = true;
    for (i, c) in line.char_indices() {
        if c == '#' && prev_space {
            return &line[..i];
        }
        prev_space = c.is_whitespace();
    }
    line
}

/// Parse the file's text. Any line that isn't a valid entry makes the whole
/// file unusable: a typo in a target is for a person to fix, not to skip.
pub fn parse_list(text: &str) -> Result<Vec<Entry>, String> {
    let mut out = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        let (key, label) = match line.find(char::is_whitespace) {
            Some(p) => (&line[..p], line[p..].trim()),
            None => (line, ""),
        };
        let key = Key::parse(key).map_err(|e| format!("line {}: {e}", i + 1))?;
        let label = cap(label, MAX_LABEL_CHARS);
        let label = (!label.trim().is_empty()).then(|| label.trim().to_string());
        out.push(Entry { key, label });
    }
    Ok(out)
}

/// The targets file to read: `$STREAM_TOOLS_TARGETS`, else
/// `$XDG_CONFIG_HOME/stream-tools/send-targets`, else
/// `~/.config/stream-tools/send-targets`. `var` looks up an environment
/// variable (a parameter so tests needn't change the process environment).
pub fn path_from(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |name: &str| var(name).filter(|v| !v.is_empty());
    if let Some(p) = set(ENV_VAR) {
        return Some(PathBuf::from(p));
    }
    // the XDG spec says to ignore a relative XDG_CONFIG_HOME
    if let Some(x) = set("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()) {
        return Some(x.join(CONFIG_NAME));
    }
    set("HOME").map(|h| PathBuf::from(h).join(".config").join(CONFIG_NAME))
}

/// `path_from` with the real environment.
pub fn default_path() -> Option<PathBuf> {
    path_from(|name| std::env::var_os(name))
}

/// Why a targets file can't be used.
#[derive(Debug, PartialEq, Eq)]
pub enum LoadError {
    /// There is no such file.
    Missing,
    /// Not a regular file, or others could change it.
    Unsafe(String),
    /// Unreadable, too big, not UTF-8, or a line that isn't a target.
    Invalid(String),
}

impl LoadError {
    /// The stable code for the JSON outcome.
    pub fn code(&self) -> &'static str {
        match self {
            LoadError::Missing => "no_targets_file",
            LoadError::Unsafe(_) => "targets_file_unsafe",
            LoadError::Invalid(_) => "targets_file_invalid",
        }
    }
}

/// A path for messages: cleaned, since it comes from the environment.
pub fn show(path: &Path) -> String {
    cap(&path.display().to_string(), 300)
}

/// The effective user id. The targets file and its directory must belong to
/// it or to root.
#[cfg(unix)]
pub fn euid() -> u32 {
    // SAFETY: geteuid has no preconditions, can't fail and touches no memory.
    unsafe { libc::geteuid() }
}

/// Who, besides its owner, can write to something with this Unix mode.
#[cfg(unix)]
fn other_writers(mode: u32) -> Option<&'static str> {
    match (mode & 0o020 != 0, mode & 0o002 != 0) {
        (true, true) => Some("its group and everyone else"),
        (true, false) => Some("its group"),
        (false, true) => Some("everyone"),
        (false, false) => None,
    }
}

/// May this user id own the targets file or its directory? `me` or root.
fn owner_ok(owner: u32, me: u32) -> bool {
    owner == me || owner == 0
}

/// Is this (opened) file something only its owner can change? A regular
/// file, and on Unix owned by `me` (the effective uid) or root, and not
/// writable by its group or others.
fn check_file(path: &Path, meta: &fs::Metadata, me: u32) -> Result<(), LoadError> {
    if !meta.is_file() {
        return Err(LoadError::Unsafe(format!(
            "{} isn't a regular file, so stream-tools won't read it as the targets list",
            show(path)
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let mode = meta.mode();
        if let Some(who) = other_writers(mode) {
            return Err(LoadError::Unsafe(format!(
                "{} can be changed by {who} (mode {:04o}), so stream-tools won't trust it: \
                 only its owner may be able to add targets. Fix it with: chmod go-w {}",
                show(path),
                mode & 0o7777,
                show(path)
            )));
        }
        if !owner_ok(meta.uid(), me) {
            return Err(LoadError::Unsafe(format!(
                "{} belongs to another user (uid {}), who could add targets to it: \
                 it must belong to you or to root",
                show(path),
                meta.uid()
            )));
        }
    }
    #[cfg(not(unix))]
    let _ = me;
    Ok(())
}

/// Could someone else replace the targets file in `dir`? The directory must
/// belong to `me` or root, and its group and others must not be able to
/// write to it, unless it is sticky (like /tmp, where only a file's owner
/// can rename or remove it).
#[cfg(unix)]
fn check_dir(dir: &Path, me: u32) -> Result<(), LoadError> {
    use std::os::unix::fs::MetadataExt;
    let meta =
        fs::metadata(dir).map_err(|e| LoadError::Invalid(format!("can't check the directory {}: {e}", show(dir))))?;
    let mode = meta.mode();
    if mode & 0o1000 == 0 {
        if let Some(who) = other_writers(mode) {
            return Err(LoadError::Unsafe(format!(
                "the directory {} can be changed by {who} (mode {:04o}), so the targets file in it \
                 could be replaced. Fix it with: chmod go-w {}",
                show(dir),
                mode & 0o7777,
                show(dir)
            )));
        }
    }
    if !owner_ok(meta.uid(), me) {
        return Err(LoadError::Unsafe(format!(
            "the directory {} belongs to another user (uid {}), who could replace the targets file in it",
            show(dir),
            meta.uid()
        )));
    }
    Ok(())
}

/// Open for reading without blocking: opening a FIFO (even one swapped in
/// for the file at the last moment) must not hang. Whatever was opened is
/// then checked with fstat.
fn open_nonblocking(path: &Path) -> io::Result<File> {
    let mut o = fs::OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY);
    }
    o.open(path)
}

/// Read and parse the targets file, checking it first. Never writes.
pub fn load(path: &Path) -> Result<Vec<Entry>, LoadError> {
    #[cfg(unix)]
    let me = euid();
    #[cfg(not(unix))]
    let me = 0;
    load_as(path, me)
}

/// `load`, as user id `me` (a parameter so tests can be someone else).
fn load_as(path: &Path, me: u32) -> Result<Vec<Entry>, LoadError> {
    let unreadable = |e: io::Error| LoadError::Invalid(format!("can't read {}: {e}", show(path)));
    let f = match open_nonblocking(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(LoadError::Missing),
        Err(e) => return Err(unreadable(e)),
    };
    // fstat: check what was actually opened
    check_file(path, &f.metadata().map_err(unreadable)?, me)?;
    #[cfg(unix)]
    {
        // the directory the name is in, and the one the file really is in
        // (through any symlinks): either could let someone swap the file
        let given = std::path::absolute(path).map_err(unreadable)?;
        let real = fs::canonicalize(path).map_err(unreadable)?;
        for file in [&given, &real] {
            if let Some(dir) = file.parent() {
                check_dir(dir, me)?;
            }
        }
    }
    let mut buf = Vec::new();
    f.take(MAX_FILE_BYTES + 1).read_to_end(&mut buf).map_err(unreadable)?;
    if buf.len() as u64 > MAX_FILE_BYTES {
        return Err(LoadError::Invalid(format!(
            "{} is larger than {} KB, too big for a targets list",
            show(path),
            MAX_FILE_BYTES / 1024
        )));
    }
    let text = String::from_utf8(buf).map_err(|_| LoadError::Invalid(format!("{} isn't UTF-8 text", show(path))))?;
    parse_list(&text).map_err(|e| LoadError::Invalid(format!("{}, {e}", show(path))))
}

/// Whether a key is in the targets file, and its label.
#[derive(Debug)]
pub struct Lookup {
    /// The file looked in (None: no HOME or other place to look).
    pub path: Option<PathBuf>,
    pub listed: bool,
    pub label: Option<String>,
    /// Why the file couldn't be used, if it couldn't.
    pub error: Option<LoadError>,
}

/// Look `key` up in the targets file at `path`.
pub fn lookup(path: Option<PathBuf>, key: &Key) -> Lookup {
    let Some(p) = path else {
        return Lookup {
            path: None,
            listed: false,
            label: None,
            error: Some(LoadError::Missing),
        };
    };
    match load(&p) {
        Ok(entries) => {
            let found = entries.into_iter().find(|e| e.key == *key);
            Lookup {
                path: Some(p),
                listed: found.is_some(),
                label: found.and_then(|e| e.label),
                error: None,
            }
        }
        Err(e) => Lookup {
            path: Some(p),
            listed: false,
            label: None,
            error: Some(e),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(s: &str) -> Key {
        Key::parse(s).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    fn url_key(u: &str) -> String {
        Key::from_url(&Url::parse(u).unwrap()).unwrap().to_string()
    }

    #[test]
    fn keys_from_urls_have_a_lower_case_host_and_an_explicit_port() {
        assert_eq!(
            url_key("http://Radio.Example.COM:8000/TestDJ"),
            "radio.example.com:8000/TestDJ"
        );
        assert_eq!(url_key("http://radio.example.com/live"), "radio.example.com:80/live");
        assert_eq!(url_key("https://radio.example.com/live"), "radio.example.com:443/live");
        assert_eq!(url_key("http://radio.example.com:80/live"), "radio.example.com:80/live");
        assert_eq!(url_key("http://[2001:DB8:0::7]:8000/test"), "[2001:db8::7]:8000/test");
        assert_eq!(url_key("http://127.0.0.1:8000/a/b"), "127.0.0.1:8000/a/b");
        // the query isn't part of the mount (send refuses such URLs anyway)
        assert_eq!(url_key("http://h:8000/live?x=1"), "h:8000/live");
    }

    #[test]
    fn parsed_keys_match_the_url_keys() {
        for (line, u) in [
            ("radio.example.com:8000/testdj", "http://radio.example.com:8000/testdj"),
            ("RADIO.example.com:8000/testdj", "http://radio.example.com:8000/testdj"),
            ("radio.example.com:443/live", "https://radio.example.com/live"),
            ("radio.example.com:80/live", "http://radio.example.com/live"),
            ("[2001:db8:0:0::7]:8000/test", "http://[2001:db8::7]:8000/test"),
            ("[::1]:8000/x", "http://[::1]:8000/x"),
            ("127.0.0.1:18765/live", "http://127.0.0.1:18765/live"),
        ] {
            assert_eq!(key(line), Key::from_url(&Url::parse(u).unwrap()).unwrap(), "{line}");
        }
    }

    #[test]
    fn mounts_and_ports_must_match_exactly() {
        let k = key("radio.example.com:8000/testdj");
        for other in [
            "radio.example.com:8000/TestDJ",
            "radio.example.com:8000/testdj/",
            "radio.example.com:8001/testdj",
            "radio.example.com:8000/testdj2",
            "radio.example.org:8000/testdj",
            "radio.example.com.:8000/testdj",
        ] {
            assert_ne!(k, key(other), "{other}");
        }
        // the scheme's default port must still be written out
        assert!(Key::parse("radio.example.com/testdj").is_err());
    }

    #[test]
    fn spelled_by_takes_only_the_canonical_form() {
        let k = key("radio.example.com:8000/TestDJ");
        assert!(k.spelled_by("radio.example.com:8000/TestDJ"));
        assert!(k.spelled_by("Radio.Example.COM:8000/TestDJ"));
        for other in [
            "radio.example.com:8000/testdj",
            "radio.example.com:08000/TestDJ",
            "radio.example.com:8000/TestDJ/",
            " radio.example.com:8000/TestDJ",
            "radio.example.com.:8000/TestDJ",
            "",
        ] {
            assert!(!k.spelled_by(other), "{other:?}");
        }
        // other spellings of the same address are the same key in the file, but not for --confirm
        let ip = key("127.0.0.1:8000/live");
        assert_eq!(ip, key("2130706433:8000/live"));
        assert!(ip.spelled_by("127.0.0.1:8000/live") && !ip.spelled_by("2130706433:8000/live"));
        let v6 = key("[2001:0db8:0:0::7]:8000/test");
        assert!(v6.spelled_by("[2001:db8::7]:8000/test") && v6.spelled_by("[2001:DB8::7]:8000/test"));
        assert!(!v6.spelled_by("[2001:0db8:0:0::7]:8000/test"));
    }

    #[test]
    fn malformed_keys_are_refused() {
        for bad in [
            "",
            "radio.example.com",
            "radio.example.com:8000",
            "radio.example.com:8000/",
            "radio.example.com:/testdj",
            "radio.example.com:http/testdj",
            "radio.example.com:0/testdj",
            "radio.example.com:65536/testdj",
            ":8000/testdj",
            "http://radio.example.com:8000/testdj",
            "2001:db8::7:8000/test",
            "[2001:db8::7/test",
            "[2001:db8::7]/test",
            "[]:8000/test",
            "user@radio.example.com:8000/testdj",
            "radio.example.com:8000/test dj",
            "radio.example.com:8000/test\u{1b}[2J",
            "radio.example.com:8000/live#old",
            "radio.example.com:8000/live?x=1",
            "radio.example.com#:8000/live",
        ] {
            assert!(Key::parse(bad).is_err(), "{bad:?} should be refused");
        }
    }

    #[test]
    fn the_list_has_comments_blank_lines_and_labels() {
        let text = "# staging\n\
                    \n\
                    radio.example.com:8000/testdj   Staging DJ input  # the label ends here\n\
                    \t[2001:db8::7]:8000/test\r\n\
                    127.0.0.1:18765/live-check\tlocal fake server\n   # indented comment\n";
        let list = parse_list(text).unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].key.to_string(), "radio.example.com:8000/testdj");
        assert_eq!(list[0].label.as_deref(), Some("Staging DJ input"));
        assert_eq!(list[1].key.to_string(), "[2001:db8::7]:8000/test");
        assert_eq!(list[1].label, None);
        assert_eq!(list[2].label.as_deref(), Some("local fake server"));
        assert!(parse_list("").unwrap().is_empty());
        assert!(parse_list("# nothing\n\n").unwrap().is_empty());
    }

    #[test]
    fn a_comment_starts_only_at_the_line_start_or_after_whitespace() {
        // "#old" glued to the mount is not a comment: it would list /live
        let e = parse_list("radio.example.com:8000/live#old\n").unwrap_err();
        assert!(e.starts_with("line 1: ") && e.contains('#'), "{e}");
        assert!(parse_list("radio.example.com:8000/live#\n").is_err());
        let list = parse_list(
            "#radio.example.com:8000/commented-out\n\
             radio.example.com:8000/live #old\n\
             radio.example.com:8000/two\tStudio#2 # the rest is a comment\n\
             \t# indented\n",
        )
        .unwrap();
        let keys: Vec<String> = list.iter().map(|e| e.key.to_string()).collect();
        assert_eq!(keys, ["radio.example.com:8000/live", "radio.example.com:8000/two"]);
        assert_eq!(list[0].label, None);
        assert_eq!(list[1].label.as_deref(), Some("Studio#2"));
    }

    #[test]
    fn one_bad_line_makes_the_list_unusable() {
        let e = parse_list("radio.example.com:8000/testdj\nradio.example.com/oops\n").unwrap_err();
        assert!(e.starts_with("line 2: the port is missing"), "{e}");
    }

    #[test]
    fn hostile_labels_are_cleaned_and_capped() {
        let text = format!(
            "radio.example.com:8000/testdj Evil\u{1b}[2J\u{1b}]0;title\u{7} \u{202e}txt.exe\u{200b} {}\n",
            "x".repeat(500)
        );
        let list = parse_list(&text).unwrap();
        let label = list[0].label.clone().unwrap();
        assert!(!label.chars().any(|c| c.is_control()), "{label:?}");
        assert!(!label.contains('\u{202e}') && !label.contains('\u{200b}'), "{label:?}");
        assert!(label.starts_with("Evil\u{fffd}[2J"), "{label:?}");
        assert!(
            label.chars().count() <= MAX_LABEL_CHARS + 1,
            "{}",
            label.chars().count()
        );
    }

    #[test]
    fn the_file_is_found_by_variable_then_xdg_then_home() {
        let env = |vars: &'static [(&'static str, &'static str)]| {
            move |name: &str| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| OsString::from(v))
        };
        assert_eq!(
            path_from(env(&[
                ("STREAM_TOOLS_TARGETS", "/etc/st/targets"),
                ("XDG_CONFIG_HOME", "/x"),
                ("HOME", "/h")
            ])),
            Some(PathBuf::from("/etc/st/targets"))
        );
        assert_eq!(
            path_from(env(&[("XDG_CONFIG_HOME", "/x"), ("HOME", "/h")])),
            Some(PathBuf::from("/x/stream-tools/send-targets"))
        );
        // empty or relative XDG_CONFIG_HOME is ignored
        assert_eq!(
            path_from(env(&[
                ("STREAM_TOOLS_TARGETS", ""),
                ("XDG_CONFIG_HOME", "rel"),
                ("HOME", "/h")
            ])),
            Some(PathBuf::from("/h/.config/stream-tools/send-targets"))
        );
        assert_eq!(path_from(env(&[])), None);
    }

    /// A file in a fresh temporary directory, with the given mode.
    fn temp_file(name: &str, text: &str, mode: u32) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("stream-tools-targets-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("send-targets");
        fs::write(&p, text).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&p, fs::Permissions::from_mode(mode)).unwrap();
        }
        #[cfg(not(unix))]
        let _ = mode;
        (dir, p)
    }

    #[test]
    fn a_private_file_is_read_and_looked_up() {
        let (dir, p) = temp_file("ok", "radio.example.com:8000/testdj Staging\n", 0o600);
        let k = key("radio.example.com:8000/testdj");
        let l = lookup(Some(p.clone()), &k);
        assert!(l.listed && l.error.is_none());
        assert_eq!(l.label.as_deref(), Some("Staging"));
        let l = lookup(Some(p.clone()), &key("radio.example.com:8000/other"));
        assert!(!l.listed && l.error.is_none());
        // read-only for everyone is fine too
        let (dir2, p2) = temp_file("ro", "radio.example.com:8000/testdj\n", 0o444);
        assert!(lookup(Some(p2), &k).listed);
        // and lookups never change the file
        assert_eq!(
            fs::read_to_string(&p).unwrap(),
            "radio.example.com:8000/testdj Staging\n"
        );
        let _ = fs::remove_dir_all(dir);
        let _ = fs::remove_dir_all(dir2);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_others_can_write_is_refused() {
        let k = key("radio.example.com:8000/testdj");
        for (mode, who) in [
            (0o620, "its group"),
            (0o602, "everyone"),
            (0o666, "its group and everyone else"),
        ] {
            let (dir, p) = temp_file(&format!("w{mode:o}"), "radio.example.com:8000/testdj\n", mode);
            let l = lookup(Some(p), &k);
            assert!(!l.listed);
            match l.error {
                Some(LoadError::Unsafe(m)) => assert!(m.contains(who) && m.contains("chmod go-w"), "{m}"),
                e => panic!("mode {mode:o}: {e:?}"),
            }
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[cfg(unix)]
    fn chmod(p: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_file_or_directory_owned_by_someone_else_is_refused() {
        use std::os::unix::fs::MetadataExt;
        assert!(owner_ok(501, 501) && owner_ok(0, 501) && !owner_ok(502, 501));
        let (dir, p) = temp_file("owner", "radio.example.com:8000/testdj\n", 0o644);
        let mine = fs::metadata(&p).unwrap().uid();
        assert_eq!(mine, euid());
        assert_eq!(load_as(&p, mine).unwrap().len(), 1);
        if mine != 0 {
            // to any other user, this file belongs to someone else, who could edit it
            match load_as(&p, mine + 1) {
                Err(LoadError::Unsafe(m)) => assert!(m.contains("belongs to another user"), "{m}"),
                r => panic!("{r:?}"),
            }
            match check_dir(&dir, mine + 1) {
                Err(LoadError::Unsafe(m)) => {
                    assert!(m.contains("directory") && m.contains("another user"), "{m}")
                }
                r => panic!("{r:?}"),
            }
        }
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_directory_others_can_write_is_refused_unless_sticky() {
        let (dir, p) = temp_file("dirmode", "radio.example.com:8000/testdj\n", 0o600);
        let k = key("radio.example.com:8000/testdj");
        for (mode, ok) in [
            (0o755, true),
            (0o700, true),
            (0o775, false),
            (0o757, false),
            (0o777, false),
            (0o1777, true),
            (0o1775, true),
        ] {
            chmod(&dir, mode);
            let l = lookup(Some(p.clone()), &k);
            assert_eq!(l.listed, ok, "{mode:o}: {:?}", l.error);
            if !ok {
                match l.error {
                    Some(LoadError::Unsafe(m)) => {
                        assert!(m.contains("the directory") && m.contains("chmod go-w"), "{m}")
                    }
                    e => panic!("{mode:o}: {e:?}"),
                }
            }
        }
        chmod(&dir, 0o755);
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_is_checked_where_it_is_and_where_it_points() {
        use std::os::unix::fs::symlink;
        let k = key("radio.example.com:8000/testdj");
        let (safe, p) = temp_file("link-safe", "radio.example.com:8000/testdj\n", 0o600);
        let (open, _) = temp_file("link-open", "", 0o600);
        // a link in a safe directory to the file: fine
        symlink(&p, safe.join("link")).unwrap();
        assert!(lookup(Some(safe.join("link")), &k).listed);
        // a link others could swap, to a good file
        chmod(&open, 0o777);
        symlink(&p, open.join("link")).unwrap();
        assert!(matches!(
            lookup(Some(open.join("link")), &k).error,
            Some(LoadError::Unsafe(_))
        ));
        // a good link to a file in a directory others can write
        let exposed = open.join("exposed");
        fs::write(&exposed, "radio.example.com:8000/testdj\n").unwrap();
        chmod(&exposed, 0o600);
        symlink(&exposed, safe.join("to-exposed")).unwrap();
        assert!(matches!(
            lookup(Some(safe.join("to-exposed")), &k).error,
            Some(LoadError::Unsafe(_))
        ));
        chmod(&open, 0o755);
        let _ = fs::remove_dir_all(safe);
        let _ = fs::remove_dir_all(open);
    }

    #[cfg(unix)]
    #[test]
    fn a_fifo_is_refused_without_blocking() {
        let (dir, _) = temp_file("fifo", "", 0o600);
        let fifo = dir.join("fifo");
        let made = std::process::Command::new("mkfifo").arg(&fifo).status().unwrap();
        assert!(made.success());
        let (tx, rx) = std::sync::mpsc::channel();
        let k = key("radio.example.com:8000/testdj");
        let f = fifo.clone();
        std::thread::spawn(move || {
            let _ = tx.send(lookup(Some(f), &k));
        });
        let l = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("opening a FIFO must not block");
        match l.error {
            Some(LoadError::Unsafe(m)) => assert!(m.contains("regular file"), "{m}"),
            e => panic!("{e:?}"),
        }
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_odd_and_oversized_files_are_refused() {
        let k = key("radio.example.com:8000/testdj");
        let (dir, p) = temp_file("missing", "", 0o600);
        let l = lookup(Some(dir.join("nope")), &k);
        assert_eq!(l.error, Some(LoadError::Missing));
        assert_eq!(lookup(None, &k).error, Some(LoadError::Missing));
        // a directory isn't a list
        assert!(matches!(
            lookup(Some(dir.clone()), &k).error,
            Some(LoadError::Unsafe(_))
        ));
        // too big
        let big = "radio.example.com:8000/testdj\n".repeat((MAX_FILE_BYTES as usize / 30) + 10);
        fs::write(&p, big).unwrap();
        assert!(matches!(lookup(Some(p.clone()), &k).error, Some(LoadError::Invalid(m)) if m.contains("too big")));
        // not text
        fs::write(&p, b"radio.example.com:8000/testdj \xff\xfe\n").unwrap();
        assert!(matches!(lookup(Some(p.clone()), &k).error, Some(LoadError::Invalid(m)) if m.contains("UTF-8")));
        // a bad line
        fs::write(&p, "radio.example.com:8000/testdj\nnonsense\n").unwrap();
        assert!(matches!(lookup(Some(p.clone()), &k).error, Some(LoadError::Invalid(m)) if m.contains("line 2")));
        let _ = fs::remove_dir_all(dir);
    }
}
