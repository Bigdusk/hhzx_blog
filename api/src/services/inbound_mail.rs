use std::{io, net::SocketAddr, sync::Arc, time::Duration};

use mailparse::{DispositionType, MailAddr, MailHeaderMap, ParsedMail, addrparse, parse_mail};
use sea_orm::{ActiveModelTrait, Set, TransactionTrait};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::{Semaphore, oneshot},
    task::JoinHandle,
    time::timeout,
};

use crate::{
    entity::mail_messages,
    error::{AppError, AppResult},
    services::{
        mail_attachments as attachment_service,
        mail_settings::{self, MailLimits},
        mailboxes as mailbox_service,
        mta_settings::{self, InboundRuntimeConfig},
    },
    state::AppState,
    utils::now,
};

const MAX_COMMAND_LINE: usize = 4096;
const MAX_CONCURRENT_CONNECTIONS: usize = 256;
/// MySQL `TEXT` stores up to 64 KiB; keep a little room for the truncation notice.
const BODY_STORAGE_BYTE_LIMIT: usize = 60_000;

/// Result of parsing an inbound RFC 5322 / MIME message. The raw SMTP envelope is merged in when
/// the parsed message is persisted for each accepted local recipient.
#[derive(Debug, Clone)]
pub struct ParsedInboundMessage {
    pub message_id: Option<String>,
    pub subject: String,
    pub from_name: Option<String>,
    pub from_email: String,
    pub body_text: String,
    pub body_html: Option<String>,
    pub preview: String,
    pub attachment_names: Vec<String>,
    pub attachments: Vec<attachment_service::NewAttachment>,
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

fn truncate_utf8_bytes(value: &str, max_bytes: usize) -> String {
    if value.len() <= max_bytes {
        return value.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    let mut truncated = value[..end].to_string();
    truncated.push_str("\n\n…（正文过长，已截断保存）");
    truncated
}

fn collapse_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_from_header(raw: &str) -> (Option<String>, String) {
    if let Ok(list) = addrparse(raw)
        && let Some(info) = list
            .into_inner()
            .into_iter()
            .find_map(|address| match address {
                MailAddr::Single(info) => Some(info),
                MailAddr::Group(_) => None,
            })
    {
        let name = info
            .display_name
            .map(|value| collapse_whitespace(&value))
            .filter(|value| !value.is_empty());
        if !info.addr.trim().is_empty() {
            return (name, info.addr.trim().to_string());
        }
    }
    let trimmed = raw.trim();
    if let Some(start) = trimmed.find('<')
        && let Some(relative_end) = trimmed[start + 1..].find('>')
    {
        let end = start + 1 + relative_end;
        let name = collapse_whitespace(trimmed[..start].trim().trim_matches('"'));
        let email = trimmed[start + 1..end].trim().to_string();
        return ((!name.is_empty()).then_some(name), email);
    }
    (None, trimmed.to_string())
}

pub(crate) fn html_to_text(html: &str) -> String {
    let mut output = String::new();
    // Scan linearly and keep a single lowercase copy for tag lookups. In particular, remember when
    // no closing '>' remains anywhere in the input so a flood of unmatched '<' cannot turn the
    // parser into repeated full-suffix scans (quadratic CPU).
    let lower_html = html.to_ascii_lowercase();
    let mut closing_bracket_available = html.contains('>');
    let mut index = 0;
    while index < html.len() {
        let rest = &html[index..];
        let Some(character) = rest.chars().next() else {
            break;
        };
        if character == '<' && closing_bracket_available {
            if let Some(close_relative) = html[index + 1..].find('>') {
                let close = index + 1 + close_relative;
                let tag = lower_html[index + 1..close].trim();
                let tag_name = tag
                    .trim_start_matches('/')
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim_end_matches('/');
                if matches!(
                    tag_name,
                    "br" | "p"
                        | "div"
                        | "li"
                        | "tr"
                        | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "h5"
                        | "h6"
                        | "hr"
                        | "blockquote"
                        | "pre"
                ) && !output.ends_with('\n')
                {
                    output.push('\n');
                }
                if !tag.starts_with('/')
                    && matches!(tag_name, "script" | "style" | "head" | "title")
                {
                    let end_marker = format!("</{tag_name}");
                    if let Some(end_start) = lower_html[close + 1..].find(&end_marker) {
                        let after_end = close + 1 + end_start;
                        if let Some(tag_end) = html[after_end..].find('>') {
                            index = after_end + tag_end + 1;
                            continue;
                        }
                    }
                    break;
                }
                index = close + 1;
                continue;
            } else {
                closing_bracket_available = false;
            }
        }
        if character == '&' {
            // Locate the ASCII semicolon in raw bytes so a 12-byte window can never cut through a
            // multi-byte UTF-8 character. Slicing below uses only ASCII boundaries.
            let entity_limit = (index + 12).min(html.len());
            if let Some(relative_semicolon) = html.as_bytes()[index + 1..entity_limit]
                .iter()
                .position(|byte| *byte == b';')
            {
                let semicolon = index + 1 + relative_semicolon;
                let decoded = match &html[index..=semicolon] {
                    "&nbsp;" => Some(' '),
                    "&amp;" => Some('&'),
                    "&lt;" => Some('<'),
                    "&gt;" => Some('>'),
                    "&quot;" => Some('"'),
                    "&#39;" | "&apos;" => Some('\''),
                    _ => None,
                };
                if let Some(decoded) = decoded {
                    output.push(decoded);
                    index = semicolon + 1;
                    continue;
                }
            }
        }
        output.push(character);
        index += character.len_utf8();
    }
    output
        .lines()
        .map(collapse_whitespace)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn collect_body_parts(
    part: &ParsedMail<'_>,
    texts: &mut Vec<String>,
    htmls: &mut Vec<String>,
    attachment_names: &mut Vec<String>,
    attachments: &mut Vec<attachment_service::NewAttachment>,
    stored_attachment_bytes: &mut usize,
    limits: &MailLimits,
) {
    if !part.subparts.is_empty() {
        for subpart in &part.subparts {
            collect_body_parts(
                subpart,
                texts,
                htmls,
                attachment_names,
                attachments,
                stored_attachment_bytes,
                limits,
            );
        }
        return;
    }
    let disposition = part.get_content_disposition();
    let content_type = part.ctype.mimetype.to_ascii_lowercase();
    let filename = disposition
        .params
        .get("filename")
        .cloned()
        .or_else(|| part.ctype.params.get("filename").cloned());
    let is_attachment =
        matches!(disposition.disposition, DispositionType::Attachment) || filename.is_some();
    if is_attachment {
        let fallback_name = format!("attachment-{}.bin", attachments.len() + 1);
        let cleaned_name = filename
            .as_deref()
            .map(collapse_whitespace)
            .filter(|name| !name.is_empty())
            .unwrap_or(fallback_name);
        let display_name = truncate_chars(&cleaned_name, 160);
        if !display_name.is_empty() {
            attachment_names.push(display_name);
        }
        // Decode the transfer encoding, while refusing to persist attachments that would make
        // external mail an unbounded disk-filling primitive. Bounded messages above the limit
        // remain readable; only the attachment payload is omitted.
        if attachments.len() < limits.inbound_max_attachments
            && let Ok(data) = part.get_body_raw()
            && let Some(normalized) = attachment_service::inbound_attachment(
                filename.as_deref(),
                &content_type,
                data,
                attachments.len(),
                limits.inbound_max_single_bytes,
            )
            && stored_attachment_bytes.saturating_add(normalized.data.len())
                <= limits.inbound_max_total_bytes
        {
            *stored_attachment_bytes += normalized.data.len();
            attachments.push(normalized);
        }
        return;
    }
    if content_type == "text/plain"
        && let Ok(body) = part.get_body()
        && !body.trim().is_empty()
    {
        texts.push(body);
    } else if content_type == "text/html"
        && let Ok(body) = part.get_body()
        && !body.trim().is_empty()
    {
        htmls.push(body);
    }
}

/// Parse headers, MIME transfer encoding and charsets into the fields shown in the inbox.
/// Malformed messages never panic: whatever mailparse can recover is stored, with a lossy UTF-8
/// body fallback when no MIME text part can be decoded.
pub fn parse_inbound_message(raw: &[u8]) -> ParsedInboundMessage {
    parse_inbound_message_with_limits(raw, &MailLimits::default())
}

pub fn parse_inbound_message_with_limits(raw: &[u8], limits: &MailLimits) -> ParsedInboundMessage {
    let mut message_id = None;
    let mut subject = String::new();
    let mut from_name = None;
    let mut from_email = String::new();
    let mut body_text = String::new();
    let mut body_html = None;
    let mut attachment_names = Vec::new();
    let mut attachments = Vec::new();
    let mut stored_attachment_bytes = 0usize;

    if let Ok(parsed) = parse_mail(raw) {
        let headers = parsed.get_headers();
        subject = collapse_whitespace(&headers.get_first_value("Subject").unwrap_or_default());
        message_id = headers
            .get_first_value("Message-ID")
            .map(|value| collapse_whitespace(&value))
            .filter(|value| !value.is_empty());
        let (name, email) = parse_from_header(&headers.get_first_value("From").unwrap_or_default());
        from_name = name;
        from_email = collapse_whitespace(&email);

        let mut texts = Vec::new();
        let mut htmls = Vec::new();
        collect_body_parts(
            &parsed,
            &mut texts,
            &mut htmls,
            &mut attachment_names,
            &mut attachments,
            &mut stored_attachment_bytes,
            limits,
        );
        body_text = texts
            .into_iter()
            .map(|text| text.replace("\r\n", "\n").replace('\r', "\n"))
            .collect::<Vec<_>>()
            .join("\n\n");
        body_text = body_text.trim().to_string();
        let joined_html = htmls
            .into_iter()
            .map(|html| html.trim().to_string())
            .filter(|html| !html.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if !joined_html.is_empty() {
            body_html = Some(joined_html);
        }
    }

    if body_text.is_empty()
        && let Some(html) = &body_html
    {
        body_text = html_to_text(html);
    }
    if body_text.is_empty() && body_html.is_none() {
        body_text = String::from_utf8_lossy(raw).trim().to_string();
    }
    if subject.is_empty() {
        subject = "（无主题）".to_string();
    }
    if from_email.is_empty() {
        from_email = "unknown@unknown".to_string();
    }

    let preview_source = if body_text.trim().is_empty() {
        body_html.as_deref().map(html_to_text).unwrap_or_default()
    } else {
        body_text.clone()
    };
    let preview = truncate_chars(&collapse_whitespace(&preview_source), 280);

    ParsedInboundMessage {
        message_id: message_id.map(|value| truncate_chars(&value, 255)),
        subject: truncate_chars(&subject, 500),
        from_name: from_name.map(|value| truncate_chars(&value, 255)),
        from_email: truncate_chars(&from_email, 320),
        body_text: truncate_utf8_bytes(&body_text, BODY_STORAGE_BYTE_LIMIT),
        body_html: body_html.map(|value| truncate_utf8_bytes(&value, BODY_STORAGE_BYTE_LIMIT)),
        preview,
        attachment_names,
        attachments,
    }
}

#[derive(Debug, Clone)]
struct AcceptedRecipient {
    address: String,
    mailbox_id: i64,
}

/// Persist one copy of the message per accepted local recipient inside a single transaction.
async fn store_message(
    state: &AppState,
    envelope_sender: &str,
    recipients: &[AcceptedRecipient],
    raw: &[u8],
    remote_addr: &str,
) -> AppResult<Vec<i64>> {
    // MIME parsing and HTML-to-text conversion are CPU-bound; keep them off Tokio's async workers.
    let raw_for_parse = raw.to_vec();
    let limits = mail_settings::load_runtime(&state.db, &state.config)
        .await?
        .limits;
    let parsed = tokio::task::spawn_blocking(move || {
        parse_inbound_message_with_limits(&raw_for_parse, &limits)
    })
    .await
    .map_err(|error| AppError::Internal(error.into()))?;
    let timestamp = now();
    let from_email = if parsed.from_email == "unknown@unknown" && !envelope_sender.is_empty() {
        truncate_chars(envelope_sender, 320)
    } else {
        parsed.from_email.clone()
    };
    let sender = if envelope_sender.is_empty() {
        from_email.clone()
    } else {
        truncate_chars(envelope_sender, 320)
    };
    // Persist content-addressed blobs before opening the database transaction. Download metadata
    // is added per recipient inside that transaction so failures cannot leave an orphan row.
    let mut stored_attachments = Vec::with_capacity(parsed.attachments.len());
    for attachment in &parsed.attachments {
        let storage_key = attachment_service::store_blob(state, &attachment.data).await?;
        stored_attachments.push((attachment.clone(), storage_key));
    }
    let txn = state.db.begin().await?;
    let mut ids = Vec::with_capacity(recipients.len());
    for recipient in recipients {
        let created = mail_messages::ActiveModel {
            id: sea_orm::NotSet,
            mailbox_id: Set(recipient.mailbox_id),
            message_id: Set(parsed.message_id.clone()),
            sender: Set(sender.clone()),
            from_name: Set(parsed.from_name.clone()),
            from_email: Set(from_email.clone()),
            to_email: Set(recipient.address.clone()),
            subject: Set(parsed.subject.clone()),
            preview: Set(parsed.preview.clone()),
            body_text: Set(parsed.body_text.clone()),
            body_html: Set(parsed.body_html.clone()),
            size_bytes: Set(raw.len() as i64),
            remote_addr: Set(Some(truncate_chars(remote_addr, 64))),
            read_at: Set(None),
            received_at: Set(Some(timestamp)),
        }
        .insert(&txn)
        .await?;
        attachment_service::bind_to_inbox(&txn, created.id, &stored_attachments).await?;
        ids.push(created.id);
    }
    txn.commit().await?;
    Ok(ids)
}

/// Read until LF while bounding the line length. Returns `None` on a clean EOF with no bytes.
async fn read_limited_line<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    max_len: usize,
) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    loop {
        let (found_newline, consumed) = {
            let available = reader.fill_buf().await?;
            if available.is_empty() {
                if line.is_empty() {
                    return Ok(None);
                }
                return Ok(Some(line));
            }
            if let Some(position) = available.iter().position(|byte| *byte == b'\n') {
                if line.len() + position > max_len {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "SMTP line too long",
                    ));
                }
                line.extend_from_slice(&available[..position]);
                (true, position + 1)
            } else {
                if line.len() + available.len() > max_len {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "SMTP line too long",
                    ));
                }
                line.extend_from_slice(available);
                (false, available.len())
            }
        };
        reader.consume(consumed);
        if found_newline {
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            return Ok(Some(line));
        }
    }
}

async fn read_with_timeout(
    reader: &mut BufReader<TcpStream>,
    timeout_secs: u64,
    max_len: usize,
) -> io::Result<Option<Vec<u8>>> {
    match timeout(
        Duration::from_secs(timeout_secs),
        read_limited_line(reader, max_len),
    )
    .await
    {
        Ok(result) => result,
        Err(_) => Err(io::Error::new(io::ErrorKind::TimedOut, "SMTP read timeout")),
    }
}

async fn send_raw(reader: &mut BufReader<TcpStream>, data: &str) -> io::Result<()> {
    let stream = reader.get_mut();
    stream.write_all(data.as_bytes()).await?;
    stream.flush().await
}

async fn reply(reader: &mut BufReader<TcpStream>, line: &str) -> io::Result<()> {
    send_raw(reader, &format!("{line}\r\n")).await
}

fn safe_token(value: &str, max_chars: usize) -> String {
    value
        .chars()
        .filter(|character| character.is_ascii_graphic())
        .take(max_chars)
        .collect()
}

/// Parse `FROM:<address> [params]` / `TO:<address> [params]` and return the mailbox path.
fn parse_path_argument(argument: &str, keyword: &str) -> Option<String> {
    let trimmed = argument.trim();
    if trimmed.len() <= keyword.len() {
        return None;
    }
    let (head, rest) = trimmed.split_at(keyword.len());
    if !head.eq_ignore_ascii_case(keyword) {
        return None;
    }
    let rest = rest.trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('<')?;
    let end = rest.find('>')?;
    let path = rest[..end].trim();
    if path.contains(['<', '>', '\r', '\n']) {
        return None;
    }
    Some(path.to_string())
}

fn valid_mail_from(path: &str) -> bool {
    if path.is_empty() {
        return true;
    }
    if path.len() > 320
        || path
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return false;
    }
    let Some((local, domain)) = path.rsplit_once('@') else {
        return false;
    };
    !local.is_empty() && !domain.is_empty() && !domain.starts_with('.') && !domain.ends_with('.')
}

fn received_header(hostname: &str, helo: &str, peer: SocketAddr, id: &str) -> String {
    let date = chrono::Utc::now().format("%a, %d %b %Y %H:%M:%S +0000");
    format!(
        "Received: from {helo} ([{ip}]) by {hostname} with ESMTP id {id}; {date}\r\n",
        ip = peer.ip()
    )
}

async fn handle_connection(
    state: AppState,
    stream: TcpStream,
    peer: SocketAddr,
    runtime: Arc<InboundRuntimeConfig>,
) -> io::Result<()> {
    let _ = stream.set_nodelay(true);
    let config = runtime.as_ref();
    let hostname = config.hostname.clone();
    let mut reader = BufReader::new(stream);
    reply(
        &mut reader,
        &format!("220 {hostname} ESMTP Hhzx Inbound Mail"),
    )
    .await?;

    let mut helo: Option<String> = None;
    let mut mail_from: Option<String> = None;
    let mut recipients: Vec<AcceptedRecipient> = Vec::new();

    loop {
        let line = match read_with_timeout(&mut reader, config.timeout_secs, MAX_COMMAND_LINE).await
        {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(error) if error.kind() == io::ErrorKind::TimedOut => {
                let _ = reply(&mut reader, "421 4.4.2 Connection timed out").await;
                break;
            }
            Err(_) => {
                let _ = reply(&mut reader, "500 5.5.2 Line too long or malformed command").await;
                break;
            }
        };
        let text = String::from_utf8_lossy(&line);
        let trimmed = text.trim();
        if trimmed.is_empty() {
            reply(&mut reader, "500 5.5.2 Empty command").await?;
            continue;
        }
        let (verb, argument) = match trimmed.split_once(char::is_whitespace) {
            Some((verb, argument)) => (verb.to_ascii_uppercase(), argument.trim()),
            None => (trimmed.to_ascii_uppercase(), ""),
        };

        match verb.as_str() {
            "EHLO" => {
                if argument.is_empty() {
                    reply(&mut reader, "501 5.5.4 EHLO requires a domain").await?;
                    continue;
                }
                let client = safe_token(argument, 200);
                helo = Some(client.clone());
                mail_from = None;
                recipients.clear();
                send_raw(
                    &mut reader,
                    &format!(
                        "250-{hostname} greets {client}\r\n250-SIZE {}\r\n250-8BITMIME\r\n250 HELP\r\n",
                        config.max_message_bytes
                    ),
                )
                .await?;
            }
            "HELO" => {
                if argument.is_empty() {
                    reply(&mut reader, "501 5.5.4 HELO requires a domain").await?;
                    continue;
                }
                helo = Some(safe_token(argument, 200));
                mail_from = None;
                recipients.clear();
                reply(&mut reader, &format!("250 {hostname}")).await?;
            }
            "MAIL" => {
                if helo.is_none() {
                    reply(&mut reader, "503 5.5.1 Send EHLO/HELO first").await?;
                    continue;
                }
                let Some(path) = parse_path_argument(argument, "FROM") else {
                    reply(&mut reader, "501 5.5.4 Syntax: MAIL FROM:<address>").await?;
                    continue;
                };
                if !valid_mail_from(&path) {
                    reply(&mut reader, "501 5.1.7 Invalid sender address").await?;
                    continue;
                }
                mail_from = Some(path);
                recipients.clear();
                reply(&mut reader, "250 2.1.0 Sender OK").await?;
            }
            "RCPT" => {
                if mail_from.is_none() {
                    reply(&mut reader, "503 5.5.1 Need MAIL FROM before RCPT TO").await?;
                    continue;
                }
                let Some(path) = parse_path_argument(argument, "TO") else {
                    reply(&mut reader, "501 5.5.4 Syntax: RCPT TO:<address>").await?;
                    continue;
                };
                if path.is_empty() || path.len() > 255 || !path.contains('@') {
                    reply(&mut reader, "501 5.1.3 Invalid recipient address").await?;
                    continue;
                }
                let address = path.trim().to_ascii_lowercase();
                if recipients.iter().any(|item| item.address == address) {
                    reply(&mut reader, "250 2.1.5 Recipient OK").await?;
                    continue;
                }
                if recipients.len() >= config.max_recipients {
                    reply(&mut reader, "452 4.5.3 Too many recipients").await?;
                    continue;
                }
                match mailbox_service::find_active_by_address(&state.db, &address).await {
                    Ok(Some(mailbox)) => {
                        recipients.push(AcceptedRecipient {
                            address: address.clone(),
                            mailbox_id: mailbox.id,
                        });
                        reply(&mut reader, "250 2.1.5 Recipient OK").await?;
                    }
                    Ok(None) => {
                        // Only active managed mailboxes are valid destinations. This also rejects
                        // relaying to arbitrary external domains.
                        reply(&mut reader, "550 5.1.1 Mailbox unavailable").await?;
                    }
                    Err(error) => {
                        tracing::warn!(error = ?error, "inbound SMTP recipient lookup failed");
                        reply(&mut reader, "451 4.3.0 Temporary lookup failure").await?;
                    }
                }
            }
            "DATA" => {
                if mail_from.is_none() {
                    reply(&mut reader, "503 5.5.1 Need MAIL FROM before DATA").await?;
                    continue;
                }
                if recipients.is_empty() {
                    reply(&mut reader, "503 5.5.1 Need RCPT TO before DATA").await?;
                    continue;
                }
                reply(&mut reader, "354 End data with <CR><LF>.<CR><LF>").await?;

                let mut raw = Vec::new();
                let mut too_large = false;
                let mut complete = false;
                let line_limit = config.max_message_bytes.max(1024).saturating_add(1024);
                loop {
                    match read_with_timeout(&mut reader, config.timeout_secs, line_limit).await {
                        Ok(Some(mut line)) => {
                            if line == b"." {
                                complete = true;
                                break;
                            }
                            if too_large {
                                continue;
                            }
                            if line.starts_with(b".") {
                                line.remove(0);
                            }
                            if raw.len().saturating_add(line.len()).saturating_add(2)
                                > config.max_message_bytes
                            {
                                too_large = true;
                                raw.clear();
                                continue;
                            }
                            raw.extend_from_slice(&line);
                            raw.extend_from_slice(b"\r\n");
                        }
                        Ok(None) => break,
                        Err(error) if error.kind() == io::ErrorKind::TimedOut => {
                            let _ = reply(&mut reader, "421 4.4.2 Connection timed out").await;
                            return Ok(());
                        }
                        Err(_) => {
                            let _ =
                                reply(&mut reader, "552 5.3.4 Message too large or line too long")
                                    .await;
                            return Ok(());
                        }
                    }
                }
                if !complete {
                    return Ok(());
                }
                if too_large {
                    reply(
                        &mut reader,
                        "552 5.3.4 Message size exceeds fixed maximum message size",
                    )
                    .await?;
                    mail_from = None;
                    recipients.clear();
                    continue;
                }

                let envelope_sender = mail_from.clone().unwrap_or_default();
                let helo_value = helo.clone().unwrap_or_else(|| "unknown".to_string());
                let header = received_header(&hostname, &helo_value, peer, &nanoid::nanoid!(12));
                let mut full_message = Vec::with_capacity(header.len() + raw.len());
                full_message.extend_from_slice(header.as_bytes());
                full_message.extend_from_slice(&raw);

                match store_message(
                    &state,
                    &envelope_sender,
                    &recipients,
                    &full_message,
                    &peer.ip().to_string(),
                )
                .await
                {
                    Ok(ids) => {
                        tracing::info!(
                            message_ids = ?ids,
                            recipients = recipients.len(),
                            bytes = full_message.len(),
                            peer = %peer,
                            "inbound email accepted and stored"
                        );
                        reply(&mut reader, "250 2.0.0 Message accepted for delivery").await?;
                    }
                    Err(error) => {
                        tracing::error!(error = ?error, "failed to store inbound email");
                        reply(&mut reader, "451 4.3.0 Temporary storage failure").await?;
                    }
                }
                mail_from = None;
                recipients.clear();
            }
            "RSET" => {
                mail_from = None;
                recipients.clear();
                reply(&mut reader, "250 2.0.0 Reset state").await?;
            }
            "NOOP" => {
                reply(&mut reader, "250 2.0.0 OK").await?;
            }
            "VRFY" => {
                reply(
                    &mut reader,
                    "252 2.5.2 Cannot VRFY user, but will accept message",
                )
                .await?;
            }
            "HELP" => {
                reply(
                    &mut reader,
                    "214 2.0.0 Commands: EHLO HELO MAIL RCPT DATA RSET NOOP VRFY HELP QUIT",
                )
                .await?;
            }
            "QUIT" => {
                reply(
                    &mut reader,
                    &format!("221 2.0.0 {hostname} closing connection"),
                )
                .await?;
                break;
            }
            _ => {
                reply(
                    &mut reader,
                    "502 5.5.1 Command not implemented (plain SMTP only)",
                )
                .await?;
            }
        }
    }
    Ok(())
}

/// Accept connections with a runtime settings snapshot until shutdown is signalled. Exposed so
/// tests can bind an ephemeral port with `TcpListener::bind("127.0.0.1:0")`.
pub async fn serve_with_config(
    listener: TcpListener,
    state: AppState,
    runtime: Arc<InboundRuntimeConfig>,
    mut shutdown: oneshot::Receiver<()>,
) {
    let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT_CONNECTIONS));
    loop {
        tokio::select! {
            _ = &mut shutdown => {
                tracing::debug!("inbound SMTP listener shutting down for reconfiguration");
                break;
            }
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, peer)) => {
                        let Ok(permit) = semaphore.clone().try_acquire_owned() else {
                            drop(stream);
                            continue;
                        };
                        let state = state.clone();
                        let runtime = runtime.clone();
                        tokio::spawn(async move {
                            let _permit = permit;
                            if let Err(error) = handle_connection(state, stream, peer, runtime).await {
                                tracing::debug!(error = ?error, peer = %peer, "inbound SMTP connection closed");
                            }
                        });
                    }
                    Err(error) => {
                        tracing::warn!(error = ?error, "inbound SMTP accept failed");
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
            }
        }
    }
}

/// Long-running supervisor started by `main`. It polls the admin-editable inbound settings (and
/// wakes immediately on admin updates), publishes the shared Postfix runtime file, and hot-starts,
/// stops or reconfigures the Rust inbound SMTP listener without restarting the API process.
pub async fn run_supervised(state: AppState) {
    let mut listener_task: Option<(InboundRuntimeConfig, oneshot::Sender<()>, JoinHandle<()>)> =
        None;
    let mut last_file_written: Option<mta_settings::InboundSettings> = None;

    loop {
        match mta_settings::load(&state.db, &state.config.inbound_smtp, &state.config.mailbox).await
        {
            Ok(settings) => {
                if last_file_written.as_ref() != Some(&settings) {
                    if let Some(path) = &state.config.mta_runtime_file {
                        match mta_settings::write_runtime_file(
                            path,
                            &settings,
                            state.config.inbound_smtp.port,
                        )
                        .await
                        {
                            Ok(()) => {
                                tracing::info!(path = %path.display(), "MTA runtime settings synced for Postfix");
                                last_file_written = Some(settings.clone());
                            }
                            Err(error) => {
                                tracing::warn!(error = ?error, "failed to write MTA runtime settings file; will retry");
                            }
                        }
                    } else {
                        last_file_written = Some(settings.clone());
                    }
                }

                let runtime = settings.runtime();
                let needs_reconfigure = match &listener_task {
                    Some((current, _, _)) => !settings.enabled || current != &runtime,
                    None => settings.enabled,
                };
                if needs_reconfigure {
                    if let Some((_, shutdown, handle)) = listener_task.take() {
                        let _ = shutdown.send(());
                        let _ = timeout(Duration::from_secs(3), handle).await;
                    }
                    if settings.enabled {
                        let address = format!(
                            "{}:{}",
                            state.config.inbound_smtp.bind, state.config.inbound_smtp.port
                        );
                        match TcpListener::bind(&address).await {
                            Ok(listener) => {
                                let (shutdown, shutdown_rx) = oneshot::channel();
                                let task_state = state.clone();
                                let runtime_for_task = Arc::new(runtime.clone());
                                let handle = tokio::spawn(async move {
                                    serve_with_config(
                                        listener,
                                        task_state,
                                        runtime_for_task,
                                        shutdown_rx,
                                    )
                                    .await;
                                });
                                tracing::info!(
                                    address = %address,
                                    hostname = %runtime.hostname,
                                    max_message_bytes = runtime.max_message_bytes,
                                    max_recipients = runtime.max_recipients,
                                    timeout_secs = runtime.timeout_secs,
                                    "inbound SMTP server listening"
                                );
                                listener_task = Some((runtime, shutdown, handle));
                            }
                            Err(error) => {
                                tracing::error!(error = ?error, address = %address, "failed to bind inbound SMTP listener; will retry");
                                listener_task = None;
                            }
                        }
                    } else {
                        tracing::info!("inbound SMTP listener stopped by admin setting");
                    }
                }
            }
            Err(error) => {
                tracing::warn!(error = ?error, "failed to load inbound mail settings; keeping previous listener");
            }
        }
        tokio::select! {
            _ = state.inbound_notify.notified() => {}
            _ = tokio::time::sleep(Duration::from_secs(2)) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        html_to_text, parse_from_header, parse_inbound_message, parse_inbound_message_with_limits,
    };
    use crate::services::mail_settings::MailLimits;

    #[test]
    fn parses_encoded_subject_multipart_and_dot_unstuffed_plain_text() {
        let raw = concat!(
            "From: =?UTF-8?B?5byg5LiJ?= <zhangsan@example.com>\r\n",
            "To: alice@mail.example.com\r\n",
            "Subject: =?UTF-8?B?6aqM6K+B56CB?=\r\n",
            "Message-ID: <abc123@example.com>\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/alternative; boundary=\"b1\"\r\n",
            "\r\n",
            "--b1\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n",
            "Content-Transfer-Encoding: quoted-printable\r\n",
            "\r\n",
            "Hello =E4=BD=A0=E5=A5=BD\r\n",
            "--b1\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "\r\n",
            "<p>Hello <b>HTML</b></p>\r\n",
            "--b1--\r\n"
        );
        let parsed = parse_inbound_message(raw.as_bytes());
        assert_eq!(parsed.from_name.as_deref(), Some("张三"));
        assert_eq!(parsed.from_email, "zhangsan@example.com");
        assert_eq!(parsed.subject, "验证码");
        assert!(parsed.body_text.contains("Hello 你好"));
        assert!(parsed.body_html.as_deref().unwrap().contains("<b>HTML</b>"));
        assert_eq!(parsed.message_id.as_deref(), Some("<abc123@example.com>"));
        assert!(parsed.attachment_names.is_empty());
    }

    #[test]
    fn derives_readable_text_from_html_and_lists_attachments() {
        let raw = concat!(
            "From: Robot <robot@example.com>\r\n",
            "Subject: HTML only\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/mixed; boundary=b\r\n",
            "\r\n",
            "--b\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "\r\n",
            "<html><head><style>.x{color:red}</style></head><body><p>Hello&nbsp;<b>world</b></p><script>alert(1)</script></body></html>\r\n",
            "--b\r\n",
            "Content-Type: application/pdf\r\n",
            "Content-Disposition: attachment; filename=\"report.pdf\"\r\n",
            "Content-Transfer-Encoding: base64\r\n",
            "\r\n",
            "JVBERi0xLjQK\r\n",
            "--b--\r\n"
        );
        let parsed = parse_inbound_message(raw.as_bytes());
        assert_eq!(parsed.from_name.as_deref(), Some("Robot"));
        assert!(parsed.body_text.contains("Hello"));
        assert!(parsed.body_text.contains("world"));
        assert!(!parsed.body_text.contains("alert"));
        assert!(!parsed.body_text.contains("color"));
        assert_eq!(parsed.attachment_names, vec!["report.pdf".to_string()]);
        assert_eq!(parsed.attachments.len(), 1);
        assert_eq!(parsed.attachments[0].filename, "report.pdf");
        assert_eq!(parsed.attachments[0].content_type, "application/pdf");
        assert_eq!(parsed.attachments[0].data, b"%PDF-1.4\n");
        assert!(parsed.preview.contains("Hello"));
    }

    #[test]
    fn malformed_or_empty_messages_fall_back_without_panicking() {
        let parsed = parse_inbound_message(b"not an rfc822 message");
        assert_eq!(parsed.subject, "（无主题）");
        assert_eq!(parsed.from_email, "unknown@unknown");
        assert!(parsed.body_text.contains("not an rfc822 message"));
        assert!(html_to_text("<p>one<br>two &amp; three</p>").contains("one"));
    }

    #[test]
    fn inbound_attachment_policy_comes_from_runtime_limits() {
        let raw = concat!(
            "From: Robot <robot@example.com>\r\n",
            "Subject: Parameterized attachment limits\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/mixed; boundary=b\r\n",
            "\r\n",
            "--b\r\n",
            "Content-Type: text/plain\r\n",
            "\r\n",
            "Body text\r\n",
            "--b\r\n",
            "Content-Type: application/octet-stream\r\n",
            "Content-Disposition: attachment; filename=first.bin\r\n",
            "Content-Transfer-Encoding: base64\r\n",
            "\r\n",
            "YQ==\r\n",
            "--b\r\n",
            "Content-Type: application/octet-stream\r\n",
            "Content-Disposition: attachment; filename=second.bin\r\n",
            "Content-Transfer-Encoding: base64\r\n",
            "\r\n",
            "Yg==\r\n",
            "--b--\r\n"
        );
        let default = parse_inbound_message(raw.as_bytes());
        assert_eq!(default.attachments.len(), 2);
        let limits = MailLimits {
            inbound_max_attachments: 1,
            ..MailLimits::default()
        };
        let limited = parse_inbound_message_with_limits(raw.as_bytes(), &limits);
        assert_eq!(limited.attachments.len(), 1);
        assert_eq!(limited.attachments[0].filename, "first.bin");
        assert_eq!(limited.attachments[0].data, b"a");
        assert_eq!(limited.attachment_names.len(), 2);

        let no_single = MailLimits {
            inbound_max_single_bytes: 0,
            ..MailLimits::default()
        };
        assert!(
            parse_inbound_message_with_limits(raw.as_bytes(), &no_single)
                .attachments
                .is_empty()
        );
    }

    #[test]
    fn hostile_from_and_multibyte_html_never_panic() {
        assert_eq!(parse_from_header("x>y<z").1, "x>y<z");
        assert_eq!(
            parse_from_header("Name <safe@example.com>").1,
            "safe@example.com"
        );
        // The old byte-window implementation sliced inside the final multi-byte character.
        assert_eq!(html_to_text("<p>&你好世界</p>"), "&你好世界");
        assert_eq!(html_to_text("R&D是 R&amp;D"), "R&D是 R&D");
    }

    #[test]
    fn unmatched_open_angles_are_processed_as_plain_text() {
        let input = "<".repeat(100_000);
        let output = html_to_text(&input);
        assert_eq!(output.len(), input.len());
        assert!(output.bytes().all(|byte| byte == b'<'));
    }
}
