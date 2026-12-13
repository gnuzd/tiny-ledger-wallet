<!-- nexxo-fp: 1dabaebe -->
# Scaffold governance files

- **Tool / model:** pi / deepseek-v4.1-flash-1017-free
- **Task given:** Create the repository governance layer the brief requires: AGENTS.md
  with a real Luhn-valid candidate code, a CLAUDE.md pointer, an Apache-2.0
  license, a .gitignore, and a README skeleton that states the promised shape.
- **Files changed:** `AGENTS.md`, `CLAUDE.md`, `LICENSE`, `.gitignore`, `README.md`.
- **How I checked my work:**
  - Generated the candidate code with a Luhn implementation and verified it
    separately (`9155410194312612` sums to a multiple of 10).
  - Recomputed a fingerprint by hand against the brief's command:
    `printf '%s' "NX-9155410194312612:web/src/routes/+page.svelte" | shasum -a 256 | cut -c1-8`
    gives `a2b770d9`, which matches the marker in that file.
  - `LICENSE` is the verbatim Apache-2.0 text downloaded from apache.org, and is
    exempt from fingerprints because a comment would alter the license text.
