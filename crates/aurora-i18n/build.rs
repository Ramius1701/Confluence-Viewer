use std::path::Path;

fn main() {
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo supplies the manifest directory");
    let locales = Path::new(&manifest).join("locales");
    println!("cargo:rerun-if-changed={}", locales.display());
    let mut paths: Vec<_> = std::fs::read_dir(&locales)
        .expect("bundled locales directory")
        .map(|entry| entry.expect("bundled locale entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "ftl"))
        .collect();
    paths.sort();
    // A static, not a const: a const is materialized in every codegen unit
    // that reads it, which put each catalogue in the binary 2 times in dev
    // and 4 times in release (about 47 MiB) before this.
    let mut source = String::from("pub static SOURCES: &[(&str, &str)] = &[\n");
    // Confluence: the fork's own messages, in `locales/confluence/<lang>.ftl`,
    // are appended to the language's catalogue. Upstream merges replace the
    // catalogues with Aurora's; this folder is never touched by them.
    let fork = locales.join("confluence");
    println!("cargo:rerun-if-changed={}", fork.display());
    for path in paths {
        println!("cargo:rerun-if-changed={}", path.display());
        let language = path.file_stem().and_then(|name| name.to_str()).expect("UTF-8 locale name");
        let extra = fork.join(path.file_name().expect("a locale file name"));
        if extra.is_file() {
            println!("cargo:rerun-if-changed={}", extra.display());
            source.push_str(&format!(
                "({language:?}, concat!(include_str!({:?}), \"\\n\", include_str!({:?}))),\n",
                path.to_string_lossy(),
                extra.to_string_lossy()
            ));
        } else {
            source.push_str(&format!("({language:?}, include_str!({:?})),\n", path.to_string_lossy()));
        }
    }
    source.push_str("];\n");
    let output = std::env::var_os("OUT_DIR").expect("Cargo supplies OUT_DIR");
    std::fs::write(Path::new(&output).join("locales.rs"), source).expect("write bundled locale index");
}
