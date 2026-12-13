<!-- nexxo-fp: 906f4c7b -->
# Motion, Stripe checkout fix, and demo funding

- Tool and model: pi / deepseek-v4.1-flash-1017-free
- Task: (1) Add restrained motion where it explains a change and never animate the
  balance, (2) make the real Stripe checkout work on this account, (3) let a reviewer
  fund a wallet in one click even when Stripe is configured, and keep the header
  reachable on long pages.
- Files changed: `frontend/src/routes/wallet/+page.svelte`,
  `frontend/src/routes/pay/[slug]/+page.svelte`, `frontend/src/routes/+layout.svelte`,
  `frontend/src/app.css`, `frontend/src/lib/motion.ts`, `server/src/config.rs`,
  `server/src/routes/stripe.rs`, `scripts/dev.sh`, `README.md`.
- How I checked my work: `npm run check`, `cargo test`, the three Playwright tests
  against both the dev server and the composed stack, and by hand: a real
  `POST /api/topups` returned a `cs_test_…` session and the Stripe API reported it
  `open` with `amount_total 2500` and the expected `success_url`.
- Where the human had to step in: they supplied the Stripe test key and asked why the
  dev server showed no checkout option (it never loaded `.env`). They asked for the
  sticky header. I removed a Playwright test that drove `checkout.stripe.com`: Stripe's
  custom checkout renders a nested Apple Pay iframe that cannot be automated reliably,
  so the card path is documented as verified by hand.
