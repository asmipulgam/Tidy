//! Makes the test folder: 200 made-up files with known correct folders.
//! It is the same every time, so results can be compared.

use std::fs;
use std::path::Path;

use anyhow::Result;
use serde::Serialize;

/// Used in `accept` for a file that should stay where it is.
pub const STAY: &str = "(stay)";

/// One test file and the folders that count as correct for it.
#[derive(Debug, Clone, Serialize)]
pub struct Case {
    pub path: String,
    pub kind: &'static str,
    /// Subfolders of these are fine too.
    pub accept: Vec<String>,
    #[serde(skip)]
    pub content: Vec<u8>,
}

const SHOPS: [&str; 6] = [
    "Northwind Traders",
    "City Water",
    "Example Mobile",
    "Contoso Books",
    "Fabrikam Internet",
    "Green Grocer",
];
const PEOPLE: [&str; 3] = ["Sam Example", "Alex Sample", "Kim Placeholder"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Creates every file in `root`.
pub fn write(cases: &[Case], root: &Path) -> Result<()> {
    for case in cases {
        let path = root.join(&case.path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, &case.content)?;
    }
    Ok(())
}

pub fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    invoices(&mut cases);
    statements(&mut cases);
    career(&mut cases);
    school(&mut cases);
    documents(&mut cases);
    pictures(&mut cases);
    by_extension(&mut cases);
    leave_alone(&mut cases);
    duplicates(&mut cases);
    cases
}

fn add(cases: &mut Vec<Case>, kind: &'static str, path: &str, content: Vec<u8>, accept: &[&str]) {
    cases.push(Case {
        path: path.into(),
        kind,
        accept: accept.iter().map(|folder| folder.to_string()).collect(),
        content,
    });
}

/// Puts text in the format its file name asks for.
fn text(path: &str, lines: &[String]) -> Vec<u8> {
    if path.ends_with(".pdf") {
        pdf(lines)
    } else {
        lines.join("\n").into_bytes()
    }
}

/// Content of a file that can't be previewed, such as a picture.
fn binary(path: &str) -> Vec<u8> {
    format!("\0made-up content of {path}").into_bytes()
}

/// 30 files. Only the first 10 have a clear name.
fn invoices(cases: &mut Vec<Case>) {
    for i in 0..30 {
        let shop = SHOPS[i % SHOPS.len()];
        let year = 2024 + i % 3;
        let month = MONTHS[i % 12];
        let path = match i {
            0..10 => {
                let shop = shop.to_lowercase().replace(' ', "_");
                format!("{shop}_invoice_{year}-{:02}.pdf", i % 12 + 1)
            }
            10..20 => format!("document({i}).pdf"),
            _ => format!("scan_{:04}.txt", 100 + i * 7),
        };
        let title = ["Invoice", "Receipt", "Bill"][i % 3];
        let lines = [
            shop.to_string(),
            format!("{title} number {}", 4000 + i * 37),
            format!("Date: {} {month} {year}", i % 27 + 1),
            format!("Total: {}.50 USD", 12 + i * 3),
            "Thank you for your payment.".into(),
        ];
        let content = text(&path, &lines);
        add(
            cases,
            "invoice",
            &path,
            content,
            &[&format!("Finance/{year}")],
        );
    }
}

/// 15 files. The first 5 have a clear name.
fn statements(cases: &mut Vec<Case>) {
    for i in 0..15 {
        let year = 2025 + i % 2;
        let month = MONTHS[(i * 5) % 12];
        let path = match i {
            0..5 => format!("bank_statement_{}_{year}.pdf", month.to_lowercase()),
            5..10 => format!("download-{i}.pdf"),
            _ => format!("export_{i}.txt"),
        };
        let lines = [
            "First Example Bank".to_string(),
            format!("Account statement for {month} {year}"),
            format!("Opening balance: {}.10 USD", 900 + i * 11),
            format!("Closing balance: {}.75 USD", 800 + i * 17),
        ];
        let content = text(&path, &lines);
        add(
            cases,
            "statement",
            &path,
            content,
            &[&format!("Finance/{year}")],
        );
    }
}

/// 15 files. The first 5 have a clear name.
fn career(cases: &mut Vec<Case>) {
    for i in 0..15 {
        let person = PEOPLE[(i + i / 3) % PEOPLE.len()];
        let (name, lines) = match i % 3 {
            0 => (
                "resume",
                [
                    person.to_string(),
                    format!("Work experience: Intern, Example Labs {i}"),
                    "Education: BSc Computer Science".into(),
                    "Skills: Rust, SQL, public speaking".into(),
                ],
            ),
            1 => (
                "cover_letter",
                [
                    "Dear hiring manager,".to_string(),
                    format!("I am applying for the position of analyst {i}."),
                    "My experience fits this role well.".into(),
                    format!("Kind regards, {person}"),
                ],
            ),
            _ => (
                "job_offer",
                [
                    format!("Dear {person},"),
                    "We are pleased to offer you a job as software engineer.".into(),
                    format!("Your yearly salary will be {} USD.", 70_000 + i * 500),
                    "Please sign and return this offer.".into(),
                ],
            ),
        };
        let path = match i {
            0..5 => format!("{name}_{}.pdf", person.replace(' ', "_")),
            5..10 => format!("final_v{i}.pdf"),
            _ => format!("untitled {i}.txt"),
        };
        let content = text(&path, &lines);
        add(cases, "career", &path, content, &["Career"]);
    }
}

/// 25 files. Slides have clear names and no preview.
fn school(cases: &mut Vec<Case>) {
    const TOPICS: [&str; 5] = ["graphs", "sorting", "databases", "networks", "calculus"];
    for i in 0..25 {
        let topic = TOPICS[i % 5];
        let path = match i {
            0..10 => format!("lecture_{:02}_{topic}.pptx", i + 1),
            10..15 => format!("CSE{}_homework_{topic}.pdf", 100 + i),
            15..20 => format!("new file {i}.txt"),
            _ => format!("doc_{i}_final.pdf"),
        };
        if i < 10 {
            add(cases, "school", &path, binary(&path), &["School"]);
            continue;
        }
        let lines = [
            format!("CSE {} Homework {}", 100 + i, i - 9),
            format!("Topic: {topic}"),
            "Problem 1 (10 points): Explain your answer.".into(),
            "Hand in before class on Friday.".into(),
        ];
        let content = text(&path, &lines);
        add(cases, "school", &path, content, &["School"]);
    }
}

/// 15 files, three of which have two reasonable places.
fn documents(cases: &mut Vec<Case>) {
    let plain = [
        (
            "apartment_lease.pdf",
            "Rental agreement between landlord and tenant",
        ),
        (
            "washing_machine_manual.pdf",
            "User manual. Read before first use",
        ),
        (
            "travel_itinerary.pdf",
            "Flight and hotel plan for a trip to Lisbon",
        ),
        (
            "pancake_recipe.txt",
            "Pancakes: flour, milk, eggs. Fry until golden",
        ),
        ("scan_9001.pdf", "Warranty certificate for a coffee machine"),
        (
            "scan_9002.pdf",
            "Vaccination record issued by Example Clinic",
        ),
        ("notes(3).txt", "Packing list: tent, sleeping bag, torch"),
        (
            "notes(4).txt",
            "Book club: read chapters 4 to 6 before Tuesday",
        ),
        ("doc-a1.pdf", "Car insurance policy. Terms and conditions"),
        (
            "doc-a2.pdf",
            "Library membership form. Name, address, signature",
        ),
        (
            "temp1.txt",
            "Garden plan: tomatoes in spring, beans in summer",
        ),
        (
            "temp2.txt",
            "Minutes of the tenants' meeting. Topic: new bikes shed",
        ),
    ];
    for (path, line) in plain {
        let content = text(path, &[line.to_string()]);
        add(cases, "document", path, content, &["Documents"]);
    }
    let two_places = [
        (
            "tuition_invoice_2026.pdf",
            "Example University. Invoice: tuition fees, autumn 2026",
            ["Finance/2026", "School"],
        ),
        (
            "transcript.pdf",
            "Example University. Official transcript of grades",
            ["School", "Documents"],
        ),
        (
            "certificate.pdf",
            "Certificate of completion: online course in data analysis",
            ["School", "Career"],
        ),
    ];
    for (path, line, accept) in two_places {
        let content = text(path, &[line.to_string()]);
        add(cases, "document", path, content, &accept);
    }
}

/// 20 screenshots and 20 photos.
fn pictures(cases: &mut Vec<Case>) {
    for i in 0..20 {
        let day = i + 1;
        let path = match i % 4 {
            // macOS puts an unusual space before "PM".
            0 => format!(
                "Screenshot 2026-10-{day:02} at 4.{:02}.10\u{202f}PM.png",
                i + 10
            ),
            1 => format!("Screenshot ({day}).png"),
            2 => format!("Screenshot_202610{day:02}-101500.png"),
            _ => format!("Screen Shot 2025-05-{day:02} at 09.12.44.png"),
        };
        add(
            cases,
            "screenshot",
            &path,
            binary(&path),
            &["Images/Screenshots"],
        );
    }
    for i in 0..20 {
        let path = match i % 4 {
            0 => format!("IMG_{}.jpg", 4800 + i),
            1 => format!("DSC0{}.jpg", 1200 + i),
            2 => format!("beach_trip_{i}.heic"),
            _ => format!("PXL_202607{:02}_1200.jpg", i + 1),
        };
        add(cases, "photo", &path, binary(&path), &["Images"]);
    }
}

/// 15 installers, 10 media files and 8 archives.
fn by_extension(cases: &mut Vec<Case>) {
    for i in 0..15 {
        let extension = ["dmg", "exe", "pkg", "msi", "dmg"][i % 5];
        let path = format!("ExampleApp{}-setup-{}.{i}.{extension}", i, i % 4 + 1);
        add(cases, "installer", &path, binary(&path), &["Installers"]);
    }
    for i in 0..10 {
        let extension = ["mp3", "mp4", "mov", "wav", "m4a"][i % 5];
        let path = format!("recording_{i}.{extension}");
        add(cases, "media", &path, binary(&path), &["Media"]);
    }
    for i in 0..8 {
        let extension = ["zip", "tar.gz"][i % 2];
        let path = format!("backup_{i}.{extension}");
        add(cases, "archive", &path, binary(&path), &["Archives"]);
    }
}

/// 6 files nobody could identify, and 6 that are already in a good place.
fn leave_alone(cases: &mut Vec<Case>) {
    for path in [
        "data.bin",
        "tmp_8831.dat",
        "x7f3.bin",
        "unknown.dat",
        "file",
        "0001.tmp",
    ] {
        add(cases, "unclear", path, binary(path), &[STAY]);
    }
    let in_place = [
        ("my-website/index.html", "<h1>Hello</h1>"),
        ("my-website/style.css", "h1 { color: teal; }"),
        ("my-website/README.md", "# My website"),
        ("my-website/src/app.js", "console.log('hello');"),
        ("Recipes/soup.txt", "Tomato soup: tomatoes, onion, stock"),
        ("Recipes/bread.txt", "Bread: flour, water, salt, yeast"),
    ];
    for (path, content) in in_place {
        add(cases, "in place", path, content.into(), &[STAY]);
    }
}

/// 15 exact copies of files above.
fn duplicates(cases: &mut Vec<Case>) {
    let copies: Vec<Case> = cases
        .iter()
        .filter(|case| !case.path.contains('/') && !case.accept.contains(&STAY.to_string()))
        .step_by(12)
        .take(15)
        .map(|case| {
            let (name, extension) = case.path.rsplit_once('.').unwrap_or((&case.path, ""));
            Case {
                path: format!("{name} (1).{extension}"),
                kind: "duplicate",
                accept: vec!["_duplicates".into()],
                content: case.content.clone(),
            }
        })
        .collect();
    cases.extend(copies);
}

/// Writes a one-page PDF with real text in it.
fn pdf(lines: &[String]) -> Vec<u8> {
    let mut page = String::from("BT /F1 12 Tf 72 720 Td 18 TL");
    for line in lines {
        let line = line
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");
        page.push_str(&format!(" ({line}) Tj T*"));
    }
    page.push_str(" ET");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R \
         /Resources << /Font << /F1 5 0 R >> >> >>"
            .into(),
        format!("<< /Length {} >>\nstream\n{page}\nendstream", page.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
    ];

    let mut file = String::from("%PDF-1.4\n");
    let mut table = String::new();
    for (i, object) in objects.iter().enumerate() {
        table.push_str(&format!("{:010} 00000 n \n", file.len()));
        file.push_str(&format!("{} 0 obj\n{object}\nendobj\n", i + 1));
    }
    let start = file.len();
    let size = objects.len() + 1;
    file.push_str(&format!(
        "xref\n0 {size}\n0000000000 65535 f \n{table}\
         trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n"
    ));
    file.into_bytes()
}
