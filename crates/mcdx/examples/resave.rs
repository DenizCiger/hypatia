//! Read a worksheet and save it again the way Hypatia does, for checking in real Mathcad:
//! `cargo run -p hypatia-mcdx --example resave -- in.mcdx out.mcdx`
use hypatia_mcdx::Document;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, output] = args.as_slice() else {
        return Err("usage: resave in.mcdx out.mcdx".into());
    };
    let doc = Document::open(input.as_ref())?;
    std::fs::write(output, doc.save(&doc.worksheet)?)?;
    Ok(())
}
