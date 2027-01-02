//! The package of a move: one file with a list, then the parts of the list. Who reads it takes it as data from outside: nothing in it is
//! used before its size and its sha256 are what the list says, and no name in it is ever a path.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::{Question, Refused};

const MAGIC: &[u8; 8] = b"MOEMOVE1";
const LIST_MAX: u64 = 16 * 1024 * 1024;
const PARTS_MAX: usize = 20_000;
/// The one part that is read whole into memory, besides the pictures.
pub(super) const TALK_MAX: u64 = 1024 * 1024 * 1024;
const PICTURE_MAX: u64 = 256 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Talk,
    Picture,
    Upload,
    Engine,
    Code,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Part {
    pub kind: Kind,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub mime: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Code {
    /// The commit the folder stands on, and the one with what was not committed over it.
    pub head: String,
    pub commit: String,
    pub tree: String,
    pub branch: Option<String>,
    /// The folder of the conversation inside the repository, with `/`.
    pub inside: String,
    /// What its files take on the disk.
    pub bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct About {
    pub id: String,
    /// The one Host it is for.
    pub to: String,
    pub key: String,
    pub repository: String,
    pub engine: String,
    /// The id of the conversation in its engine, when its file goes.
    pub token: Option<String>,
    pub asked: Option<Question>,
    pub answer: Option<bool>,
    /// The sha256 of the two proofs.
    pub close: String,
    pub undo: String,
    /// Given back by who opened the package.
    pub receipt: String,
    pub code: Code,
    /// What stays behind, by name.
    pub stays: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct List {
    about: About,
    parts: Vec<Part>,
}

/// Where the bytes of a part come from.
pub(super) enum Source {
    Bytes(Vec<u8>),
    File(PathBuf),
    /// A picture of the store.
    Picture(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sealed {
    pub size: u64,
    pub sha256: String,
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |s, b| s + &format!("{b:02x}"))
}

pub(super) fn is_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

struct Hashing<W> {
    to: W,
    sha: Sha256,
    size: u64,
}

impl<W: Write> Hashing<W> {
    fn new(to: W) -> Self {
        Self { to, sha: Sha256::new(), size: 0 }
    }

    fn done(self) -> (W, u64, String) {
        (self.to, self.size, hex(&self.sha.finalize()))
    }
}

impl<W: Write> Write for Hashing<W> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let n = self.to.write(b)?;
        self.sha.update(&b[..n]);
        self.size += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}

/// The size and the sha256 of all of `r`.
pub(super) fn measure(r: &mut impl Read) -> io::Result<(u64, String)> {
    let mut h = Hashing::new(io::sink());
    io::copy(r, &mut h)?;
    let (_, size, sha) = h.done();
    Ok((size, sha))
}

/// A folder only its owner enters.
pub(super) fn private_dir(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    std::fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
}

/// A file only its owner reads, never over one that exists.
pub(super) fn private_file(at: &Path) -> io::Result<File> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(at)
}

fn open(source: &Source) -> io::Result<Box<dyn Read + '_>> {
    Ok(match source {
        Source::Bytes(b) => Box::new(b.as_slice()),
        Source::File(p) => Box::new(BufReader::new(File::open(p)?)),
        Source::Picture(hash) => {
            let bytes = crate::store::read("picture of a move", |db| db.get_blob(hash)).flatten();
            Box::new(io::Cursor::new(bytes.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "a picture is gone"))?))
        }
    })
}

/// Writes the package at `at`. It has that name only when all of it is on the disk.
pub(super) fn seal(at: &Path, about: About, sources: &[(Kind, String, String, Source)]) -> io::Result<Sealed> {
    let mut parts = Vec::with_capacity(sources.len());
    for (kind, name, mime, source) in sources {
        let (size, sha256) = measure(&mut open(source)?)?;
        parts.push(Part { kind: *kind, name: name.clone(), mime: mime.clone(), size, sha256 });
    }
    let list = serde_json::to_vec(&List { about, parts: parts.clone() })?;
    if list.len() as u64 > LIST_MAX || parts.len() > PARTS_MAX {
        return Err(io::Error::other("the conversation has too many parts"));
    }
    let half = half_of(at);
    match std::fs::remove_file(&half) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut out = Hashing::new(BufWriter::new(private_file(&half)?));
    out.write_all(MAGIC)?;
    out.write_all(&(list.len() as u64).to_le_bytes())?;
    out.write_all(&list)?;
    for (part, (_, _, _, source)) in parts.iter().zip(sources) {
        let mut one = Hashing::new(&mut out);
        io::copy(&mut open(source)?, &mut one)?;
        let (_, size, sha) = one.done();
        if (size, &sha) != (part.size, &part.sha256) {
            return Err(io::Error::other("a file changed while it was packed"));
        }
    }
    let (file, size, sha256) = out.done();
    file.into_inner().map_err(io::IntoInnerError::into_error)?.sync_all()?;
    std::fs::rename(&half, at)?;
    Ok(Sealed { size, sha256 })
}

pub(super) fn half_of(at: &Path) -> PathBuf {
    let mut name = at.as_os_str().to_owned();
    name.push(".part");
    name.into()
}

/// A package whose every part is as its list says.
pub(super) struct Package {
    file: File,
    pub about: About,
    /// Each part, and where it begins.
    pub parts: Vec<(Part, u64)>,
}

fn bad(why: &str) -> Refused {
    Refused::Package(why.to_string())
}

fn io_bad(e: io::Error) -> Refused {
    Refused::Failed(format!("the package could not be read: {e}"))
}

impl Package {
    /// Opens the one at `at`, which has to be `is`. Nothing is written.
    pub fn open(at: &Path, is: &Sealed) -> Result<Self, Refused> {
        let meta = std::fs::symlink_metadata(at).map_err(io_bad)?;
        if !meta.is_file() {
            return Err(bad("it is not a file"));
        }
        let mut file = File::open(at).map_err(io_bad)?;
        // Cut, or still coming.
        if file.metadata().map_err(io_bad)?.len() != is.size {
            return Err(bad("its size is another"));
        }
        if measure(&mut file).map_err(io_bad)? != (is.size, is.sha256.clone()) {
            return Err(bad("its sha256 is another"));
        }
        file.seek(SeekFrom::Start(0)).map_err(io_bad)?;
        let mut head = [0u8; 16];
        file.read_exact(&mut head).map_err(|_| bad("it has no beginning"))?;
        let (magic, len) = head.split_at(8);
        if magic != MAGIC {
            return Err(bad("it is of another kind"));
        }
        let len = u64::from_le_bytes(len.try_into().map_err(|_| bad("it has no list"))?);
        if len > LIST_MAX || len > is.size - 16 {
            return Err(bad("its list does not fit"));
        }
        let mut list = vec![0; usize::try_from(len).map_err(|_| bad("its list does not fit"))?];
        file.read_exact(&mut list).map_err(io_bad)?;
        let List { about, parts } = serde_json::from_slice(&list).map_err(|_| bad("its list does not read"))?;
        check(&parts)?;
        let mut at = 16 + len;
        let mut placed = Vec::with_capacity(parts.len());
        for part in parts {
            let end = at.checked_add(part.size).filter(|end| *end <= is.size).ok_or_else(|| bad("a part is bigger than it"))?;
            placed.push((part, at));
            at = end;
        }
        if at != is.size {
            return Err(bad("it has more than its list"));
        }
        let mut package = Self { file, about, parts: placed };
        for i in 0..package.parts.len() {
            package.copy(i, &mut io::sink())?;
        }
        Ok(package)
    }

    pub fn find(&self, kind: Kind) -> Option<usize> {
        self.parts.iter().position(|(p, _)| p.kind == kind)
    }

    /// The bytes of part `i` to `to`, with their sha256 looked at once more.
    pub fn copy(&mut self, i: usize, to: &mut impl Write) -> Result<(), Refused> {
        let (part, at) = self.parts[i].clone();
        self.file.seek(SeekFrom::Start(at)).map_err(io_bad)?;
        let mut out = Hashing::new(to);
        io::copy(&mut BufReader::new(&self.file).take(part.size), &mut out).map_err(|e| Refused::Failed(format!("a part was not written: {e}")))?;
        let (_, size, sha) = out.done();
        if (size, sha) != (part.size, part.sha256) {
            return Err(bad("a part is not what the list says"));
        }
        Ok(())
    }

    pub fn bytes(&mut self, i: usize) -> Result<Vec<u8>, Refused> {
        let mut out = vec![];
        self.copy(i, &mut out)?;
        Ok(out)
    }
}

/// The kinds, how many of each, and the names.
fn check(parts: &[Part]) -> Result<(), Refused> {
    if parts.len() > PARTS_MAX {
        return Err(bad("it has too many parts"));
    }
    let many = |k: Kind| parts.iter().filter(|p| p.kind == k).count();
    if many(Kind::Talk) != 1 || many(Kind::Code) != 1 || many(Kind::Engine) > 1 {
        return Err(bad("a part is missing, or is there twice"));
    }
    let mut seen = std::collections::HashSet::new();
    for p in parts {
        let fits = match p.kind {
            Kind::Talk => p.name.is_empty() && p.size <= TALK_MAX,
            Kind::Code => p.name.is_empty(),
            // Looked at by the engine it is of.
            Kind::Engine => p.name.len() <= 300,
            Kind::Picture => is_hex(&p.name, 64) && p.name == p.sha256 && p.size <= PICTURE_MAX && p.mime.len() <= 127 && p.mime.bytes().all(|b| b.is_ascii_graphic()),
            Kind::Upload => plain_name(&p.name),
        };
        // Two names that differ only in case are one file on some disks.
        if !fits || !is_hex(&p.sha256, 64) || !seen.insert((p.kind, p.name.to_lowercase())) {
            return Err(bad("a part has a name or a size that no part has"));
        }
    }
    Ok(())
}

/// The name of one file, of no folder.
pub(super) fn plain_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 255 && !matches!(name, "." | "..") && !name.contains(['/', '\\', ':']) && !name.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn about() -> About {
        About { id: "a".repeat(32), to: "there".into(), ..About::default() }
    }

    fn parts(names: &[(Kind, &str, &str)]) -> Vec<(Kind, String, String, Source)> {
        names.iter().map(|(k, n, b)| (*k, (*n).to_string(), String::new(), Source::Bytes(b.as_bytes().to_vec()))).collect()
    }

    const PLAIN: [(Kind, &str, &str); 3] = [(Kind::Talk, "", "{}"), (Kind::Code, "", "the code"), (Kind::Upload, "1-door.txt", "blue")];

    /// A package with a list of our making, as somebody who means harm writes it.
    fn forged(at: &Path, list: &[u8], rest: &[u8]) -> Sealed {
        let all = [MAGIC.as_slice(), &(list.len() as u64).to_le_bytes(), list, rest].concat();
        std::fs::write(at, &all).unwrap();
        let (size, sha256) = measure(&mut all.as_slice()).unwrap();
        Sealed { size, sha256 }
    }

    #[test]
    fn what_is_sealed_opens_whole_and_only_its_owner_reads_it() {
        let dir = moe_tmp::TempPath::dir("moe-1610-seal");
        let at = dir.join("x.out");
        std::fs::write(half_of(&at), "half of an earlier one").unwrap();
        let is = seal(&at, about(), &parts(&PLAIN)).unwrap();
        assert!(!half_of(&at).exists());
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&at).unwrap().permissions()) & 0o777, 0o600);
        let mut p = Package::open(&at, &is).unwrap();
        assert_eq!(p.about, about());
        let code = p.find(Kind::Code).unwrap();
        assert_eq!(p.bytes(code).unwrap(), b"the code");
        assert_eq!(p.find(Kind::Engine), None);
    }

    #[test]
    fn one_cut_or_changed_is_refused() {
        let dir = moe_tmp::TempPath::dir("moe-1610-cut");
        let at = dir.join("x.out");
        let is = seal(&at, about(), &parts(&PLAIN)).unwrap();
        let whole = std::fs::read(&at).unwrap();
        for n in [0, 7, 15, 40, whole.len() - 1] {
            std::fs::write(&at, &whole[..n]).unwrap();
            assert!(matches!(Package::open(&at, &is), Err(Refused::Package(_))), "cut at {n}");
            // And when who cut it says so.
            let (size, sha256) = measure(&mut &whole[..n]).unwrap();
            assert!(matches!(Package::open(&at, &Sealed { size, sha256 }), Err(Refused::Package(_))), "cut at {n}, and said");
        }
        for n in [0, 8, 20, whole.len() - 1] {
            let mut other = whole.clone();
            other[n] ^= 1;
            std::fs::write(&at, &other).unwrap();
            assert!(matches!(Package::open(&at, &is), Err(Refused::Package(_))), "changed at {n}");
        }
        // Changed in a part, with the sha256 of the whole made again.
        let mut other = whole.clone();
        *other.last_mut().unwrap() ^= 1;
        std::fs::write(&at, &other).unwrap();
        let (size, sha256) = measure(&mut other.as_slice()).unwrap();
        assert!(matches!(Package::open(&at, &Sealed { size, sha256 }), Err(Refused::Package(_))));
        std::fs::write(&at, &whole).unwrap();
        assert!(Package::open(&at, &is).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_the_place_of_the_package_is_not_followed() {
        let dir = moe_tmp::TempPath::dir("moe-1610-link");
        let is = seal(&dir.join("x.out"), about(), &parts(&PLAIN)).unwrap();
        std::os::unix::fs::symlink(dir.join("x.out"), dir.join("y.in")).unwrap();
        assert!(matches!(Package::open(&dir.join("y.in"), &is), Err(Refused::Package(_))));
    }

    #[test]
    fn a_name_that_could_be_a_path_is_refused() {
        let dir = moe_tmp::TempPath::dir("moe-1610-names");
        let at = dir.join("x.in");
        for name in ["../../outside", "/etc/outside", "..", ".", "", "a/b", "a\\b", "c:x", "a\nb", "a\0b"] {
            let mut list = PLAIN.to_vec();
            list[2].1 = name;
            let is = seal(&at, about(), &parts(&list)).unwrap();
            assert!(matches!(Package::open(&at, &is), Err(Refused::Package(_))), "{name:?}");
        }
        for list in [
            vec![PLAIN[0]],
            vec![PLAIN[0], PLAIN[1], PLAIN[1]],
            vec![PLAIN[0], PLAIN[1], PLAIN[2], (Kind::Upload, "1-DOOR.txt", "red")],
            vec![PLAIN[0], PLAIN[1], (Kind::Picture, "door.png", "x")],
            vec![(Kind::Talk, "named", "{}"), PLAIN[1]],
        ] {
            let is = seal(&at, about(), &parts(&list)).unwrap();
            assert!(matches!(Package::open(&at, &is), Err(Refused::Package(_))), "{list:?}");
        }
    }

    #[test]
    fn a_list_that_lies_about_sizes_is_refused() {
        let dir = moe_tmp::TempPath::dir("moe-1610-lies");
        let at = dir.join("x.in");
        let sha = measure(&mut b"{}".as_slice()).unwrap().1;
        let part = |kind: Kind, size: u64| Part { kind, name: String::new(), mime: String::new(), size, sha256: sha.clone() };
        for (sizes, rest) in [((2, 2), "{}"), ((2, u64::MAX), "{}{}"), ((u64::MAX, 2), "{}{}"), ((2, 2), "{}{}more")] {
            let list = List { about: about(), parts: vec![part(Kind::Talk, sizes.0), part(Kind::Code, sizes.1)] };
            let is = forged(&at, &serde_json::to_vec(&list).unwrap(), rest.as_bytes());
            assert!(matches!(Package::open(&at, &is), Err(Refused::Package(_))), "{sizes:?} {rest}");
        }
        let is = forged(&at, b"not a list", b"");
        assert!(matches!(Package::open(&at, &is), Err(Refused::Package(_))));
        let mut huge = [MAGIC.as_slice(), &u64::MAX.to_le_bytes()].concat();
        huge.extend([0; 8]);
        std::fs::write(&at, &huge).unwrap();
        let (size, sha256) = measure(&mut huge.as_slice()).unwrap();
        assert!(matches!(Package::open(&at, &Sealed { size, sha256 }), Err(Refused::Package(_))));
    }
}
