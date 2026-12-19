use std::io::{self, Read};
use std::path::Path;

use cloakframe_core::mask::MaskStyle;
use cloakframe_core::review::Digest;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::cancel::CancelToken;

// Older sessions had fixed blur strength and black fill. Only those defaults
// can be represented by the original settings encoding.
pub(crate) fn review_digest(
    style: &MaskStyle,
    expected: Digest,
    digest: impl Fn(bool) -> Digest,
) -> Digest {
    let current = digest(true);
    if current != expected
        && style.blur_strength == Default::default()
        && style.fill_color == Default::default()
        && digest(false) == expected
    {
        return expected;
    }
    current
}

pub(crate) fn style_suffix(s: &MaskStyle, extended: bool) -> String {
    if extended {
        format!(
            " blur {} fill {:02x}{:02x}{:02x}",
            s.blur_strength.level(),
            s.fill_color.r,
            s.fill_color.g,
            s.fill_color.b
        )
    } else {
        String::new()
    }
}

/// SHA-256 of a source's bytes as they were read, to which a review is bound (plan 4.2).
pub fn content_digest(bytes: &[u8]) -> Digest {
    Digest(Sha256::digest(bytes).into())
}

/// [`content_digest`] of a file read in pieces, for videos, which are not held in memory. A
/// cancel ends it with [`io::ErrorKind::Interrupted`].
pub fn file_digest(path: &Path, cancel: &CancelToken) -> io::Result<Digest> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        if cancel.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        match file.read(&mut buffer) {
            Ok(0) => return Ok(Digest(hasher.finalize().into())),
            Ok(n) => hasher.update(&buffer[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

/// Which file a path names, independent of how the path is spelled (case, `..`, links to the
/// same file). Two paths with the same identity are the same file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FileIdentity {
    device: u64,
    file: u128,
}

/// Identity plus size and modification time: a stored source is reused only while all three
/// still match (plan 4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceStamp {
    pub identity: FileIdentity,
    pub size: u64,
    #[serde(with = "modified_time")]
    pub modified: std::time::SystemTime,
}

mod modified_time {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

    #[derive(Serialize, Deserialize)]
    #[serde(untagged)]
    enum Stamp {
        Since {
            secs_since_epoch: u64,
            nanos_since_epoch: u32,
        },
        Before {
            secs_before_epoch: u64,
            nanos_before_epoch: u32,
        },
    }

    pub fn serialize<S: Serializer>(time: &SystemTime, serializer: S) -> Result<S::Ok, S::Error> {
        match time.duration_since(UNIX_EPOCH) {
            Ok(_) => time.serialize(serializer),
            Err(e) => {
                let duration = e.duration();
                Stamp::Before {
                    secs_before_epoch: duration.as_secs(),
                    nanos_before_epoch: duration.subsec_nanos(),
                }
                .serialize(serializer)
            }
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<SystemTime, D::Error> {
        let (secs, nanos, before) = match Stamp::deserialize(deserializer)? {
            Stamp::Since {
                secs_since_epoch,
                nanos_since_epoch,
            } => (secs_since_epoch, nanos_since_epoch, false),
            Stamp::Before {
                secs_before_epoch,
                nanos_before_epoch,
            } => (secs_before_epoch, nanos_before_epoch, true),
        };
        let duration = Duration::from_secs(secs)
            .checked_add(Duration::from_nanos(u64::from(nanos)))
            .ok_or_else(|| de::Error::custom("modification time out of range"))?;
        if before {
            UNIX_EPOCH.checked_sub(duration)
        } else {
            UNIX_EPOCH.checked_add(duration)
        }
        .ok_or_else(|| de::Error::custom("modification time out of range"))
    }
}

impl SourceStamp {
    pub fn of(path: &Path) -> io::Result<Self> {
        let metadata = std::fs::metadata(path)?;
        Ok(Self {
            identity: identity(path)?,
            size: metadata.len(),
            modified: metadata.modified()?,
        })
    }
}

/// Follows symbolic links, like `std::fs::metadata`.
#[cfg(unix)]
pub fn identity(path: &Path) -> io::Result<FileIdentity> {
    use std::os::unix::fs::MetadataExt;
    let metadata = std::fs::metadata(path)?;
    Ok(FileIdentity {
        device: metadata.dev(),
        file: u128::from(metadata.ino()),
    })
}

/// Follows symbolic links and junctions, like `std::fs::metadata`.
#[cfg(windows)]
pub fn identity(path: &Path) -> io::Result<FileIdentity> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;

    // Directories can only be opened with backup semantics; no access right is needed to read
    // the ID.
    let file = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    identity_from_file(&file)
}

#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn identity_from_file(file: &std::fs::File) -> io::Result<FileIdentity> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ID_INFO, FileIdInfo, GetFileInformationByHandle,
        GetFileInformationByHandleEx,
    };

    let mut info = FILE_ID_INFO {
        VolumeSerialNumber: 0,
        FileId: windows_sys::Win32::Storage::FileSystem::FILE_ID_128 {
            Identifier: [0; 16],
        },
    };
    // SAFETY: the handle is open for the duration of the call and `info` is a correctly sized
    // FILE_ID_INFO that the call fills in.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&raw mut info).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    };
    if ok != 0 {
        return Ok(FileIdentity {
            device: info.VolumeSerialNumber,
            file: u128::from_le_bytes(info.FileId.Identifier),
        });
    }
    // FAT32, exFAT (camera cards) and some SMB servers do not answer FileIdInfo; the older call
    // gives a 64-bit file index there. A volume answers one way or the other every time, so
    // identities on it stay comparable.
    // SAFETY: an all-zero BY_HANDLE_FILE_INFORMATION is valid (integers and FILETIMEs), and the
    // call fills it in while the handle is open.
    let mut basic: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut basic) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(FileIdentity {
        device: u64::from(basic.dwVolumeSerialNumber),
        file: (u128::from(basic.nFileIndexHigh) << 32) | u128::from(basic.nFileIndexLow),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modification_times_round_trip_on_either_side_of_the_epoch() {
        use std::time::{Duration, UNIX_EPOCH};
        let elapsed = Duration::new(123, 456_700);
        let after = UNIX_EPOCH + elapsed;
        let before = UNIX_EPOCH - elapsed;
        for (modified, expected) in [
            (after, serde_json::to_value(after).unwrap()),
            (
                before,
                serde_json::json!({"secs_before_epoch": 123, "nanos_before_epoch": 456700}),
            ),
        ] {
            let stamp = SourceStamp {
                identity: FileIdentity { device: 1, file: 2 },
                size: 3,
                modified,
            };
            let json = serde_json::to_value(stamp).unwrap();
            assert_eq!(json["modified"], expected);
            assert_eq!(serde_json::from_value::<SourceStamp>(json).unwrap(), stamp);
        }
    }

    #[test]
    fn same_file_through_different_paths_has_one_identity() {
        let dir = crate::test_support::TestDir::new();
        let file = dir.write("a/one.jpg");
        let other = dir.write("a/two.jpg");
        let via_dotdot = dir.path().join("a/../a/one.jpg");
        assert_eq!(identity(&file).unwrap(), identity(&via_dotdot).unwrap());
        assert_ne!(identity(&file).unwrap(), identity(&other).unwrap());
        assert_ne!(
            identity(&file).unwrap(),
            identity(&dir.path().join("a")).unwrap()
        );
        assert_eq!(
            identity(&dir.path().join("missing")).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }

    #[test]
    fn a_file_read_in_pieces_has_the_digest_of_its_bytes() {
        let dir = crate::test_support::TestDir::new();
        let path = dir.path().join("clip.mp4");
        let bytes: Vec<u8> = (0..(3 << 20) + 17).map(|i| (i * 7 % 251) as u8).collect();
        std::fs::write(&path, &bytes).unwrap();
        let cancel = CancelToken::new();
        assert_eq!(file_digest(&path, &cancel).unwrap(), content_digest(&bytes));
        cancel.cancel();
        assert_eq!(
            file_digest(&path, &cancel).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
    }

    #[test]
    fn hard_links_share_an_identity() {
        let dir = crate::test_support::TestDir::new();
        let file = dir.write("photo.jpg");
        let link = dir.path().join("linked.jpg");
        std::fs::hard_link(&file, &link).unwrap();
        assert_eq!(identity(&file).unwrap(), identity(&link).unwrap());
    }
}
