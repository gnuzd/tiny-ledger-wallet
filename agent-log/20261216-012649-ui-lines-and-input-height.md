<!-- nexxo-fp: 486e88c2 -->
# One-line amounts, buttons and dates; equal select/input height

- **Tool / model:** pi coding agent / deepseek/deepseek-v4.1-flash-1017-free
- **Task:** Activity rows showed `+` and the amount on two lines on desktop but one
  line on mobile; "Add money" wrapped to two lines on mobile; the ledger date
  ("Dec 15") wrapped; then: a filter `<select>` and `<input>` side by side did not
  share a height.

## What changed

- `frontend/src/routes/wallet/+page.svelte` — Activity amount gets `shrink-0` and
  `whitespace-nowrap`, so it never wraps at any width. The three wallet actions
  (Send / Add money / Request) get `whitespace-nowrap px-2`: 3 equal columns, and
  "Add money" stays on one line at 360px without overflowing (83px button).
- `frontend/src/routes/ledger/+page.svelte` — the date span and the leg amounts
  get `whitespace-nowrap`, so `Dec 15` and `+$7.00` stay on one line.
- `frontend/src/app.css` — `.input` gets `height: 2.75rem; line-height: 1.25rem;`.
  A native select sizes from the system font and came out a couple of pixels
  taller than the input next to it; the fixed height makes every `.input` 44px.

## How it was checked

- Built the SPA and served it from the debug binary (`LEDGER_VIEW=true`) against
  the local Postgres, then drove it with Playwright at 1280, 1024, 390 and 360px:
  - "Add money" renders as 1 line box at every width, no horizontal page
    overflow at 360px.
  - Activity amount is 1 line box; also with `+$999,999.99`.
  - Ledger filter: `select` 44px, `input` 44px, no overflow.
  - Backdated a transaction in the DB so the row reads `Dec 15`: 1 line box at
    360 and 1280px. Screenshots at /tmp/wallet-360.png, /tmp/ledger-360.png.
- `npm run check` — 0 errors, 0 warnings. `scripts/nexxo-fp.sh --check` — ok.
