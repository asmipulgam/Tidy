# Evaluation results

Model: Claude Haiku 5.5. Test folder: 200 made-up files. Date: 28 December 2026.
Repeat it with `cargo run -- eval`. The correct answers are in [expected.json](expected.json).

| Metric | Target | Baseline | Run 1 | Run 2 | Run 3 |
|---|---|---|---|---|---|
| Correct folder | at least 85% | 46.5% | 99.0% | 99.0% | 99.0% |
| Wrong moves | at most 5% | 53.5% | 1.0% | 1.0% | 1.0% |
| Duplicates found | 100% | 100% | 100% | 100% | 100% |
| No file lost or changed | yes | - | yes | yes | yes |
| Undo restores everything | yes | - | yes | yes | yes |
| Cost | under $0.10 | $0 | $0.0197 | $0.0218 | $0.0189 |
| Planning time | under 120 s | - | 93 s | 102 s | 91 s |
| Tool calls | - | - | 64 | 65 | 65 |
| Tokens in / out | - | - | 125594 / 28564 | 230753 / 30346 | 119515 / 27356 |
| Moves blocked by checks | - | - | 0 | 0 | 0 |

All three runs met every target. The baseline sorts by file extension. It finds exact
duplicates the same way Tidy does, so the comparison is fair.

## Failure analysis

The same two files were marked wrong in every run.

| File | Expected | Tidy chose | Cause |
|---|---|---|---|
| `pancake_recipe.txt` | `Documents/` | `Recipes/` | Unfair answer key. The folder already had a `Recipes/` folder, and Tidy is told to use existing folders that fit. |
| `certificate.pdf` | `School/` or `Career/` | `Documents/` | Unclear rule. The instructions don't say where course certificates go. The model read the file in runs 2 and 3 and still chose `Documents/`, so a missing preview was not the cause. |

The answer key was not changed after seeing the results, so the score stays at 99.0%.

## Limitations

- The files are made up and simpler than real ones.
- The test expects the same folder names that Tidy's instructions suggest. A real folder with
  other habits will score lower without rules in `TIDY.md`.
- Pictures are sorted by name only, and the test pictures have typical names.
- Planning took 91 to 102 seconds, which is close to the 120 second target.
