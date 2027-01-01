//! Bettet alle Icons ein, damit das Programm ohne Begleitdateien läuft.

use std::{env, fmt::Write, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=assets/icons");
    let root = env::var("CARGO_MANIFEST_DIR").unwrap();
    let dir = Path::new(&root).join("assets/icons");
    let mut names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.unwrap().file_name().into_string().ok())
        .filter(|n| n.ends_with(".svg"))
        .collect();
    names.sort();
    let mut code = String::from("pub static ICONS: &[(&str, &[u8])] = &[\n");
    for n in names {
        let path = dir.join(&n);
        writeln!(code, "({n:?}, include_bytes!({path:?})),").unwrap();
    }
    code.push_str("];\n");
    fs::write(
        Path::new(&env::var("OUT_DIR").unwrap()).join("icons.rs"),
        code,
    )
    .unwrap();

    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=windows.rc");
        embed_resource::compile("windows.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
