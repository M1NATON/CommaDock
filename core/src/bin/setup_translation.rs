#[cfg(feature = "model-setup")]
fn main() -> anyhow::Result<()> {
    use fxtranslate::{cache::Cache, fetch::NetworkFetch, loader::ensure_files};
    let root = std::path::PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or_else(|| anyhow::anyhow!("Pass model folder"))?,
    );
    let cache = Cache::with_root(root.join("download-cache"));
    for (src, trg) in [("ru", "en"), ("en", "ru")] {
        let files =
            ensure_files(&NetworkFetch::new(), &cache, src, trg).map_err(anyhow::Error::msg)?;
        let dir = root.join(format!("{src}-{trg}"));
        std::fs::create_dir_all(&dir)?;
        std::fs::copy(&files.model, dir.join("model.bin"))?;
        std::fs::copy(&files.src_vocab, dir.join("src.spm"))?;
        if files.src_vocab != files.trg_vocab {
            std::fs::copy(&files.trg_vocab, dir.join("trg.spm"))?;
        }
        eprintln!("{src}-{trg}: files verified and copied");
    }
    Ok(())
}
#[cfg(not(feature = "model-setup"))]
fn main() {
    eprintln!("Enable the explicit model-setup feature for downloads.");
}
