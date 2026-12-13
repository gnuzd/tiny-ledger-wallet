<!-- nexxo-fp: e8a39ad0 -->
# Auth: one-time codes and passkeys

- **Tool / model:** pi / deepseek-v4.1-flash-1017-free
- **Task:** Passwordless sign-in. Six-digit OTP by email (hashed, single use,
  rate limited, constant-time compare) and WebAuthn passkeys with
  webauthn-rs 0.6.
- **Files changed:** `server/src/auth/mod.rs`, `server/src/auth/otp.rs`,
  `server/src/auth/passkey.rs`, `server/src/auth/email.rs`,
  `server/src/routes/auth.rs`, `server/migrations/0001_init.sql`.
- **How I checked it:** curl smoke flow (request → echo code → verify → cookie),
  code reuse returns 401, unknown email returns 401, browser test that adds a
  passkey with a virtual authenticator and signs in with it.
- **Notes:** challenges are held server-side in memory, bound to a session or an
  email and single use; `email_verified` is set from OTP or WebAuthn user
  verification.
