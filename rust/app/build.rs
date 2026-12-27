//! Puts into Fuse.exe its manifest (which Windows it knows, and that it draws sharply on every screen) and what Windows shows about it: its
//! name in Task Manager and its version.

use std::env::var;
use std::path::Path;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=app.manifest");
    println!("cargo::rerun-if-env-changed=FUSE_VERSION");
    let manifest = Path::new(&var("CARGO_MANIFEST_DIR").unwrap()).join("app.manifest");
    println!("cargo::rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo::rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());

    let version = var("FUSE_VERSION").or_else(|_| var("CARGO_PKG_VERSION")).unwrap();
    let file = Path::new(&var("OUT_DIR").unwrap()).join("version.res");
    std::fs::write(&file, resource(&version_info(&version))).unwrap();
    println!("cargo::rustc-link-arg-bins={}", file.display());
}

/// A compiled resource file with one version resource in it.
fn resource(data: &[u8]) -> Vec<u8> {
    let mut file = vec![];
    // The first entry is always an empty one, of type and name 0.
    for (kind, name, language, data) in [(0u16, 0u16, 0u32, &[][..]), (16, 1, 0x409, data)] {
        file.extend((data.len() as u32).to_le_bytes());
        file.extend(32u32.to_le_bytes());
        file.extend([0xffff, kind, 0xffff, name].into_iter().flat_map(u16::to_le_bytes));
        // Its data version, how it is loaded and its language, its version and characteristics.
        file.extend([0, language << 16, 0, 0].into_iter().flat_map(u32::to_le_bytes));
        file.extend(data);
        file.resize(file.len().next_multiple_of(4), 0);
    }
    file
}

fn version_info(version: &str) -> Vec<u8> {
    let mut parts = version.split(['.', '-', '+']).map(|part| part.parse::<u32>().unwrap_or(0));
    let mut next = || parts.next().unwrap_or(0);
    let (high, low) = (next() << 16 | next(), next() << 16);
    // A program (1) for Windows NT (0x40004), of the version twice: the file's and the product's.
    let fixed: Vec<u8> =
        [0xfeef04bd, 0x10000, high, low, high, low, 0x3f, 0, 0x40004, 1, 0, 0, 0].into_iter().flat_map(u32::to_le_bytes).collect();
    let said = [("FileDescription", "Fuse"), ("ProductName", "Fuse"), ("FileVersion", version), ("ProductVersion", version)];
    let said = said.map(|(name, text)| {
        let text = wide(text);
        block(name, text.len() / 2, true, &text, &[])
    });
    // English, in Unicode.
    let strings = block("StringFileInfo", 0, true, &[], &[block("040904B0", 0, true, &[], &said)]);
    let language = [0x409u16, 0x4b0].into_iter().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
    let languages = block("VarFileInfo", 0, true, &[], &[block("Translation", language.len(), false, &language, &[])]);
    block("VS_VERSION_INFO", fixed.len(), false, &fixed, &[strings, languages])
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

/// Its length, the length of its value, whether that is text, its name, the value and what is inside, each part starting at a multiple of four.
fn block(name: &str, length: usize, is_text: bool, value: &[u8], inside: &[Vec<u8>]) -> Vec<u8> {
    let mut all = vec![0, 0];
    all.extend((length as u16).to_le_bytes());
    all.extend(u16::from(is_text).to_le_bytes());
    all.extend(wide(name));
    for part in [value].into_iter().chain(inside.iter().map(Vec::as_slice)) {
        all.resize(all.len().next_multiple_of(4), 0);
        all.extend(part);
    }
    let size = (all.len() as u16).to_le_bytes();
    all[..2].copy_from_slice(&size);
    all
}
