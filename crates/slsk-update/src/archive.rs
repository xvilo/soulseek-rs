//! Reading the release archives: a zip on Windows, a gzipped tar elsewhere.

use std::fs::File;
use std::io::{self, Write};
use std::path::Path;

use flate2::read::GzDecoder;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    TarGz,
    Zip,
}

/// Copies the first entry whose file name is `file_name`, wherever it sits
/// in the archive, into `out`.
pub fn extract_file(
    archive: &Path,
    format: Format,
    file_name: &str,
    out: &mut impl Write,
) -> io::Result<()> {
    let is_wanted = |path: &Path| path.file_name().is_some_and(|name| name == file_name);
    match format {
        Format::TarGz => {
            let mut tar = tar::Archive::new(GzDecoder::new(File::open(archive)?));
            for entry in tar.entries()? {
                let mut entry = entry?;
                if entry.header().entry_type().is_file() && is_wanted(&entry.path()?) {
                    io::copy(&mut entry, out)?;
                    return Ok(());
                }
            }
        }
        Format::Zip => {
            let mut zip = zip::ZipArchive::new(File::open(archive)?).map_err(io::Error::other)?;
            for index in 0..zip.len() {
                let mut entry = zip.by_index(index).map_err(io::Error::other)?;
                let name = entry.name().map_err(io::Error::other)?.into_owned();
                if entry.is_file() && is_wanted(Path::new(&name)) {
                    io::copy(&mut entry, out)?;
                    return Ok(());
                }
            }
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        format!("{file_name} is not in the download"),
    ))
}

/// Unpacks the whole archive, keeping permissions and symlinks, so a
/// macOS app bundle and its signature come out intact.
pub fn unpack_tar_gz(archive: &Path, dest: &Path) -> io::Result<()> {
    let mut tar = tar::Archive::new(GzDecoder::new(File::open(archive)?));
    tar.set_preserve_permissions(true);
    tar.unpack(dest)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;

    pub fn tar_gz(path: &Path, entries: &[(&str, &[u8], u32)]) {
        let gz = GzEncoder::new(File::create(path).unwrap(), Compression::fast());
        let mut tar = tar::Builder::new(gz);
        for (name, data, mode) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(*mode);
            header.set_cksum();
            tar.append_data(&mut header, name, *data).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();
    }

    fn zip(path: &Path, entries: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, data) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn a_binary_is_found_in_a_tar_made_with_dot_paths() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("a.tar.gz");
        tar_gz(
            &archive,
            &[
                ("./README.md", b"readme", 0o644),
                ("./slsk-tui", b"tui binary", 0o755),
            ],
        );
        let mut out = Vec::new();
        extract_file(&archive, Format::TarGz, "slsk-tui", &mut out).unwrap();
        assert_eq!(out, b"tui binary");
    }

    #[test]
    fn a_binary_is_found_inside_an_app_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("a.tar.gz");
        tar_gz(
            &archive,
            &[("Seek.app/Contents/MacOS/slsk-gui", b"gui binary", 0o755)],
        );
        let mut out = Vec::new();
        extract_file(&archive, Format::TarGz, "slsk-gui", &mut out).unwrap();
        assert_eq!(out, b"gui binary");
    }

    #[test]
    fn a_binary_is_found_in_a_zip() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("a.zip");
        zip(
            &archive,
            &[("README.md", b"readme"), ("slsk-gui.exe", b"exe")],
        );
        let mut out = Vec::new();
        extract_file(&archive, Format::Zip, "slsk-gui.exe", &mut out).unwrap();
        assert_eq!(out, b"exe");
    }

    #[test]
    fn a_missing_binary_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("a.tar.gz");
        tar_gz(&archive, &[("./README.md", b"readme", 0o644)]);
        let error = extract_file(&archive, Format::TarGz, "slsk-tui", &mut Vec::new());
        assert_eq!(error.unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_broken_archive_is_an_error_not_a_panic() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("a.zip");
        std::fs::write(&archive, b"not an archive").unwrap();
        assert!(extract_file(&archive, Format::Zip, "x", &mut Vec::new()).is_err());
        assert!(extract_file(&archive, Format::TarGz, "x", &mut Vec::new()).is_err());
    }

    #[test]
    fn a_bundle_unpacks_with_its_modes() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("a.tar.gz");
        tar_gz(
            &archive,
            &[
                ("Seek.app/Contents/Info.plist", b"plist", 0o644),
                ("Seek.app/Contents/MacOS/slsk-gui", b"gui", 0o755),
            ],
        );
        let dest = dir.path().join("out");
        std::fs::create_dir(&dest).unwrap();
        unpack_tar_gz(&archive, &dest).unwrap();
        let exe = dest.join("Seek.app/Contents/MacOS/slsk-gui");
        assert_eq!(std::fs::read(&exe).unwrap(), b"gui");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&exe).unwrap().permissions().mode();
            assert_eq!(mode & 0o111, 0o111);
        }
    }
}
