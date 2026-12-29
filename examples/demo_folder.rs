//! Makes a small messy folder with made-up files, for trying `tidy plan`.
//! Run with: cargo run --example demo_folder -- ~/tidy-demo

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

const INVOICE_PDF: &[u8] = include_bytes!("../tests/fixtures/invoice.pdf");

const FILES: [(&str, &[u8]); 13] = [
    ("document(2).pdf", INVOICE_PDF),
    (
        "scan0007.txt",
        b"First Example Bank\nAccount statement\nPeriod: 1 to 30 September 2026\nBalance: 1,204.55 USD\n",
    ),
    (
        "untitled.txt",
        b"Sam Example\nWork experience\nIntern, Example Labs, 2025\nEducation\nBSc Computer Science\nSkills: Rust, SQL\n",
    ),
    (
        "final_v3.txt",
        b"CSE 101 Homework 4\nProblem 1: Show that binary search takes O(log n) steps.\n",
    ),
    ("lecture_05_graphs.pptx", b"PK\x03\x04\0made up slides"),
    ("target_invoice_nov_2026.txt", b"Target\nInvoice\nNovember 2026\nTotal: 45.00 USD\n"),
    ("Screenshot 2026-11-03 at 5.04.12\u{202f}PM.png", b"\x89PNG\0one"),
    ("IMG_4821.jpg", b"\xff\xd8\xff\0beach"),
    ("photo.jpg", b"\xff\xd8\xff\0dog"),
    ("photo (1).jpg", b"\xff\xd8\xff\0dog"),
    ("SomeApp-2.1.dmg", b"\0made up installer"),
    ("data.bin", b"\0\x01\x02\x03"),
    ("Recipes/pancakes.txt", b"Pancakes: flour, milk, eggs\n"),
];

fn main() -> Result<()> {
    let folder = std::env::args().nth(1).context("give a folder path")?;
    let folder = Path::new(&folder);
    // Fails if the folder exists, so your own files are never mixed in.
    fs::create_dir(folder).with_context(|| format!("could not create {}", folder.display()))?;
    fs::create_dir(folder.join("Recipes"))?;
    for (name, content) in FILES {
        fs::write(folder.join(name), content)?;
    }
    println!("Made {} files in {}", FILES.len(), folder.display());
    Ok(())
}
