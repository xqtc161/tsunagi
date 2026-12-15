use inquire::{Select, error::InquireResult};

fn main() -> InquireResult<()> {
    let node = Select::new("select a node to peer with", vec!["foo", "bar", "baz"]).prompt()?;

    println!("Selected: {node}");
    Ok(())
}
