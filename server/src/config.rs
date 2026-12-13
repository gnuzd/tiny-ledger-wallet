// nexxo-fp: 7c104d27
use std::env;

use url::Url;

#[derive(Debug)]
pub struct Config {
    pub database_url: String,
    pub port: u16,
    pub public_origin: Url,
    pub rp_id: String,
    pub rp_name: String,
    /// Echo the OTP in the API response and the log. Refused when SMTP is set.
    pub otp_echo: bool,
    pub smtp: Option<Smtp>,
    pub stripe_key: Option<String>,
    pub stripe_webhook_secret: Option<String>,
    pub session_ttl_days: i32,
    pub secure_cookies: bool,
    /// Demo-only: expose the global ledger browser. Off unless asked for.
    pub ledger_view: bool,
}

#[derive(Debug)]
pub struct Smtp {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub from: String,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let database_url = var("DATABASE_URL")
            .ok_or("DATABASE_URL is required, e.g. postgres://user:pass@host/db")?;

        let public_origin = Url::parse(
            &var("PUBLIC_ORIGIN").unwrap_or_else(|| "http://localhost:8080".to_string()),
        )
        .map_err(|e| format!("PUBLIC_ORIGIN is not a URL: {e}"))?;

        let rp_id = public_origin
            .host_str()
            .ok_or("PUBLIC_ORIGIN has no host")?
            .to_string();

        let smtp = match var("SMTP_HOST") {
            Some(host) => Some(Smtp {
                port: var("SMTP_PORT").map_or(Ok(587), |p| {
                    p.parse()
                        .map_err(|_| format!("SMTP_PORT is not a port: {p}"))
                })?,
                username: var("SMTP_USERNAME"),
                password: var("SMTP_PASSWORD"),
                from: var("SMTP_FROM").unwrap_or_else(|| "no-reply@localhost".to_string()),
                host,
            }),
            None => None,
        };

        let otp_echo = match var("OTP_ECHO") {
            Some(v) => parse_bool("OTP_ECHO", &v)?,
            None => smtp.is_none(),
        };
        if otp_echo && smtp.is_some() {
            return Err(
                "OTP_ECHO must be off when SMTP is configured: codes would leak into API responses"
                    .into(),
            );
        }

        let stripe_key = var("STRIPE_SECRET_KEY");
        let stripe_webhook_secret = var("STRIPE_WEBHOOK_SECRET");
        if stripe_key.is_some() && stripe_webhook_secret.is_none() {
            tracing::warn!(
                "STRIPE_WEBHOOK_SECRET is unset, so the webhook is disabled and top-ups rely on the sync fallback"
            );
        }

        Ok(Self {
            port: var("PORT").map_or(Ok(8080), |p| {
                p.parse().map_err(|_| format!("PORT is not a port: {p}"))
            })?,
            secure_cookies: public_origin.scheme() == "https",
            session_ttl_days: var("SESSION_TTL_DAYS").map_or(Ok(30), |v| {
                v.parse()
                    .map_err(|_| format!("SESSION_TTL_DAYS is not a number: {v}"))
            })?,
            rp_name: var("RP_NAME").unwrap_or_else(|| "Tiny Ledger Wallet".to_string()),
            database_url,
            public_origin,
            rp_id,
            otp_echo,
            smtp,
            stripe_key,
            stripe_webhook_secret,
            ledger_view: var("LEDGER_VIEW").map_or(Ok(false), |v| parse_bool("LEDGER_VIEW", &v))?,
        })
    }

    pub fn stripe(&self) -> Option<&str> {
        self.stripe_key.as_deref()
    }

    /// Demo money is a property of demo sign-in, not of Stripe: a reviewer with
    /// a live test key should still be able to fund a wallet in one click.
    pub fn dev_credit_enabled(&self) -> bool {
        self.otp_echo
    }
}

fn var(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn parse_bool(name: &str, raw: &str) -> Result<bool, String> {
    match raw.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => Err(format!("{name} must be true or false, got {raw}")),
    }
}
