# Tidy

[![Tests](https://github.com/asmipulgam/Tidy/actions/workflows/ci.yml/badge.svg)](https://github.com/asmipulgam/Tidy/actions/workflows/ci.yml)

Tidy organizes a messy folder, such as Downloads. An AI model proposes where each file should
go, you approve the plan, and then Tidy moves the files. Every run can be undone.

```text
$ tidy plan ~/Downloads
   1. photo (1).jpg → _duplicates/photo (1).jpg  (same as photo.jpg)
   2. document(2).pdf → Finance/2026/2026-10_electricity-invoice.pdf  (Electricity invoice)
   3. untitled.txt → Career/resume_Sam-Example.txt  (Resume from content)

$ tidy apply ~/Downloads
Apply 3 moves? [y/N/e(dit)] y
Done. 3 files moved in run 2026-12-28T17-06-49.

$ tidy undo ~/Downloads
Undid run 2026-12-28T17-06-49: 3 files restored
```

## Install

With [Rust](https://rustup.rs) and a C compiler:

```bash
cargo install --locked --git https://github.com/asmipulgam/Tidy --tag v1.0
```

Or download a ready-made program from the
[Releases page](https://github.com/asmipulgam/Tidy/releases). It is not signed, so macOS blocks
it at first. To allow it, run `xattr -d com.apple.quarantine tidy` in the unpacked folder.

**On a Mac, check which `tidy` runs.** macOS includes an older, unrelated program with the same
name (HTML Tidy). `tidy --version` should print `tidy 1.0.0`. If it mentions HTML Tidy, put
Cargo's folder first and check again:

```bash
echo 'export PATH="$HOME/.cargo/bin:$PATH"' >> ~/.zshrc
source ~/.zshrc
```

If you downloaded Tidy instead, run it as `./tidy` from the unpacked folder.

## Set up

You need your own Claude API key, and your account pays for what Tidy uses. In our test, a
folder of 200 files cost about $0.02.

```bash
tidy setup
```

This asks for your key, checks it, and saves it in `~/.config/tidy/.env`. You can also set the
environment variables `LLM_API_KEY` and `LLM_MODEL`.

## Commands

| Command | What it does | Uses AI | Moves files |
|---|---|---|---|
| `tidy scan <folder>` | Lists files and exact duplicates | no | no |
| `tidy plan <folder>` | Proposes and saves a plan | yes | no |
| `tidy apply <folder>` | Shows the plan and asks you to approve it | no | after you type `y` |
| `tidy undo <folder>` | Reverses the last run | no | yes |
| `tidy eval` | Measures accuracy on made-up files | yes | only its own test files |

When `apply` asks, type `e` to reject single moves by number. `tidy plan` stops at about $0.10;
change that with `--max-cost`.

## Your own rules

Put a file called `TIDY.md` in the folder you want to organize:

```markdown
- Bank statements and invoices go to Money/<year>/
- Screenshots go to Images/Screenshots/
- Never move files in Projects/
```

The model reads these rules and usually follows them, so check the plan. The last line is
different: Tidy's own code enforces it. Use exactly that wording, with one folder on each line.

## Privacy

`tidy plan` sends file names, sizes, dates, your rules, and previews of up to 2,000 characters
of some text and PDF files to Anthropic. Hidden files and folders protected in `TIDY.md` are
never sent. Don't use Tidy on a folder whose file names or contents must stay private.

## How it stays safe

The model can only read and propose. Rust code checks every move, and only you can start one.

1. **Sandbox:** paths outside the folder, and links, are refused.
2. **Guards:** nothing is deleted or overwritten. Hidden files are off limits, and one run moves
   at most 500 files. Duplicates go to `_duplicates/`.
3. **Approval:** nothing moves until you say yes.
4. **Journal:** each move is written to `.tidy/journal.jsonl` before it happens. Undo checks that
   a file is unchanged before moving it back.
5. **Untrusted content:** text from files is marked as data, so hidden orders in a file are less
   likely to work. If the model is tricked anyway, the checks above still apply. A tricked model
   could propose a wrong folder inside your folder, so read the plan before you approve it.
6. **Limits:** a run stops after 30 steps or at the cost limit.

## Results

Three runs on 200 made-up files with Claude Haiku 5.5:

| | Tidy | Sorting by extension |
|---|---|---|
| Correct folder | 99.0% in each run | 46.5% |
| Cost per run | about $0.02 | $0 |
| Planning time | 91 to 102 seconds | - |

No file was lost, and undo restored the folder exactly each time. See
[eval/RESULTS.md](eval/RESULTS.md) for every metric, the mistakes and the limitations.

## Limitations

- Only text and PDF files are read. Pictures, scans and Office files are sorted by name.
- Results can differ between runs, and real folders are messier than the test folder.
- If Tidy is interrupted while moving files, run `tidy undo` to restore the finished moves.

## How it is built

| Folder | Purpose |
|---|---|
| `src/agent/` | The loop: ask the model, run its tools, send back the results |
| `src/llm/` | Claude API client, prices, and a pretend model for tests |
| `src/tools/` | `list_dir`, `read_snippet`, `hash_file`, `propose_move`, and `apply_plan` |
| `src/plan/`, `src/approval.rs` | Plan checks and your approval |
| `src/safety/`, `src/journal/` | Sandbox, guards, undo |
| `src/memory/` | Rules from `TIDY.md` |
| `src/eval/`, `eval/` | Test folder, baseline, scores, and files with hidden orders |

Run the checks with `cargo test`, `cargo clippy --all-targets -- -D warnings` and
`cargo fmt --check`. They are free and need no API key. To test hidden orders against the real
model, run `cargo run --example injection_check`.

## Use of AI

Tidy was made for the course CSE 598. The code and documentation were written with the help of
Claude Code, an AI coding assistant.
