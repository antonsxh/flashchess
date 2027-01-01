//! Entwicklerwerkzeuge: `cargo xtask <befehl>`.
//!
//! - `engine [os] [arch] [ziel]`: lädt Stockfish für ein Zielsystem
//! - `puzzles <datei.csv.zst>`: baut `crates/core/data/puzzles.csv` neu
//! - `icons`: rendert das App-Icon in alle Größen
//! - `package [--prebuilt]`: baut ein fertiges Paket unter `dist/`, auf Wunsch
//!   aus dem vorhandenen Release-Build
//! - `linux-packages`: macht daraus .deb, .rpm, Arch-Paket und AppImage

use std::{
    collections::HashMap,
    env,
    fs::{self, File},
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail};
use flashchess_core::{engine_install, export, net, puzzles::Theme};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .canonicalize()
        .expect("Projektordner")
}

fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map(String::as_str);
    match arg(0) {
        Some("engine") => {
            let os = arg(1).unwrap_or(env::consts::OS);
            let arch = arg(2).unwrap_or(env::consts::ARCH);
            let dir = arg(3).map_or_else(
                || root().join("dist/engine").join(format!("{os}-{arch}")),
                Into::into,
            );
            println!("{}", engine(os, arch, &dir)?.display());
            Ok(())
        }
        Some("puzzles") => puzzles(Path::new(
            arg(1).context("Pfad zu lichess_db_puzzle.csv.zst fehlt")?,
        )),
        Some("icons") => icons(),
        Some("package") => package(arg(1) == Some("--prebuilt")),
        Some("linux-packages") => linux_packages(),
        _ => bail!("Befehle: engine, puzzles, icons, package, linux-packages"),
    }
}

fn engine(os: &str, arch: &str, dir: &Path) -> Result<PathBuf> {
    let target = dir.join(engine_install::exe_name(os));
    if target.is_file() {
        return Ok(target);
    }
    let pkg =
        engine_install::package_for(os, arch).context("Kein Stockfish-Paket für dieses System")?;
    let mut shown = 0;
    engine_install::install(pkg, os, dir, |done, total| {
        let pct = done * 100 / total;
        if pct >= shown + 10 {
            shown = pct;
            eprintln!("{pct} %");
        }
    })
}

/// Die Datenbank besteht aus vielen hintereinanderliegenden zstd-Frames.
struct Frames<'a> {
    source: &'a mut BufReader<File>,
    buffer: Vec<u8>,
    pos: usize,
}

impl Read for Frames<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        use ruzstd::decoding::{
            StreamingDecoder,
            errors::{FrameDecoderError, ReadFrameHeaderError},
        };
        while self.pos == self.buffer.len() {
            if self.source.fill_buf()?.is_empty() {
                return Ok(0);
            }
            self.buffer.clear();
            self.pos = 0;
            match StreamingDecoder::new(&mut *self.source) {
                Ok(mut frame) => {
                    frame.read_to_end(&mut self.buffer)?;
                }
                Err(FrameDecoderError::ReadFrameHeaderError(ReadFrameHeaderError::SkipFrame {
                    length,
                    ..
                })) => {
                    io::copy(
                        &mut self.source.by_ref().take(length.into()),
                        &mut io::sink(),
                    )?;
                }
                Err(e) => return Err(io::Error::other(e.to_string())),
            }
        }
        let n = out.len().min(self.buffer.len() - self.pos);
        out[..n].copy_from_slice(&self.buffer[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

/// Wählt beliebte, gut getestete Aufgaben gleichmäßig über Motive und Stärken.
fn puzzles(source: &Path) -> Result<()> {
    const PER_BUCKET: usize = 55;
    let mut source = BufReader::new(File::open(source)?);
    let mut buckets: HashMap<(Theme, u32), usize> = HashMap::new();
    let mut picked: Vec<(u32, String)> = Vec::new();
    let mut text = Frames {
        source: &mut source,
        buffer: Vec::new(),
        pos: 0,
    };
    // Eine abgeschnittene Datei endet mit einem Fehler; bis dahin ist alles gültig.
    for line in BufReader::new(&mut text)
        .lines()
        .skip(1)
        .map_while(|l| l.ok())
    {
        let c: Vec<&str> = line.split(',').collect();
        let [
            id,
            fen,
            moves,
            rating,
            deviation,
            popularity,
            plays,
            themes,
            ..,
        ] = c[..]
        else {
            continue;
        };
        let num = |s: &str| s.parse::<i64>().unwrap_or(0);
        if num(deviation) > 90 || num(popularity) < 90 || num(plays) < 1500 {
            continue;
        }
        let rating = num(rating) as u32;
        let band = (rating / 300).clamp(2, 8);
        let themes: Vec<Theme> = themes.split(' ').filter_map(Theme::from_key).collect();
        // Aufnehmen, solange mindestens ein Motiv in dieser Stärke noch fehlt.
        let wanted = themes
            .iter()
            .any(|t| buckets.get(&(*t, band)).copied().unwrap_or(0) < PER_BUCKET);
        if !wanted {
            continue;
        }
        for t in &themes {
            *buckets.entry((*t, band)).or_default() += 1;
        }
        let keys: Vec<_> = themes.iter().map(|t| t.key()).collect();
        picked.push((
            rating,
            format!("{id},{fen},{moves},{rating},{}", keys.join(" ")),
        ));
    }
    picked.sort();
    let path = root().join("crates/core/data/puzzles.csv");
    let mut out = BufWriter::new(File::create(&path)?);
    for (_, line) in &picked {
        writeln!(out, "{line}")?;
    }
    println!("{} Aufgaben → {}", picked.len(), path.display());
    Ok(())
}

const SIZES: [u32; 7] = [16, 32, 48, 64, 128, 256, 512];

fn icons() -> Result<()> {
    let svg = fs::read_to_string(root().join("assets/icon.svg"))?;
    let dir = root().join("assets/icons");
    fs::create_dir_all(&dir)?;
    let mut pngs = Vec::new();
    for s in SIZES.into_iter().chain([1024]) {
        let png = export::svg_to_png(&svg, s)?;
        fs::write(dir.join(format!("{s}.png")), &png)?;
        pngs.push((s, png));
    }
    fs::write(dir.join("flashchess.ico"), ico(&pngs))?;
    fs::write(dir.join("flashchess.icns"), icns(&pngs))?;
    println!("Icons → {}", dir.display());
    Ok(())
}

/// ICO mit eingebetteten PNGs (ab Windows Vista).
fn ico(pngs: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let pngs: Vec<_> = pngs.iter().filter(|(s, _)| *s <= 256).collect();
    let mut out = vec![0, 0, 1, 0, pngs.len() as u8, 0];
    let mut offset = 6 + 16 * pngs.len() as u32;
    for (s, png) in &pngs {
        let b = if *s == 256 { 0 } else { *s as u8 };
        out.extend([b, b, 0, 0, 1, 0, 32, 0]);
        out.extend((png.len() as u32).to_le_bytes());
        out.extend(offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for (_, png) in &pngs {
        out.extend(png);
    }
    out
}

fn icns(pngs: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let kinds = [
        (128, b"ic07"),
        (256, b"ic08"),
        (512, b"ic09"),
        (1024, b"ic10"),
    ];
    let mut body = Vec::new();
    for (size, kind) in kinds {
        if let Some((_, png)) = pngs.iter().find(|(s, _)| *s == size) {
            body.extend(kind);
            body.extend((png.len() as u32 + 8).to_be_bytes());
            body.extend(png);
        }
    }
    let mut out = b"icns".to_vec();
    out.extend((body.len() as u32 + 8).to_be_bytes());
    out.extend(body);
    out
}

/// Baut für das laufende System: Programm, Engine, Icons und Lizenzen.
fn package(prebuilt: bool) -> Result<()> {
    let root = root();
    let (os, arch) = (env::consts::OS, env::consts::ARCH);
    if !prebuilt {
        run(Command::new(env!("CARGO"))
            .args(["build", "--release", "-p", "flashchess"])
            .current_dir(&root))?;
    }
    let target = env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), Into::into);
    let exe = if os == "windows" {
        "flashchess.exe"
    } else {
        "flashchess"
    };
    let built = target.join("release").join(exe);
    let engine_dir = root.join("dist/engine").join(format!("{os}-{arch}"));
    let engine = engine(os, arch, &engine_dir)?;

    let out = root.join("dist").join(format!("flashchess-{os}-{arch}"));
    if out.exists() {
        fs::remove_dir_all(&out)?;
    }
    let (bin, extra) = if os == "macos" {
        let contents = out.join("flashchess.app/Contents");
        fs::create_dir_all(contents.join("MacOS"))?;
        fs::create_dir_all(contents.join("Resources"))?;
        fs::write(
            contents.join("Info.plist"),
            INFO_PLIST.replace("{version}", VERSION),
        )?;
        fs::copy(
            root.join("assets/icons/flashchess.icns"),
            contents.join("Resources/flashchess.icns"),
        )?;
        (contents.join("MacOS"), contents.join("Resources"))
    } else {
        fs::create_dir_all(&out)?;
        (out.clone(), out.clone())
    };
    fs::copy(&built, bin.join(exe))?;
    fs::copy(&engine, extra.join(engine_install::exe_name(os)))?;
    for f in ["Stockfish-Copying.txt", "Stockfish-AUTHORS.txt"] {
        fs::copy(engine_dir.join(f), extra.join(f))?;
    }
    for f in ["LICENSE", "THIRD-PARTY.md"] {
        fs::copy(root.join(f), extra.join(f))?;
    }
    for f in [
        "crates/core/assets/fonts/Inter-LICENSE.txt",
        "crates/app/assets/lucide-LICENSE.txt",
    ] {
        let source = root.join(f);
        let name = source.file_name().context("Dateiname")?;
        fs::copy(&source, extra.join(name))?;
    }
    if os == "linux" {
        fs::copy(
            root.join("assets/icons/512.png"),
            out.join("flashchess.png"),
        )?;
        fs::write(out.join("flashchess.desktop"), DESKTOP)?;
        let script = out.join("install.sh");
        fs::write(&script, INSTALL_SH)?;
        run(Command::new("chmod").arg("+x").arg(&script))?;
    }
    if os == "macos" {
        // Ad-hoc-Signatur: Apple-Prozessoren starten unsignierte Pakete nicht.
        // Stockfish selbst bleibt unverändert: Der Intel-Teil der Datei liest
        // Daten aus dem ARM-Teil, und neues Signieren verschiebt beide.
        run(Command::new("codesign")
            .args(["--force", "--sign", "-"])
            .arg(out.join("flashchess.app")))?;
    }
    println!("Paket → {}", out.display());
    Ok(())
}

fn run(cmd: &mut Command) -> Result<()> {
    let status = cmd.status().with_context(|| format!("{cmd:?}"))?;
    if !status.success() {
        bail!("Fehlgeschlagen: {cmd:?}");
    }
    Ok(())
}

const INFO_PLIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>flashchess</string>
<key>CFBundleIdentifier</key><string>app.flashchess</string>
<key>CFBundleExecutable</key><string>flashchess</string>
<key>CFBundleIconFile</key><string>flashchess</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
<key>CFBundleVersion</key><string>{version}</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
"#;

const DESKTOP: &str = include_str!("../../packaging/flashchess.desktop");
const INSTALL_SH: &str = include_str!("../../packaging/install.sh");
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Fremdes Werkzeug mit fester Version und Prüfsumme.
struct Tool {
    url: &'static str,
    sha256: &'static str,
}

const NFPM: Tool = Tool {
    url: "https://github.com/goreleaser/nfpm/releases/download/v2.49.2/nfpm_2.49.2_Linux_x86_64.tar.gz",
    sha256: "494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15",
};
const APPIMAGE_RUNTIME: Tool = Tool {
    url: "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64",
    sha256: "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d",
};

fn fetch(tool: &Tool) -> Result<Vec<u8>> {
    let data = net::agent(None)
        .get(tool.url)
        .call()
        .with_context(|| tool.url.to_owned())?
        .into_body()
        .with_config()
        .limit(64 << 20)
        .read_to_vec()?;
    if engine_install::sha256_hex(&data) != tool.sha256 {
        bail!("Prüfsumme stimmt nicht: {}", tool.url);
    }
    Ok(data)
}

/// Baut aus `dist/flashchess-linux-x86_64` die Pakete für `.deb`, `.rpm`, Arch
/// und AppImage. Braucht `mksquashfs` und `patchelf`.
fn linux_packages() -> Result<()> {
    let root = root();
    let dist = root.join("dist");
    let built = dist.join("flashchess-linux-x86_64");
    if !built.join("flashchess").is_file() {
        bail!("Erst `cargo xtask package` ausführen");
    }

    // Dateibaum wie nach der Installation.
    let stage = dist.join("linux-root");
    if stage.exists() {
        fs::remove_dir_all(&stage)?;
    }
    let usr = stage.join("usr");
    let put = |from: PathBuf, to: &str| -> Result<()> {
        let to = usr.join(to);
        fs::create_dir_all(to.parent().context("Zielordner")?)?;
        fs::copy(&from, &to).with_context(|| from.display().to_string())?;
        Ok(())
    };
    put(built.join("flashchess"), "bin/flashchess")?;
    put(built.join("stockfish"), "lib/flashchess/stockfish")?;
    put(
        built.join("flashchess.desktop"),
        "share/applications/flashchess.desktop",
    )?;
    for s in [32, 48, 64, 128, 256, 512] {
        put(
            root.join(format!("assets/icons/{s}.png")),
            &format!("share/icons/hicolor/{s}x{s}/apps/flashchess.png"),
        )?;
    }
    put(
        root.join("assets/icon.svg"),
        "share/icons/hicolor/scalable/apps/flashchess.svg",
    )?;
    for f in [
        "LICENSE",
        "THIRD-PARTY.md",
        "Inter-LICENSE.txt",
        "lucide-LICENSE.txt",
        "Stockfish-AUTHORS.txt",
        "Stockfish-Copying.txt",
    ] {
        put(built.join(f), &format!("share/doc/flashchess/{f}"))?;
    }

    let tools = dist.join("tools");
    fs::create_dir_all(&tools)?;
    let archive = tools.join("nfpm.tar.gz");
    fs::write(&archive, fetch(&NFPM)?)?;
    run(Command::new("tar")
        .arg("-xzf")
        .arg(&archive)
        .arg("-C")
        .arg(&tools)
        .arg("nfpm"))?;
    for kind in ["deb", "rpm", "archlinux"] {
        run(Command::new(tools.join("nfpm"))
            .args(["package", "--config"])
            .arg(root.join("packaging/nfpm.yaml"))
            .args(["--packager", kind, "--target"])
            .arg(&dist)
            .current_dir(&dist)
            .env("VERSION", VERSION))?;
    }
    appimage(&dist, &stage)
}

/// Ein AppImage ist eine kleine Laufzeit, an die ein Squashfs angehängt ist.
fn appimage(dist: &Path, stage: &Path) -> Result<()> {
    // Auf manchen Desktops nicht vorinstalliert. Grafik, Ton und X11 selbst
    // müssen dagegen immer vom System kommen.
    const BUNDLED: [&str; 3] = [
        "libxkbcommon.so.0",
        "libxkbcommon-x11.so.0",
        "libxcb-xkb.so.1",
    ];
    let exe = stage.join("usr/bin/flashchess");
    let libs = stage.join("usr/lib/flashchess/lib");
    fs::create_dir_all(&libs)?;
    let ldd = Command::new("ldd").arg(&exe).output()?;
    let ldd = String::from_utf8(ldd.stdout)?;
    for lib in BUNDLED {
        let path = ldd
            .lines()
            .filter_map(|l| l.trim().split_once(" => "))
            .find(|(name, _)| *name == lib)
            .and_then(|(_, rest)| rest.split(" (").next())
            .with_context(|| format!("{lib} nicht gefunden"))?;
        fs::copy(path, libs.join(lib))?;
    }
    // DT_RPATH statt RUNPATH: gilt auch für Abhängigkeiten der Bibliotheken.
    run(Command::new("patchelf")
        .args([
            "--force-rpath",
            "--set-rpath",
            "$ORIGIN/../lib/flashchess/lib",
        ])
        .arg(&exe))?;
    for (from, to) in [
        ("usr/bin/flashchess", "AppRun"),
        (
            "usr/share/applications/flashchess.desktop",
            "flashchess.desktop",
        ),
        (
            "usr/share/icons/hicolor/256x256/apps/flashchess.png",
            "flashchess.png",
        ),
        (
            "usr/share/icons/hicolor/256x256/apps/flashchess.png",
            ".DirIcon",
        ),
    ] {
        run(Command::new("ln").args(["-s", from]).arg(stage.join(to)))?;
    }
    let squash = dist.join("tools/app.squashfs");
    let _ = fs::remove_file(&squash);
    run(Command::new("mksquashfs").arg(stage).arg(&squash).args([
        "-root-owned",
        "-noappend",
        "-no-progress",
        "-quiet",
        "-comp",
        "zstd",
    ]))?;
    let out = dist.join(format!("flashchess-v{VERSION}-linux-x86_64.AppImage"));
    let mut image = fetch(&APPIMAGE_RUNTIME)?;
    image.extend(fs::read(&squash)?);
    fs::write(&out, image)?;
    run(Command::new("chmod").arg("+x").arg(&out))?;
    println!("AppImage → {}", out.display());
    Ok(())
}
