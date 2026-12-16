# CrySirror Nightly

The scheduled workflow runs on Shinki at 16:00 UTC (00:00 Beijing time). Its inputs are the exact
Shinki revision (including the pinned CoreKit workflow) and xmoezzz/main.
The upstream commit in .shinki/attribution.json is the explicit merge base,
even when the stable sync was squashed. Maintain the adapter on Shinki.
Resolve replay conflicts there and update the base only after reviewing
the complete downstream delta. Never merge generated changes back to Shinki.

The nightly branch records generated candidates and both source parents.
Unchanged inputs reuse the candidate. Published candidates skip compilation.
Failed builds can be retried without moving a tag. Only verified Linux x64,
Windows x64 and Android arm64 packages are published as GitHub prereleases.
Metadata discovery still requires catalog review. No commercial game files
are used by CI. A passing build does not imply gameplay verification.

For a local dry run, fetch upstream main with its history and run
`python .shinki/nightly.py HEAD FETCH_HEAD ""` from the repository root.
Pass the previous nightly commit as the final argument for an incremental run.
The script writes Git objects using a temporary index and prints the new SHA.
