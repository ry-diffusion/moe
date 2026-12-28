//! What `view_save` takes from an agent. The agent is not trusted: every picture passes the path rule of `present_files`
//! ([`crate::present::check`]) and the limits below, and is read here, so the View outlives the folder it came from.

use std::collections::HashSet;
use std::io::Read as _;
use std::path::Path;

use serde_json::Value;

use crate::present::{PresentError, check, image_mime};
use crate::{Img, ViewStep};

pub const MAX_STEPS: usize = 200;
/// The blob limit (ADR 0102).
pub const MAX_PICTURE: u64 = 8 * 1024 * 1024;
/// All the pictures of one View; the same picture twice is counted once, as it is stored once.
pub const MAX_TOTAL: u64 = 50 * 1024 * 1024;
const TITLE_CHARS: usize = 120;
const LABEL_CHARS: usize = 200;
/// Of what went wrong: an expected and a received value, and not the page.
const WHY_CHARS: usize = 1000;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ViewError {
    #[error("title is required")]
    NoTitle,
    #[error("steps is required: a list of 1 to {MAX_STEPS} steps")]
    NoSteps,
    #[error("too many steps: {0} given, at most {MAX_STEPS}")]
    TooManySteps(usize),
    #[error("step {0}: label is required")]
    NoLabel(usize),
    #[error("step {0}: ok must be true or false, or left out")]
    Ok(usize),
    #[error("step {step}: {why}")]
    Path { step: usize, why: PresentError },
    #[error("step {step}: {path}: a picture must be png, jpg, gif, webp or svg")]
    NotAPicture { step: usize, path: String },
    #[error("step {step}: {path}: the picture cannot be read ({why})")]
    Unreadable { step: usize, path: String, why: String },
    #[error("step {step}: {path}: larger than the {MAX_PICTURE} byte limit of a picture")]
    PictureTooLarge { step: usize, path: String },
    #[error("step {0}: the pictures are over the {MAX_TOTAL} byte limit of a View; save fewer or smaller ones")]
    TooLarge(usize),
}

#[derive(Debug)]
pub struct Recorded {
    pub title: String,
    pub steps: Vec<ViewStep>,
}

fn words(v: &Value, most: usize) -> String {
    v.as_str().unwrap_or_default().trim().chars().take(most).collect()
}

/// Reads the arguments of one call; one bad step refuses the whole call. `root` is the session's folder.
pub fn read(root: &Path, args: &Value) -> Result<Recorded, ViewError> {
    let title = words(&args["title"], TITLE_CHARS);
    if title.is_empty() {
        return Err(ViewError::NoTitle);
    }
    let given = args["steps"].as_array().filter(|s| !s.is_empty()).ok_or(ViewError::NoSteps)?;
    if given.len() > MAX_STEPS {
        return Err(ViewError::TooManySteps(given.len()));
    }
    let (mut total, mut seen) = (0, HashSet::new());
    let mut steps = Vec::with_capacity(given.len());
    for (n, s) in given.iter().enumerate() {
        let step = n + 1;
        let label = words(&s["label"], LABEL_CHARS);
        if label.is_empty() {
            return Err(ViewError::NoLabel(step));
        }
        let ok = match &s["ok"] {
            Value::Null => None,
            v => Some(v.as_bool().ok_or(ViewError::Ok(step))?),
        };
        let picture = match s["picture"].as_str() {
            Some(path) => {
                let img = picture(root, step, path)?;
                if seen.insert(img.sha256().to_string()) {
                    total += img.bytes.len() as u64;
                }
                if total > MAX_TOTAL {
                    return Err(ViewError::TooLarge(step));
                }
                Some(img)
            }
            None => None,
        };
        let ms = s["ms"].as_u64().and_then(|ms| u32::try_from(ms).ok());
        steps.push(ViewStep { label, picture, ok, why: words(&s["why"], WHY_CHARS), at: words(&s["at"], LABEL_CHARS), ms });
    }
    Ok(Recorded { title, steps })
}

fn picture(root: &Path, step: usize, path: &str) -> Result<Img, ViewError> {
    let (real, _) = check(root, path).map_err(|why| ViewError::Path { step, why })?;
    let mime = image_mime(&real.to_string_lossy()).ok_or_else(|| ViewError::NotAPicture { step, path: path.into() })?;
    let mut bytes = Vec::new();
    // Bounded by the read itself: the file can grow after the check.
    std::fs::File::open(&real)
        .and_then(|f| f.take(MAX_PICTURE + 1).read_to_end(&mut bytes))
        .map_err(|e| ViewError::Unreadable { step, path: path.into(), why: e.kind().to_string() })?;
    if bytes.len() as u64 > MAX_PICTURE {
        return Err(ViewError::PictureTooLarge { step, path: path.into() });
    }
    if bytes.is_empty() {
        return Err(ViewError::Unreadable { step, path: path.into(), why: "the file is empty".into() });
    }
    Ok(Img::new(mime, bytes))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{Item, Transcript};

    fn dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("moe-view-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn one(picture: &str) -> Value {
        json!({"title": "t", "steps": [{"label": "l", "picture": picture}]})
    }

    #[test]
    fn view_reads_the_steps_and_the_pictures() {
        let root = dir("ok");
        std::fs::write(root.join("a.png"), b"px").unwrap();
        let got = read(&root, &json!({"title": " Login ", "steps": [
            {"label": "open", "picture": "a.png", "ok": true}, {"label": "x".repeat(900), "ok": false}, {"label": "wait"}]})).unwrap();
        assert_eq!((got.title.as_str(), got.steps.len()), ("Login", 3));
        assert_eq!(got.steps[0].picture.as_ref().map(|p| (&*p.bytes, p.mime.as_str())), Some((&b"px"[..], "image/png")));
        assert_eq!((got.steps[0].ok, got.steps[1].ok, got.steps[2].ok), (Some(true), Some(false), None));
        assert_eq!(got.steps[1].label.len(), LABEL_CHARS);
    }

    #[test]
    fn view_refuses_a_path_the_session_may_not_show() {
        let (root, other) = (dir("root"), dir("other"));
        std::fs::write(other.join("s.png"), b"x").unwrap();
        std::fs::write(root.join("n.txt"), b"x").unwrap();
        for path in [other.join("s.png").display().to_string(), "../s.png".into()] {
            assert!(matches!(read(&root, &one(&path)), Err(ViewError::Path { step: 1, .. })), "{path}");
        }
        assert!(matches!(read(&root, &one("n.txt")), Err(ViewError::NotAPicture { .. })));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(other.join("s.png"), root.join("leak.png")).unwrap();
            assert!(matches!(read(&root, &one("leak.png")), Err(ViewError::Path { .. })));
        }
    }

    #[test]
    fn view_limits_of_steps_and_of_bytes() {
        let root = dir("limits");
        let steps = |n: usize| json!({"title": "t", "steps": vec![json!({"label": "l"}); n]});
        assert!(read(&root, &steps(MAX_STEPS)).is_ok());
        assert_eq!(read(&root, &steps(MAX_STEPS + 1)).unwrap_err(), ViewError::TooManySteps(MAX_STEPS + 1));
        assert_eq!(read(&root, &steps(0)).unwrap_err(), ViewError::NoSteps);
        assert_eq!(read(&root, &json!({"steps": []})).unwrap_err(), ViewError::NoTitle);
        // Seven pictures of 8 MiB are over 50 MB; the same one seven times is not.
        let mut all = Vec::new();
        for n in 0..7u8 {
            let path = root.join(format!("{n}.png"));
            let mut bytes = vec![0; MAX_PICTURE as usize];
            bytes[0] = n;
            std::fs::write(&path, bytes).unwrap();
            all.push(json!({"label": "l", "picture": format!("{n}.png")}));
        }
        assert_eq!(read(&root, &json!({"title": "t", "steps": all})).unwrap_err(), ViewError::TooLarge(7));
        assert!(read(&root, &json!({"title": "t", "steps": vec![all[0].clone(); 7]})).is_ok());
        std::fs::File::create(root.join("big.png")).unwrap().set_len(MAX_PICTURE + 1).unwrap();
        assert!(matches!(read(&root, &one("big.png")), Err(ViewError::PictureTooLarge { .. })));
    }

    #[test]
    fn view_item_names_its_pictures_by_hash_and_gets_them_back() {
        let root = dir("item");
        std::fs::write(root.join("a.png"), b"px").unwrap();
        let steps = read(&root, &one("a.png")).unwrap().steps;
        let hash = steps[0].picture.as_ref().unwrap().sha256().to_string();
        let mut t = Transcript::default();
        t.items.push(Item::View { title: "t".into(), by: "Claude Code".into(), at: 1, steps });
        assert_eq!(t.images().len(), 1, "the store writes it");
        let saved = serde_json::to_string(&t).unwrap();
        assert!(saved.contains(&hash), "the GC finds it");
        let mut back: Transcript = serde_json::from_str(&saved).unwrap();
        assert_eq!(back.unresolved_hashes(), std::slice::from_ref(&hash));
        back.resolve_images(|_| Some(b"px".to_vec()));
        assert!(back.picture(&hash).is_some());
    }
}
