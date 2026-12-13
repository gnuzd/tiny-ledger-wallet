// nexxo-fp: 3d5deb8b
use lettre::{
    Message, SmtpTransport, Transport,
    message::{Mailbox, header::ContentType},
    transport::smtp::authentication::Credentials,
};

use crate::config::Smtp;

/// Delivery happens on a blocking worker: lettre's SMTP transport is blocking
/// and a sign-in request must not hold an async worker while a mail server
/// thinks about it.
pub async fn send_code(smtp: &Smtp, to: &str, code: &str) -> Result<(), String> {
    let host = smtp.host.clone();
    let port = smtp.port;
    let username = smtp.username.clone();
    let password = smtp.password.clone();
    let from = smtp.from.clone();
    let to = to.to_string();
    let code = code.to_string();

    tokio::task::spawn_blocking(move || {
        let mut builder = SmtpTransport::relay(&host)
            .map_err(|e| format!("SMTP_HOST {host}: {e}"))?
            .port(port);
        if let (Some(username), Some(password)) = (username, password) {
            builder = builder.credentials(Credentials::new(username, password));
        }
        let mailer = builder.build();

        let sender: Mailbox = from
            .parse()
            .map_err(|e| format!("SMTP_FROM {from:?}: {e}"))?;
        let message = Message::builder()
            .from(sender)
            .to(to
                .parse::<Mailbox>()
                .map_err(|e| format!("recipient {to:?}: {e}"))?)
            .subject("Your Tiny Ledger Wallet sign-in code")
            .header(ContentType::TEXT_PLAIN)
            .body(format!(
                "Your sign-in code is {code}.\n\nIt expires in five minutes and can be used once.\n\
                 If you did not ask for it, you can ignore this email.\n"
            ))
            .map_err(|e| format!("compose message: {e}"))?;

        mailer
            .send(&message)
            .map(|_| ())
            .map_err(|e| format!("send via {host}:{port}: {e}"))
    })
    .await
    .map_err(|e| format!("smtp worker: {e}"))?
}
