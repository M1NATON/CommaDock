use std::{
    io::{self, Read},
    path::Path,
};
fn main() -> anyhow::Result<()> {
    let root = std::env::args_os()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("Usage: translate MODEL_DIR < TEXT"))?;
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let t = prooflet_core::Translator::load(
        Path::new(&root),
        prooflet_core::Direction::from_text(&input),
    )?;
    print!("{}", t.translate(&input)?);
    Ok(())
}
