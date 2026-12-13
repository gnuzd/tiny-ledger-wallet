<!-- nexxo-fp: ddec654b -->
# Frontend: SvelteKit wallet

- **Tool / model:** pi / deepseek-v4.1-flash-1017-free
- **Task:** Sign-in page, wallet (balance, send, add money, request, activity),
  settings (passkeys), public payment page. SvelteKit 3 static SPA with
  Tailwind 4, served behind a proxy that forwards `/api`.
- **Files changed:** `frontend/` (routes, `src/lib/{api,money,session.svelte,webauthn}.ts`,
  `app.css`, `vite.config.ts`, `tsconfig.json`, `package.json`).
- **How I checked it:** `npm run check` (0 errors), `npm run build`, then the
  Playwright suite in `frontend/e2e/app.spec.ts`.
- **Notes:** SvelteKit 3 removed `$lib`; imports use `#lib`. Kit needs
  `types: ["node", "$app/types"]` and explicit `paths` for `#lib`.
