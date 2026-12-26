//! The bundle CEF wants on a Mac.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{Error, KEPT, PROGRAMS};

pub(super) const FRAMEWORK: &str = "Chromium Embedded Framework.framework";

const ENTITLEMENTS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>com.apple.security.cs.allow-jit</key><true/>
<key>com.apple.security.cs.allow-unsigned-executable-memory</key><true/>
<key>com.apple.security.cs.disable-library-validation</key><true/>
</dict></plist>
"#;

pub(super) fn engine_dir(version: &Path) -> PathBuf {
    version.join("Engine.app")
}

/// Where the archive is unpacked.
pub(super) fn contents(app: &Path) -> PathBuf {
    app.join("Contents")
}

pub(super) fn installed_in(app: &Path) -> Option<PathBuf> {
    let whole = app.join("Contents/Frameworks").join(FRAMEWORK).is_dir();
    whole.then(|| app.join("Contents/MacOS").join(PROGRAMS[0]))
}

/// Where an entry goes: the folder of the bundle's `Contents`, and the path in it. `None`: it is not kept.
pub(super) fn kept(path: &Path) -> Option<(&'static str, PathBuf)> {
    let mut parts = path.components();
    parts.next()?;
    let rest = parts.as_path();
    if KEPT.iter().any(|k| rest == Path::new(k)) {
        // Beside the frameworks they would be taken for code, and the bundle could not be signed.
        return Some(("Resources", rest.to_path_buf()));
    }
    let below = rest.strip_prefix("Release").ok()?;
    below
        .starts_with(FRAMEWORK)
        .then(|| ("Frameworks", below.to_path_buf()))
}

fn sign(app: &Path, what: &Path) -> Result<(), Error> {
    let entitlements = app.with_file_name("entitlements.plist");
    fs::write(&entitlements, ENTITLEMENTS)?;
    let out = Command::new("/usr/bin/codesign")
        .args([
            "--force",
            "--sign",
            "-",
            "--options",
            "runtime",
            "--entitlements",
        ])
        .arg(&entitlements)
        .arg(what)
        .output()?;
    if out.status.success() {
        Ok(())
    } else {
        Err(Error::Sign(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ))
    }
}

/// The bundle CEF wants: the program, the framework and five helpers, signed ad hoc with the hardened runtime, inside out.
pub(super) fn assemble(app: &Path, programs: &Path) -> Result<(), Error> {
    let framework = app.join("Contents/Frameworks").join(FRAMEWORK);
    for library in fs::read_dir(framework.join("Libraries"))
        .into_iter()
        .flatten()
        .flatten()
    {
        if library.path().extension().is_some_and(|e| e == "dylib") {
            sign(app, &library.path())?;
        }
    }
    sign(app, &framework)?;
    put_programs(app, programs)
}

/// The two programs, under each name CEF wants, and the signatures that hold them.
pub(super) fn put_programs(app: &Path, programs: &Path) -> Result<(), Error> {
    if PROGRAMS.iter().any(|p| !programs.join(p).is_file()) {
        return Err(Error::NoPrograms);
    }
    let bundle = |contents: &Path, source: &str, name: &str, id: &str| -> Result<(), Error> {
        let to = contents.join("MacOS").join(name);
        fs::create_dir_all(contents.join("MacOS"))?;
        // A new file: one that is running keeps the old.
        let _ = fs::remove_file(&to);
        fs::copy(programs.join(source), &to)?;
        fs::write(
            contents.join("Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>{name}</string><key>CFBundleIdentifier</key><string>{id}</string><key>CFBundlePackageType</key><string>APPL</string><key>LSUIElement</key><true/></dict></plist>"#
            ),
        )?;
        Ok(())
    };
    let contents = app.join("Contents");
    bundle(&contents, PROGRAMS[0], PROGRAMS[0], "dev.moe.engine")?;
    for kind in ["", " (GPU)", " (Renderer)", " (Plugin)", " (Alerts)"] {
        let name = format!("{} Helper{kind}", PROGRAMS[0]);
        let helper = contents.join("Frameworks").join(format!("{name}.app"));
        bundle(
            &helper.join("Contents"),
            PROGRAMS[1],
            &name,
            "dev.moe.engine.helper",
        )?;
        sign(app, &helper)?;
    }
    sign(app, app)
}
