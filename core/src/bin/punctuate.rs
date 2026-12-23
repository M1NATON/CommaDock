use std::{
    io::{self, Read},
    path::Path,
};
fn main() -> anyhow::Result<()> {
    let model = std::env::args_os()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("Usage: punctuate MODEL_DIR < TEXT"))?;
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let mut p = prooflet_core::Punctuator::load(Path::new(&model))?;
    print!("{}", p.restore(&input)?);
    Ok(())
}
