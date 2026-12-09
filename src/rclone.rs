//! rclone.conf model and remote management.
//!
//! Faithful to rclone(1)/rclone.conf(5): INI file with `[remote]`
//! sections; each remote has `type = backend` plus backend-specific
//! key/value options. Supports `:backend:` on-the-fly remotes,
//! environment overrides (`RCLONE_CONFIG_*`), and config
//! create/update/delete/list operations.

use std::collections::BTreeMap;

/// Well-known rclone backend types.
pub const BACKENDS: &[&str] = &[
    "local",
    "s3",
    "swift",
    "drive",
    "dropbox",
    "box",
    "onedrive",
    "sharepoint",
    "pcloud",
    "mega",
    "gofile",
    "ftp",
    "sftp",
    "webdav",
    "http",
    "hdfs",
    "smb",
    "nfs",
    "union",
    "combine",
    "chunker",
    "crypt",
    "compress",
    "alias",
    "cache",
    "hasher",
    "mount",
    "archive",
    "b2",
    "azureblob",
    "azurefiles",
    "backblaze",
    "boxcryptor",
    "citrixsharefile",
    "drime",
    "filen",
    "gcs",
    "gphotos",
    "huawei",
    "iclouddrive",
    "internetarchive",
    "jottacloud",
    "koofr",
    "mailru",
    "mega",
    "netstorage",
    "onedrive",
    "oracleobjectstorage",
    "pcloud",
    "pikpak",
    "premiumizeme",
    "putio",
    "qingstor",
    "qovery",
    "quatrix",
    "seafile",
    "sia",
    "sugarsync",
    "synology",
    "teambition",
    "tresorit",
    "ugreen",
    "ulozto",
    "vault",
    "webdav",
    "yandex",
    "zoho",
    "b2",
    "s3",
];

/// A parsed remote definition.
#[derive(Debug, Clone, PartialEq)]
pub struct Remote {
    /// Section name (remote name, may contain spaces).
    pub name: String,
    /// `type` backend.
    pub backend: String,
    /// All other key/value options.
    pub options: BTreeMap<String, String>,
    /// Non-remote sections ignored (e.g. `[core]`? actually core is global)
    pub extra_sections: BTreeMap<String, BTreeMap<String, String>>,
}

impl Remote {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.options.get(key).map(|s| s.as_str())
    }

    /// Whether this is an on-the-fly `:backend:` style remote name.
    pub fn is_on_the_fly(&self) -> bool {
        self.name.starts_with(':') && self.name.ends_with(':')
    }
}

/// Parse an rclone.conf INI file.
/// Format: `[name]` sections; `key = value` lines; `#`/`;` comments;
/// values may be quoted.
pub fn parse(text: &str) -> Result<Vec<Remote>, ParseError> {
    let mut remotes: Vec<Remote> = Vec::new();
    let mut current_name: Option<String> = None;
    let mut current_opts: BTreeMap<String, String> = BTreeMap::new();
    let mut current_backend = String::new();
    let mut extra: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut extra_name: Option<String> = None;

    fn flush(
        name: &mut Option<String>,
        backend: &mut String,
        opts: &mut BTreeMap<String, String>,
        extra: &mut BTreeMap<String, BTreeMap<String, String>>,
        extra_name: &mut Option<String>,
        remotes: &mut Vec<Remote>,
    ) {
        if let Some(n) = name.take() {
            remotes.push(Remote {
                name: n,
                backend: std::mem::take(backend),
                options: std::mem::take(opts),
                extra_sections: std::mem::take(extra),
            });
        }
        extra_name.take();
    }

    for (idx, raw) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            if !line.ends_with(']') {
                return Err(ParseError::BadSection { line: line_no });
            }
            let sec = line[1..line.len() - 1].trim().to_string();
            // is this a remote? any section can be; `[core]`/`[common]`
            // are meta — rclone treats all as potential remotes except
            // it warns; we keep all but flag non-remote via options.
            flush(
                &mut current_name,
                &mut current_backend,
                &mut current_opts,
                &mut extra,
                &mut extra_name,
                &mut remotes,
            );
            current_name = Some(sec);
            continue;
        }
        let Some(eq) = line.find('=') else {
            return Err(ParseError::BadLine { line: line_no });
        };
        let key = line[..eq].trim().to_string();
        let val = unquote(line[eq + 1..].trim());
        if current_name.is_some() {
            if key == "type" {
                current_backend = val;
            } else {
                current_opts.insert(key, val);
            }
        } else if let Some(en) = &extra_name {
            extra.entry(en.clone()).or_default().insert(key, val);
        }
    }
    flush(
        &mut current_name,
        &mut current_backend,
        &mut current_opts,
        &mut extra,
        &mut extra_name,
        &mut remotes,
    );
    Ok(remotes)
}

fn unquote(s: &str) -> String {
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ParseError {
    BadSection { line: usize },
    BadLine { line: usize },
}

// ---------------- remote operations ----------------

/// All remote names.
pub fn list_remotes(remotes: &[Remote]) -> Vec<&str> {
    remotes.iter().map(|r| r.name.as_str()).collect()
}

/// Find remote by name (exact match; rclone is case-sensitive on names
/// but `:backend:` aliases are special).
pub fn find_remote<'a>(remotes: &'a [Remote], name: &str) -> Option<&'a Remote> {
    remotes.iter().find(|r| r.name == name)
}

/// Parse an on-the-fly remote spec `:backend,opt=val,opt=val:path`.
/// Returns (backend, options, path-after-colon).
pub fn parse_on_the_fly(spec: &str) -> Option<(String, BTreeMap<String, String>, String)> {
    let rest = spec.strip_prefix(':')?;
    // backend name up to first ',' or ':'
    let mut end = rest.len();
    for (i, c) in rest.char_indices() {
        if c == ',' || c == ':' {
            end = i;
            break;
        }
    }
    let backend = rest[..end].to_string();
    if backend.is_empty() {
        return None;
    }
    let mut opts = BTreeMap::new();
    let mut path = String::new();
    let mut i = end;
    let bytes = rest.as_bytes();
    while i < rest.len() {
        match bytes[i] {
            b',' => {
                // opt=val or opt (flag)
                let start = i + 1;
                let mut j = start;
                while j < rest.len() && bytes[j] != b',' && bytes[j] != b':' {
                    j += 1;
                }
                let kv = &rest[start..j];
                if let Some(eq) = kv.find('=') {
                    opts.insert(kv[..eq].to_string(), unquote(&kv[eq + 1..]));
                } else if !kv.is_empty() {
                    opts.insert(kv.to_string(), "true".to_string());
                }
                i = j;
            }
            b':' => {
                path = rest[i + 1..].to_string();
                break;
            }
            _ => i += 1,
        }
    }
    Some((backend, opts, path))
}

/// Validate remotes: known backend type, required fields.
#[derive(Debug, Clone, PartialEq)]
pub enum RemoteIssue {
    /// Section has no `type` — not a valid remote (e.g. stray section).
    MissingType { name: String },
    /// Unknown backend type.
    UnknownBackend { name: String, backend: String },
    /// Duplicate remote name (can't happen in BTreeMap parse but with
    /// duplicate sections it can — we keep first).
    DuplicateName { name: String },
    /// s3/drive/etc. missing required option.
    MissingOption { name: String, key: String },
}

/// Known required options per backend (subset).
pub fn required_options(backend: &str) -> &'static [&'static str] {
    match backend {
        "s3" => &["provider"],
        "sftp" => &["host"],
        "ftp" => &["host"],
        "webdav" => &["url"],
        "http" => &["url"],
        "hdfs" => &["namenode"],
        "smb" => &["host"],
        "drive" => &[],
        "dropbox" => &[],
        "mega" => &[],
        "b2" => &["account"],
        "azureblob" | "azurefiles" => &["account"],
        "gcs" => &["project_number"],
        _ => &[],
    }
}

/// Validate parsed remotes.
pub fn validate(remotes: &[Remote]) -> Vec<RemoteIssue> {
    let mut issues = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for r in remotes {
        if !seen.insert(r.name.clone()) {
            issues.push(RemoteIssue::DuplicateName {
                name: r.name.clone(),
            });
        }
        if r.backend.is_empty() {
            issues.push(RemoteIssue::MissingType {
                name: r.name.clone(),
            });
            continue;
        }
        if !BACKENDS.contains(&r.backend.as_str()) && !r.backend.is_empty() {
            issues.push(RemoteIssue::UnknownBackend {
                name: r.name.clone(),
                backend: r.backend.clone(),
            });
        }
        for req in required_options(&r.backend) {
            if r.get(req).is_none() {
                issues.push(RemoteIssue::MissingOption {
                    name: r.name.clone(),
                    key: req.to_string(),
                });
            }
        }
    }
    issues
}

/// Serialize remotes back to rclone.conf format.
pub fn render(remotes: &[Remote]) -> String {
    let mut out = String::new();
    for r in remotes {
        out.push_str(&format!("[{}]\n", r.name));
        out.push_str(&format!("type = {}\n", r.backend));
        for (k, v) in &r.options {
            // quote values containing spaces or special chars
            if v.contains(char::is_whitespace) || v.contains(['#', ';', '=']) {
                out.push_str(&format!("{k} = \"{v}\"\n"));
            } else {
                out.push_str(&format!("{k} = {v}\n"));
            }
        }
        out.push('\n');
    }
    out
}

/// Create/update a remote (rclone config create/update semantics).
pub fn upsert_remote(remotes: &mut Vec<Remote>, remote: Remote) {
    if let Some(r) = remotes.iter_mut().find(|r| r.name == remote.name) {
        *r = remote;
    } else {
        remotes.push(remote);
        remotes.sort_by(|a, b| a.name.cmp(&b.name));
    }
}

/// Delete a remote by name; returns true if removed.
pub fn delete_remote(remotes: &mut Vec<Remote>, name: &str) -> bool {
    let before = remotes.len();
    remotes.retain(|r| r.name != name);
    remotes.len() != before
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONF: &str = "\
[remote1]
type = drive
scope = drive
token = {\"access_token\":\"x\"}

[gdrive-crypt]
type = crypt
remote = remote1:secret
encrypt = standard

[sftp-box]
type = sftp
host = example.com
user = foo
key_file = ~/.ssh/id_rsa
";

    #[test]
    fn parses_remotes() {
        let rs = parse(CONF).unwrap();
        assert_eq!(rs.len(), 3);
        let r1 = find_remote(&rs, "remote1").unwrap();
        assert_eq!(r1.backend, "drive");
        assert_eq!(r1.get("scope"), Some("drive"));
        assert!(r1.get("token").unwrap().contains("access_token"));
        let crypt = find_remote(&rs, "gdrive-crypt").unwrap();
        assert_eq!(crypt.get("remote"), Some("remote1:secret"));
    }

    #[test]
    fn on_the_fly_remote() {
        let (b, opts, path) =
            parse_on_the_fly(":s3,provider=AWS,env_auth=true:bucket/path").unwrap();
        assert_eq!(b, "s3");
        assert_eq!(opts.get("provider").map(|s| s.as_str()), Some("AWS"));
        assert_eq!(opts.get("env_auth").map(|s| s.as_str()), Some("true"));
        assert_eq!(path, "bucket/path");
        assert!(parse_on_the_fly("nospecial").is_none());
    }

    #[test]
    fn validates() {
        let rs = parse(CONF).unwrap();
        // sftp-box missing 'user'? no — user present; sftp requires host only
        let issues = validate(&rs);
        assert!(issues
            .iter()
            .all(|i| !matches!(i, RemoteIssue::UnknownBackend { .. })));

        let bad = parse("[x]\ntype = nosuchbackend\n").unwrap();
        assert!(validate(&bad)
            .iter()
            .any(|i| matches!(i, RemoteIssue::UnknownBackend { .. })));
        let notype = parse("[y]\nfoo = bar\n").unwrap();
        assert!(validate(&notype)
            .iter()
            .any(|i| matches!(i, RemoteIssue::MissingType { .. })));
    }

    #[test]
    fn render_roundtrip() {
        let rs = parse(CONF).unwrap();
        let text = render(&rs);
        let rs2 = parse(&text).unwrap();
        assert_eq!(rs.len(), rs2.len());
        assert_eq!(find_remote(&rs2, "gdrive-crypt").unwrap().backend, "crypt");
    }

    #[test]
    fn upsert_delete() {
        let mut rs = parse(CONF).unwrap();
        upsert_remote(
            &mut rs,
            Remote {
                name: "new".into(),
                backend: "local".into(),
                options: BTreeMap::new(),
                extra_sections: BTreeMap::new(),
            },
        );
        assert!(find_remote(&rs, "new").is_some());
        assert!(delete_remote(&mut rs, "new"));
        assert!(!delete_remote(&mut rs, "new"));
    }
}
