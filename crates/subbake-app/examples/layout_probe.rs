use std::io::{self, BufRead};
use subbake_app::layout::Layout;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    for line in io::stdin().lock().lines() {
        let (text, parts): (String, Option<Vec<String>>) = serde_json::from_str(&line?)?;
        let l = Layout::new(&text);
        let result = match parts {
            None => serde_json::to_string(&l.parts())?,
            Some(values) => serde_json::to_string(&l.restore(&values))?,
        };
        println!("{result}");
    }
    Ok(())
}
