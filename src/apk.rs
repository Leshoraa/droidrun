use std::collections::BTreeSet;
use std::env;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Default)]
pub struct ApkSummary {
    pub package_name: Option<String>,
    pub abis: BTreeSet<String>,
    pub dex_files: Vec<String>,
    pub native_libs: Vec<String>,
    pub has_manifest: bool,
    pub total_entries: usize,
}

impl ApkSummary {
    /// Returns true if the APK has native .so libraries but lacks x86_64 support.
    pub fn needs_arm_translation(&self) -> bool {
        if self.abis.is_empty() {
            return false;
        }
        !self.abis.contains("x86_64")
            && (self.abis.contains("arm64-v8a") || self.abis.contains("armeabi-v7a"))
    }
}

/// Inspect an APK (ZIP archive) by reading its Central Directory without external dependencies.
pub fn inspect_apk(path: &Path) -> io::Result<ApkSummary> {
    let mut file = File::open(path)?;
    let entries = read_zip_filenames(&mut file)?;

    let mut summary = ApkSummary {
        total_entries: entries.len(),
        ..Default::default()
    };

    for name in entries {
        if name == "AndroidManifest.xml" {
            summary.has_manifest = true;
        } else if name.ends_with(".dex") && !name.contains('/') {
            summary.dex_files.push(name);
        } else if let Some(rest) = name.strip_prefix("lib/") {
            if let Some((abi, lib_name)) = rest.split_once('/') {
                if !abi.is_empty() && lib_name.ends_with(".so") {
                    summary.abis.insert(abi.to_string());
                    summary.native_libs.push(format!("{abi}/{lib_name}"));
                }
            }
        }
    }

    summary.package_name = extract_package_name_via_aapt2(path);
    Ok(summary)
}

fn find_aapt2() -> Option<PathBuf> {
    if let Ok(paths) = env::var("PATH") {
        for dir in env::split_paths(&paths) {
            let p = dir.join("aapt2");
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let home = env::var("HOME").ok()?;
    let bt_dir = Path::new(&home).join("Android/Sdk/build-tools");
    let mut versions: Vec<PathBuf> = fs::read_dir(bt_dir)
        .ok()?
        .flatten()
        .map(|e| e.path().join("aapt2"))
        .filter(|p| p.is_file())
        .collect();
    versions.sort();
    versions.pop()
}

fn extract_package_name_via_aapt2(apk: &Path) -> Option<String> {
    let aapt2 = find_aapt2()?;
    let out = Command::new(aapt2)
        .args(["dump", "packagename"])
        .arg(apk)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let pkg = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if pkg.is_empty() {
        None
    } else {
        Some(pkg)
    }
}

/// Minimal ZIP Central Directory filename reader.
fn read_zip_filenames<R: Read + Seek>(reader: &mut R) -> io::Result<Vec<String>> {
    let file_len = reader.seek(SeekFrom::End(0))?;
    // EOCD is at least 22 bytes; max comment length is 65535 bytes.
    let search_len = file_len.min(22 + 65535);
    reader.seek(SeekFrom::End(-(search_len as i64)))?;

    let mut tail = vec![0u8; search_len as usize];
    reader.read_exact(&mut tail)?;

    // Locate End of Central Directory signature: 0x06054b50 (little-endian: 50 4b 05 06)
    let eocd_pos = tail
        .windows(4)
        .rposition(|w| w == [0x50, 0x4b, 0x05, 0x06])
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Not a valid APK/ZIP (missing EOCD)"))?;

    if tail.len() - eocd_pos < 22 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Truncated EOCD"));
    }

    let eocd = &tail[eocd_pos..];
    let total_entries = u16::from_le_bytes([eocd[10], eocd[11]]) as usize;
    let cd_size = u32::from_le_bytes([eocd[12], eocd[13], eocd[14], eocd[15]]) as usize;
    let cd_offset = u32::from_le_bytes([eocd[16], eocd[17], eocd[18], eocd[19]]) as u64;

    reader.seek(SeekFrom::Start(cd_offset))?;
    let mut cd_buf = vec![0u8; cd_size];
    reader.read_exact(&mut cd_buf)?;

    let mut names = Vec::with_capacity(total_entries);
    let mut cursor = 0usize;

    while cursor + 46 <= cd_buf.len() {
        // Central Directory File Header signature: 0x02014b50
        if cd_buf[cursor..cursor + 4] != [0x50, 0x4b, 0x01, 0x02] {
            break;
        }
        let name_len = u16::from_le_bytes([cd_buf[cursor + 28], cd_buf[cursor + 29]]) as usize;
        let extra_len = u16::from_le_bytes([cd_buf[cursor + 30], cd_buf[cursor + 31]]) as usize;
        let comment_len = u16::from_le_bytes([cd_buf[cursor + 32], cd_buf[cursor + 33]]) as usize;

        let name_start = cursor + 46;
        let name_end = name_start + name_len;
        if name_end > cd_buf.len() {
            break;
        }

        let name = String::from_utf8_lossy(&cd_buf[name_start..name_end]).to_string();
        names.push(name);

        cursor = name_end + extra_len + comment_len;
    }

    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn detects_arm_only_apk() {
        let mut s = ApkSummary::default();
        s.abis.insert("arm64-v8a".to_string());
        assert!(s.needs_arm_translation());

        s.abis.insert("x86_64".to_string());
        assert!(!s.needs_arm_translation());
    }

    #[test]
    fn parses_minimal_zip_central_directory() {
        // Construct a minimal valid ZIP with one entry "AndroidManifest.xml"
        let filename = b"AndroidManifest.xml";
        let mut zip = Vec::new();

        // Central Directory File Header (46 + filename.len())
        let cd_offset = 0u32;
        zip.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]); // sig
        zip.extend_from_slice(&[0u8; 24]); // versions, flags, compression, times, crc, sizes
        zip.extend_from_slice(&(filename.len() as u16).to_le_bytes()); // name len
        zip.extend_from_slice(&0u16.to_le_bytes()); // extra len
        zip.extend_from_slice(&0u16.to_le_bytes()); // comment len
        zip.extend_from_slice(&[0u8; 12]); // disk, attrs, offset
        zip.extend_from_slice(filename);
        let cd_size = zip.len() as u32;

        // EOCD (22 bytes)
        zip.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]); // sig
        zip.extend_from_slice(&0u16.to_le_bytes()); // disk
        zip.extend_from_slice(&0u16.to_le_bytes()); // cd disk
        zip.extend_from_slice(&1u16.to_le_bytes()); // entries on disk
        zip.extend_from_slice(&1u16.to_le_bytes()); // total entries
        zip.extend_from_slice(&cd_size.to_le_bytes());
        zip.extend_from_slice(&cd_offset.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes()); // comment len

        let mut cursor = Cursor::new(zip);
        let names = read_zip_filenames(&mut cursor).unwrap();
        assert_eq!(names, vec!["AndroidManifest.xml"]);
    }
}
