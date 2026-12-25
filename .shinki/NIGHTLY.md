# CrySirror Nightly

The scheduled workflow runs on shinki at 16:00 UTC (00:00 Beijing time). Its inputs are the exact
shinki revision (including the pinned CoreKit workflow) and xmoezzz/main.
The upstream commit in .shinki/attribution.json is the explicit merge base,
even when the stable sync was squashed. Maintain the adapter on shinki.
Resolve replay conflicts there and update the base only after reviewing
the complete downstream delta. Never merge generated changes back to shinki.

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

The sync step uses Python 3.11 or later. Source conflicts require a reviewed
shinki integration of the adapter delta against a new attribution base. For the
independent addition of zip 9.10.1, the replay accepts only the reviewed
registry identity and dependency difference. It keeps upstream's Windows
binding and the SDK's zopfli feature. Other lock conflicts fail closed.
Run `python -m unittest discover -s .shinki -p test_nightly.py` before
changing that rule. Validate the candidate with Cargo's locked metadata
in a separate worktree before adopting another dependency resolution.

The PSD selective-color exception is limited to three reviewed file blobs.
Upstream chroma weighting supersedes the neutral guard. Replay retains the
Shinki gray regression assertion and upstream gradient dithering. A change
to any of the three files during a conflict requires review. Remove this
exception once the attribution base includes the upstream correction.
