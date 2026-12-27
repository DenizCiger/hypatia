//! `cargo run -p hypatia-mcdx --example dump -- file.mcdx`: every region in reading order.
use hypatia_model::Content;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: dump file.mcdx")?;
    let ws = hypatia_mcdx::read(path.as_ref())?;
    let zones = hypatia_model::Zone::ALL;
    for r in zones.into_iter().flat_map(|z| ws.reading_order_in(z)) {
        match &r.content {
            Content::Math(m) => match &m.result.value {
                Some(v) => println!("{:>3} math    {}  => {v}", r.id, m.expr),
                None => println!("{:>3} math    {}", r.id, m.expr),
            },
            Content::Text(t) => println!("{:>3} text    {}", r.id, t.paragraphs.join(" | ")),
            Content::Picture(p) => println!("{:>3} picture {}", r.id, p.part),
            Content::Plot(p) => println!("{:>3} plot    {} traces", r.id, p.traces.len()),
            Content::Auto(a) => println!("{:>3} auto    {:?}  {}", r.id, a.kind, a.shown),
            Content::Damaged(x) => println!("{:>3} damaged {} bytes", r.id, x.0.len()),
            Content::Raw(x) => println!("{:>3} raw     {} bytes", r.id, x.0.len()),
        }
    }
    Ok(())
}
