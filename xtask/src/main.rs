//! Project tasks: `cargo xtask <task>`.
//!
//! - `check-deps`  fail if a UI-free crate depends on GPUI
//! - `bundle`      build a release `Nugget.app` in `dist/` (macOS)
//! - `dmg`         build the app, then `dist/Nugget-<version>-<arch>.dmg` (macOS)
//! - `icon`        write `dist/Nugget.icns` from the app icon SVG (any OS)
//! - `fonts-catalogue`  write `dist/fonts.json` from the Google Fonts API
//!
//! `fonts-catalogue` takes `--out <path>` and reads `GOOGLE_FONTS_API_KEY`
//! from the environment or a `.env` file at the repository root.
//!
//! `bundle` and `dmg` take:
//!
//! - `--universal`        one app for Apple silicon and Intel (needs both
//!                        targets: `rustup target add aarch64-apple-darwin
//!                        x86_64-apple-darwin`)
//! - `--target <triple>`  build for one target
//! - `--version <x.y.z>`  version shown in Finder (default: the workspace's)
//!
//! Signing is optional. With `NUGGET_SIGN_IDENTITY` set (for example
//! "Developer ID Application: Name (TEAMID)") the app and disk image are
//! signed with the hardened runtime; otherwise the app is signed ad hoc, which
//! runs locally but shows a Gatekeeper warning when downloaded. With
//! `APPLE_ID`, `APPLE_TEAM_ID` and `APPLE_APP_PASSWORD` also set, `dmg`
//! notarizes and staples the disk image.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

mod fonts_catalogue;

/// Crates that must never depend on the UI toolkit.
const UI_FREE: [&str; 6] = [
    "nugget-doc",
    "nugget-core",
    "nugget-ai",
    "nugget-export",
    "nugget-research",
    "nugget-platform",
];

const APP_NAME: &str = "Nugget";
const BUNDLE_ID: &str = "com.nugget.app";
const MIN_MACOS: &str = "13.0";
const ICON_SVG: &str = "apps/nugget/src/images/logos/nugget-app-icon.svg";
const UNIVERSAL: [&str; 2] = ["aarch64-apple-darwin", "x86_64-apple-darwin"];

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let task = args.next().unwrap_or_default();
    let rest: Vec<String> = args.collect();
    match task.as_str() {
        "check-deps" => check_deps(),
        "bundle" => bundle(&Options::parse(&rest)?).map(|_| ()),
        "dmg" => dmg(&Options::parse(&rest)?),
        "icon" => {
            let path = root().join("dist").join(format!("{APP_NAME}.icns"));
            write_icns(&path)?;
            println!("Wrote {}", path.display());
            Ok(())
        }
        "fonts-catalogue" => {
            let out = fonts_catalogue_out(&rest)?;
            fonts_catalogue::build(&root(), &out)
        }
        _ => {
            eprintln!(
                "usage: cargo xtask <check-deps|bundle|dmg|icon|fonts-catalogue> [--out <path>] [--universal] [--target <triple>] [--version <x.y.z>]"
            );
            Ok(())
        }
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

fn check_deps() -> Result<()> {
    let mut failed = false;
    for krate in UI_FREE {
        let output = Command::new("cargo")
            .args(["tree", "-p", krate, "-e", "normal", "--prefix", "none"])
            .current_dir(root())
            .output()
            .context("running cargo tree")?;
        let tree = String::from_utf8_lossy(&output.stdout);
        if tree.lines().any(|l| l.starts_with("gpui")) {
            eprintln!("✗ {krate} depends on GPUI");
            failed = true;
        } else {
            println!("✓ {krate} is UI-free");
        }
    }
    if failed {
        bail!("dependency rules broken");
    }
    Ok(())
}

fn fonts_catalogue_out(args: &[String]) -> Result<PathBuf> {
    let mut out = root().join("dist").join("fonts.json");
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--out" => {
                let path = iter.next().context("--out needs a path")?;
                out = PathBuf::from(path);
            }
            other => bail!("unknown option {other}"),
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- options

#[derive(Debug, Default, PartialEq)]
struct Options {
    targets: Vec<String>,
    version: String,
}

impl Options {
    fn parse(args: &[String]) -> Result<Self> {
        let mut options = Options {
            targets: Vec::new(),
            version: env!("CARGO_PKG_VERSION").to_string(),
        };
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--universal" => options.targets = UNIVERSAL.map(String::from).to_vec(),
                "--target" => {
                    let target = iter.next().context("--target needs a target triple")?;
                    options.targets = vec![target.clone()];
                }
                "--version" => {
                    let version = iter.next().context("--version needs a version")?;
                    // Tags are usually "v1.2.3"; Finder wants "1.2.3".
                    options.version = version.trim_start_matches('v').to_string();
                }
                other => bail!("unknown option {other}"),
            }
        }
        Ok(options)
    }

    /// "universal", "arm64", "x86_64", or the host's architecture.
    fn arch_label(&self) -> &str {
        match self.targets.as_slice() {
            [] => match std::env::consts::ARCH {
                "aarch64" => "arm64",
                other => other,
            },
            [one] if one.starts_with("aarch64") => "arm64",
            [one] if one.starts_with("x86_64") => "x86_64",
            [one] => one.as_str(),
            _ => "universal",
        }
    }
}

// ----------------------------------------------------------------- bundle

fn require_macos(task: &str) -> Result<()> {
    if !cfg!(target_os = "macos") {
        bail!("`cargo xtask {task}` runs on macOS (it needs codesign and hdiutil)");
    }
    Ok(())
}

fn run(command: &mut Command) -> Result<()> {
    let shown = format!("{command:?}");
    let status = command
        .status()
        .with_context(|| format!("couldn't run {shown}"))?;
    if !status.success() {
        bail!("{shown} failed");
    }
    Ok(())
}

fn target_dir(root: &Path) -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"))
}

/// Builds the release binary (one per target) and returns its path; for
/// several targets, the binaries are merged with `lipo`.
fn build_binary(root: &Path, options: &Options) -> Result<PathBuf> {
    let targets = &options.targets;
    if targets.is_empty() {
        run(Command::new("cargo")
            .args(["build", "--release", "-p", "nugget"])
            .current_dir(root))?;
        return Ok(target_dir(root).join("release/nugget"));
    }
    let mut built = Vec::new();
    for target in targets {
        run(Command::new("cargo")
            .args(["build", "--release", "-p", "nugget", "--target", target])
            .current_dir(root))?;
        built.push(target_dir(root).join(target).join("release/nugget"));
    }
    if built.len() == 1 {
        return Ok(built.remove(0));
    }
    let merged = target_dir(root).join("universal/release/nugget");
    fs::create_dir_all(merged.parent().context("no parent")?)?;
    run(Command::new("lipo")
        .arg("-create")
        .arg("-output")
        .arg(&merged)
        .args(&built))?;
    Ok(merged)
}

/// Builds `dist/Nugget.app` and returns its path.
fn bundle(options: &Options) -> Result<PathBuf> {
    require_macos("bundle")?;
    let root = root();
    let binary = build_binary(&root, options)?;

    let app = root.join("dist").join(format!("{APP_NAME}.app"));
    if app.exists() {
        fs::remove_dir_all(&app).context("removing the old app")?;
    }
    let contents = app.join("Contents");
    fs::create_dir_all(contents.join("MacOS"))?;
    fs::create_dir_all(contents.join("Resources"))?;
    fs::copy(&binary, contents.join("MacOS").join(APP_NAME))
        .with_context(|| format!("copying {}", binary.display()))?;
    copy_espeak_data(&root, options, &contents.join("MacOS"))?;
    write_icns(&contents.join("Resources").join(format!("{APP_NAME}.icns")))?;
    fs::write(contents.join("Info.plist"), info_plist(&options.version))?;
    fs::write(contents.join("PkgInfo"), "APPL????")?;

    sign(&app, true)?;
    println!("Built {}", app.display());
    Ok(app)
}

/// Copies the eSpeak data directory next to the executable so Kitten TTS can
/// phonemize on machines that don't have eSpeak installed.
fn copy_espeak_data(root: &Path, options: &Options, macos: &Path) -> Result<()> {
    let base = target_dir(root);
    let build_dirs: Vec<PathBuf> = if options.targets.is_empty() {
        vec![base.join("release/build")]
    } else {
        options
            .targets
            .iter()
            .map(|target| base.join(target).join("release/build"))
            .collect()
    };
    for build_dir in build_dirs {
        let Ok(entries) = fs::read_dir(&build_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name != "espeak-rs-sys" && !name.starts_with("espeak-rs-sys-") {
                continue;
            }
            if let Some(data) = find_espeak_data(&entry.path(), 4) {
                let destination = macos.join("espeak-ng-data");
                if destination.exists() {
                    fs::remove_dir_all(&destination)?;
                }
                copy_dir(&data, &destination)?;
                return Ok(());
            }
        }
    }
    eprintln!("warning: espeak-ng-data was not found; Kitten TTS will need system eSpeak");
    Ok(())
}

fn find_espeak_data(directory: &Path, depth: usize) -> Option<PathBuf> {
    if depth == 0 {
        return None;
    }
    let entries = fs::read_dir(directory).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if path
            .file_name()
            .is_some_and(|name| name == "espeak-ng-data")
        {
            return Some(path);
        }
        if let Some(found) = find_espeak_data(&path, depth - 1) {
            return Some(found);
        }
    }
    None
}

fn copy_dir(source: &Path, destination: &Path) -> Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let target = destination.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Signs with `NUGGET_SIGN_IDENTITY` and the hardened runtime, or ad hoc.
fn sign(path: &Path, is_app: bool) -> Result<()> {
    let identity = std::env::var("NUGGET_SIGN_IDENTITY").unwrap_or_default();
    let mut command = Command::new("codesign");
    command.arg("--force");
    if identity.trim().is_empty() {
        if !is_app {
            return Ok(());
        }
        command.args(["--sign", "-"]);
    } else {
        command.args(["--timestamp", "--sign", identity.trim()]);
        if is_app {
            let entitlements = root().join("xtask/Nugget.entitlements");
            command
                .args(["--options", "runtime", "--entitlements"])
                .arg(entitlements);
        }
    }
    run(command.arg(path))
}

fn info_plist(version: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>{APP_NAME}</string>
  <key>CFBundleDisplayName</key><string>{APP_NAME}</string>
  <key>CFBundleIdentifier</key><string>{BUNDLE_ID}</string>
  <key>CFBundleExecutable</key><string>{APP_NAME}</string>
  <key>CFBundleIconFile</key><string>{APP_NAME}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
  <key>CFBundleVersion</key><string>{version}</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>LSMinimumSystemVersion</key><string>{MIN_MACOS}</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>NSHumanReadableCopyright</key><string>Nugget. Final Draft and Scrivener are trademarks of their owners; Nugget is not affiliated with them.</string>
  <key>NSMicrophoneUsageDescription</key><string>Nugget records you reading your own work aloud, so readers can listen along. Recordings stay in your book.</string>
  <key>CFBundleDocumentTypes</key><array><dict>
    <key>CFBundleTypeName</key><string>Nugget Project</string>
    <key>CFBundleTypeIconFile</key><string>{APP_NAME}</string>
    <key>CFBundleTypeRole</key><string>Editor</string>
    <key>LSHandlerRank</key><string>Owner</string>
    <key>LSTypeIsPackage</key><true/>
    <key>LSItemContentTypes</key><array><string>{BUNDLE_ID}.project</string></array>
  </dict></array>
  <key>UTExportedTypeDeclarations</key><array><dict>
    <key>UTTypeIdentifier</key><string>{BUNDLE_ID}.project</string>
    <key>UTTypeDescription</key><string>Nugget Project</string>
    <key>UTTypeConformsTo</key><array><string>com.apple.package</string></array>
    <key>UTTypeTagSpecification</key><dict>
      <key>public.filename-extension</key><array><string>nugget</string></array>
    </dict>
  </dict></array>
</dict></plist>
"#
    )
}

// -------------------------------------------------------------------- dmg

fn dmg(options: &Options) -> Result<()> {
    require_macos("dmg")?;
    let app = bundle(options)?;
    let dist = root().join("dist");
    let staging = dist.join("dmg");
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    fs::create_dir_all(&staging)?;
    // ditto keeps the signature and extended attributes intact.
    run(Command::new("ditto")
        .arg(&app)
        .arg(staging.join(format!("{APP_NAME}.app"))))?;
    applications_link(&staging.join("Applications"))?;

    let image = dist.join(format!(
        "{APP_NAME}-{}-{}.dmg",
        options.version,
        options.arch_label()
    ));
    if image.exists() {
        fs::remove_file(&image)?;
    }
    run(Command::new("hdiutil")
        .args([
            "create", "-volname", APP_NAME, "-fs", "HFS+", "-format", "UDZO", "-ov",
        ])
        .arg("-srcfolder")
        .arg(&staging)
        .arg(&image))?;
    fs::remove_dir_all(&staging)?;
    sign(&image, false)?;
    notarize(&image)?;
    println!("Built {}", image.display());
    Ok(())
}

/// The "drag here" shortcut in the disk image window.
#[cfg(unix)]
fn applications_link(path: &Path) -> Result<()> {
    std::os::unix::fs::symlink("/Applications", path).context("adding the Applications shortcut")
}

#[cfg(not(unix))]
fn applications_link(_: &Path) -> Result<()> {
    bail!("disk images are built on macOS")
}

/// Notarizes and staples when the Apple account variables are set.
fn notarize(image: &Path) -> Result<()> {
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    let (apple_id, team, password) = (
        var("APPLE_ID"),
        var("APPLE_TEAM_ID"),
        var("APPLE_APP_PASSWORD"),
    );
    if apple_id.is_empty() || team.is_empty() || password.is_empty() {
        return Ok(());
    }
    if var("NUGGET_SIGN_IDENTITY").is_empty() {
        bail!("notarizing needs NUGGET_SIGN_IDENTITY (a Developer ID Application certificate)");
    }
    run(Command::new("xcrun")
        .args(["notarytool", "submit"])
        .arg(image)
        .args([
            "--apple-id",
            &apple_id,
            "--team-id",
            &team,
            "--password",
            &password,
            "--wait",
        ]))?;
    run(Command::new("xcrun").args(["stapler", "staple"]).arg(image))
}

// ------------------------------------------------------------------- icon

/// The sizes inside a macOS icon file: (type code, pixels).
const ICNS_SIZES: [(&[u8; 4], u32); 10] = [
    (b"icp4", 16),
    (b"icp5", 32),
    (b"ic11", 32),
    (b"ic12", 64),
    (b"ic07", 128),
    (b"ic13", 256),
    (b"ic08", 256),
    (b"ic14", 512),
    (b"ic09", 512),
    (b"ic10", 1024),
];

fn render_png(tree: &resvg::usvg::Tree, size: u32) -> Result<Vec<u8>> {
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).context("icon pixmap")?;
    let scale = size as f32 / tree.size().width();
    resvg::render(
        tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap.encode_png().context("encoding the icon")
}

/// An `.icns` file: "icns", total length, then one PNG per size.
fn icns_bytes(svg: &[u8]) -> Result<Vec<u8>> {
    let tree = resvg::usvg::Tree::from_data(svg, &resvg::usvg::Options::default())
        .context("reading the icon SVG")?;
    let mut body = Vec::new();
    for (code, size) in ICNS_SIZES {
        let png = render_png(&tree, size)?;
        body.extend_from_slice(code);
        body.extend_from_slice(&(png.len() as u32 + 8).to_be_bytes());
        body.extend_from_slice(&png);
    }
    let mut out = Vec::with_capacity(body.len() + 8);
    out.extend_from_slice(b"icns");
    out.extend_from_slice(&(body.len() as u32 + 8).to_be_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

fn write_icns(path: &Path) -> Result<()> {
    let svg = fs::read(root().join(ICON_SVG)).context("reading the app icon SVG")?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, icns_bytes(&svg)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn options_read_universal_target_and_tag_version() {
        let options = Options::parse(&args(&["--universal", "--version", "v1.2.0"])).unwrap();
        assert_eq!(options.targets.len(), 2);
        assert_eq!(options.version, "1.2.0");
        assert_eq!(options.arch_label(), "universal");
        let one = Options::parse(&args(&["--target", "x86_64-apple-darwin"])).unwrap();
        assert_eq!(one.arch_label(), "x86_64");
        assert!(Options::parse(&args(&["--nope"])).is_err());
    }

    #[test]
    fn icns_holds_every_size_as_png() {
        let svg = fs::read(root().join(ICON_SVG)).unwrap();
        let bytes = icns_bytes(&svg).unwrap();
        assert_eq!(&bytes[..4], b"icns");
        let total = u32::from_be_bytes(bytes[4..8].try_into().unwrap()) as usize;
        assert_eq!(total, bytes.len());
        let mut offset = 8;
        let mut found = 0;
        while offset < bytes.len() {
            let length =
                u32::from_be_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
            assert_eq!(&bytes[offset + 8..offset + 12], b"\x89PNG");
            offset += length;
            found += 1;
        }
        assert_eq!(found, ICNS_SIZES.len());
    }

    #[test]
    fn plist_names_the_icon_version_and_project_type() {
        let plist = info_plist("1.2.0");
        assert!(plist.contains("<key>CFBundleIconFile</key><string>Nugget</string>"));
        assert!(plist.contains("<string>1.2.0</string>"));
        assert!(plist.contains("<string>nugget</string>"));
    }
}
