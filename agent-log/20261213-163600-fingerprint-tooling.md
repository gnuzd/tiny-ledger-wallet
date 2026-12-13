<!-- nexxo-fp: 90fd0819 -->
# Build fingerprint tooling

- **Tool / model:** pi / deepseek-v4.1-flash-1017-free
- **Task given:** One script that stamps the `nexxo-fp` marker into every file the
  repository tracks, and verifies it, so no agent hand-computes hashes and drift
  is a build failure.
- **Files changed:** `scripts/nexxo-fp.sh`; stamped every tracked file.
- **How I checked my work:**
  - `scripts/nexxo-fp.sh --check` exits 0 on the stamped tree.
  - Mutating one marker to `deadbeef` made the same command exit 1 and print the
    expected and actual marker, so CI fails on drift.
  - Verified the file mode survives stamping (the first version replaced the file
    with a 0600 temp; it now rewrites in place).
  - The hash depends on the path only, as the brief specifies, so content edits
    never invalidate a marker.
- **Note:** the marker is path-based, so "the file changed" is not a fingerprint
  failure. Drift means the marker no longer matches the path or was deleted.
