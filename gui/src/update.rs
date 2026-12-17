//! "New Version Available": looks up the releases of the public repository and finds the newest
//! one for the chosen channel. Only a plain GET request goes out; nothing about the user is sent.

use libtextmode::json::{self, Value};
use std::cmp::Ordering;
use std::sync::mpsc::Receiver;

const RELEASES: &str = "https://api.github.com/repos/christiansacks/moebius2/releases?per_page=30";

/// Which releases count as an update.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Channel {
    /// Final releases only.
    Release,
    /// Final releases and betas (anything GitHub marks as a pre-release).
    Beta,
}

impl Channel {
    pub fn from_name(name: &str) -> Channel {
        if name == "beta" {
            Channel::Beta
        } else {
            Channel::Release
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Channel::Release => "release",
            Channel::Beta => "beta",
        }
    }

    /// A beta build follows the beta channel until the user chooses otherwise.
    pub fn default_for(version: &str) -> Channel {
        if Version::parse(version).is_some_and(|v| !v.pre.is_empty()) {
            Channel::Beta
        } else {
            Channel::Release
        }
    }
}

/// A semantic version (`2.0.0-beta.1`), ordered by the semver rules.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Version {
    core: [u64; 3],
    pre: Vec<Ident>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum Ident {
    Num(u64),
    Text(String),
}

impl Ord for Ident {
    fn cmp(&self, other: &Ident) -> Ordering {
        match (self, other) {
            (Ident::Num(a), Ident::Num(b)) => a.cmp(b),
            (Ident::Num(_), Ident::Text(_)) => Ordering::Less,
            (Ident::Text(_), Ident::Num(_)) => Ordering::Greater,
            (Ident::Text(a), Ident::Text(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for Ident {
    fn partial_cmp(&self, other: &Ident) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.trim().trim_start_matches('v');
        let text = text.split('+').next()?;
        let (core, pre) = match text.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (text, None),
        };
        let mut parts = core.split('.');
        let mut nums = [0u64; 3];
        for n in &mut nums {
            *n = parts.next()?.parse().ok()?;
        }
        if parts.next().is_some() {
            return None;
        }
        let pre = pre
            .map(|p| {
                p.split('.')
                    .map(|i| {
                        i.parse()
                            .map_or_else(|_| Ident::Text(i.to_string()), Ident::Num)
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Version { core: nums, pre })
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Version) -> Ordering {
        self.core.cmp(&other.core).then_with(|| {
            // a version without a pre-release part is newer than one with
            match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Version) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A newer release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub url: String,
}

/// The newest release of the list (GitHub's JSON) that is newer than `current` and allowed by
/// `channel`.
pub fn newest(releases_json: &str, current: &str, channel: Channel) -> Option<Release> {
    let current = Version::parse(current)?;
    let list = json::parse(releases_json).ok()?;
    let mut best: Option<(Version, Release)> = None;
    for r in list.as_array()? {
        if r.get("draft").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let pre = r.get("prerelease").and_then(Value::as_bool) == Some(true);
        if pre && channel == Channel::Release {
            continue;
        }
        let Some(tag) = r.get("tag_name").and_then(Value::as_str) else {
            continue;
        };
        let Some(v) = Version::parse(tag) else {
            continue;
        };
        if v <= current || best.as_ref().is_some_and(|(b, _)| v <= *b) {
            continue;
        }
        let url = r
            .get("html_url")
            .and_then(Value::as_str)
            .unwrap_or("https://github.com/christiansacks/moebius2/releases")
            .to_string();
        let release = Release {
            version: tag.trim_start_matches('v').to_string(),
            url,
        };
        best = Some((v, release));
    }
    best.map(|(_, r)| r)
}

/// Ask GitHub in the background. The receiver yields once: the newer release, or `None` when
/// there is none or the lookup failed (offline, rate limited, ...).
pub fn check(current: &str, channel: Channel) -> Receiver<Option<Release>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let current = current.to_string();
    std::thread::spawn(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(8)))
            .build()
            .into();
        let found = agent
            .get(RELEASES)
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "moebius2-update-check")
            .call()
            .ok()
            .and_then(|mut r| r.body_mut().read_to_string().ok())
            .and_then(|text| newest(&text, &current, channel));
        let _ = tx.send(found);
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn versions_order_by_semver() {
        assert!(v("2.0.0-beta.1") < v("2.0.0-beta.2"));
        assert!(v("2.0.0-beta.2") < v("2.0.0-beta.10"));
        assert!(v("2.0.0-beta.10") < v("2.0.0-rc.1"));
        assert!(v("2.0.0-rc.1") < v("2.0.0"));
        assert!(v("2.0.0") < v("2.0.1"));
        assert!(v("1.9.9") < v("2.0.0-alpha"));
        assert!(v("v2.0.0") == v("2.0.0"));
        assert!(Version::parse("nonsense").is_none());
        assert!(Version::parse("1.2").is_none());
    }

    const LIST: &str = r#"[
        {"tag_name":"v2.1.0-beta.1","prerelease":true,"draft":false,"html_url":"https://x/210b1"},
        {"tag_name":"v2.0.1","prerelease":false,"draft":false,"html_url":"https://x/201"},
        {"tag_name":"v9.9.9","prerelease":false,"draft":true,"html_url":"https://x/draft"},
        {"tag_name":"v2.0.0","prerelease":false,"draft":false,"html_url":"https://x/200"},
        {"tag_name":"v2.0.0-beta.1","prerelease":true,"draft":false,"html_url":"https://x/200b1"}
    ]"#;

    #[test]
    fn the_release_channel_ignores_betas_and_drafts() {
        let r = newest(LIST, "2.0.0", Channel::Release).unwrap();
        assert_eq!(r.version, "2.0.1");
        assert_eq!(r.url, "https://x/201");
        assert!(newest(LIST, "2.0.1", Channel::Release).is_none());
    }

    #[test]
    fn the_beta_channel_includes_pre_releases() {
        assert_eq!(
            newest(LIST, "2.0.1", Channel::Beta).unwrap().version,
            "2.1.0-beta.1"
        );
        assert_eq!(
            newest(LIST, "2.0.0-beta.1", Channel::Beta).unwrap().version,
            "2.1.0-beta.1"
        );
        assert!(newest(LIST, "2.1.0-beta.1", Channel::Beta).is_none());
    }

    #[test]
    fn a_beta_or_rc_build_is_offered_the_final_release() {
        let list = r#"[
            {"tag_name":"v2.0.0","prerelease":false,"draft":false,"html_url":"https://x/200"},
            {"tag_name":"v2.0.0-rc.1","prerelease":true,"draft":false,"html_url":"https://x/rc1"},
            {"tag_name":"v2.0.0-beta.6","prerelease":true,"draft":false,"html_url":"https://x/b6"}
        ]"#;
        for current in ["2.0.0-beta.6", "2.0.0-rc.1"] {
            // both channels see the final release, which outranks every pre-release
            for ch in [Channel::Release, Channel::Beta] {
                assert_eq!(newest(list, current, ch).unwrap().version, "2.0.0");
            }
        }
        // a beta build is moved on to the release candidate only on the beta channel
        let pre = r#"[
            {"tag_name":"v2.0.0-rc.1","prerelease":true,"draft":false,"html_url":"https://x/rc1"},
            {"tag_name":"v2.0.0-beta.6","prerelease":true,"draft":false,"html_url":"https://x/b6"}
        ]"#;
        assert_eq!(
            newest(pre, "2.0.0-beta.6", Channel::Beta).unwrap().version,
            "2.0.0-rc.1"
        );
        assert!(newest(pre, "2.0.0-beta.6", Channel::Release).is_none());
        // a release candidate follows the beta channel by default, and 2.0.0 is up to date
        assert_eq!(Channel::default_for("2.0.0-rc.1"), Channel::Beta);
        assert!(newest(list, "2.0.0", Channel::Beta).is_none());
    }

    #[test]
    fn bad_input_finds_nothing() {
        assert!(newest("not json", "2.0.0", Channel::Beta).is_none());
        assert!(newest("[]", "2.0.0", Channel::Beta).is_none());
        assert!(newest(LIST, "garbage", Channel::Beta).is_none());
    }

    #[test]
    fn a_beta_build_defaults_to_the_beta_channel() {
        assert_eq!(Channel::default_for("2.0.0-beta.1"), Channel::Beta);
        assert_eq!(Channel::default_for("2.0.0"), Channel::Release);
        assert_eq!(Channel::from_name("beta"), Channel::Beta);
        assert_eq!(Channel::from_name("anything"), Channel::Release);
    }

    /// Talks to GitHub; run with `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn the_real_release_list_offers_beta_1_to_an_older_beta() {
        let rx = check("2.0.0-beta.0", Channel::Beta);
        let r = rx.recv().unwrap().expect("a newer release");
        assert_eq!(r.version, "2.0.0-beta.1");
        assert!(r
            .url
            .contains("github.com/christiansacks/moebius2/releases"));
        // the release channel does not offer a beta, and a current build is up to date
        assert!(check("2.0.0-beta.0", Channel::Release)
            .recv()
            .unwrap()
            .is_none());
        assert!(check("2.0.0-beta.1", Channel::Beta)
            .recv()
            .unwrap()
            .is_none());
    }
}
