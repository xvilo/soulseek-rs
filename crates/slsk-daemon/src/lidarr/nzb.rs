//! The `.nzb` that travels from the indexer through Lidarr to the download
//! client. Lidarr only checks that it's XML with a file in it, and passes it
//! on unchanged; what to download is in it as encoded JSON.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

use super::matching::{Release, ReleaseFile};
use super::xml::escape;

const OPEN: &str = r#"<meta type="seek">"#;
const CLOSE: &str = "</meta>";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nzb {
    pub username: String,
    pub title: String,
    pub files: Vec<ReleaseFile>,
}

impl From<Release> for Nzb {
    fn from(release: Release) -> Self {
        Self {
            username: release.username,
            title: release.title,
            files: release.files,
        }
    }
}

impl Nzb {
    pub fn to_xml(&self) -> String {
        let content = STANDARD.encode(serde_json::to_vec(self).expect("a release always encodes"));
        let title = escape(&self.title);
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<nzb xmlns="http://www.newzbin.com/DTD/2003/nzb">
<head><meta type="title">{title}</meta>{OPEN}{content}{CLOSE}</head>
<file poster="Seek" date="0" subject="{title}"><groups><group>soulseek</group></groups><segments><segment bytes="1" number="1">seek</segment></segments></file>
</nzb>
"#
        )
    }

    /// `None` for an `.nzb` that isn't Seek's, or that lists no files.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let text = std::str::from_utf8(bytes).ok()?;
        let (_, rest) = text.split_once(OPEN)?;
        let (content, _) = rest.split_once(CLOSE)?;
        let nzb: Self = serde_json::from_slice(&STANDARD.decode(content).ok()?).ok()?;
        (!nzb.files.is_empty()).then_some(nzb)
    }
}

#[cfg(test)]
mod tests {
    use slsk_core::api::{FileAttributes, RemoteFile};

    use super::*;

    #[test]
    fn it_comes_back_as_it_went() {
        let nzb = Nzb {
            username: "b<o>b".into(),
            title: "Simon & Garfunkel - </meta> [FLAC]".into(),
            files: vec![ReleaseFile {
                file: RemoteFile {
                    path: "Müsic\\</meta>\\a&b.flac".into(),
                    size: 7,
                    attributes: FileAttributes::default(),
                },
                disc: Some(2),
            }],
        };
        assert_eq!(Nzb::parse(nzb.to_xml().as_bytes()), Some(nzb));
    }

    #[test]
    fn anything_else_is_refused() {
        let empty = Nzb {
            username: "bob".into(),
            title: "x".into(),
            files: Vec::new(),
        };
        assert_eq!(Nzb::parse(empty.to_xml().as_bytes()), None);
        assert_eq!(Nzb::parse(b"<nzb><file/></nzb>"), None);
        assert_eq!(Nzb::parse(b"\xff"), None);
        assert_eq!(Nzb::parse(br#"<meta type="seek">!</meta>"#), None);
    }
}
