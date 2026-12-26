//! Real, on-demand receive/send diagnostics for the signed-in mailbox.
//!
//! The button is not cosmetic: it probes the local Rust ESMTP banner, checks the configured
//! outbound transport, samples public MX:25 reachability for direct delivery, and sends a unique
//! Lettre-built test message through the network transport back to the user's own mailbox, then
//! verifies that the message was actually stored in `mail_messages`.

use std::time::{Duration, Instant};

use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use serde::Serialize;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    time::{sleep, timeout},
};

use crate::{
    entity::{mail_messages, mailboxes},
    error::AppResult,
    services::{
        mail_settings::{self, MailRuntimeConfig},
        mailboxes::{self as mailbox_service, UserMailboxView},
        mta_settings, outbound_mail,
    },
    state::AppState,
};

const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const ROUNDTRIP_WAIT: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticCheck {
    pub id: String,
    pub label: String,
    /// `pass` | `warn` | `fail` | `skip`
    pub status: String,
    pub summary: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticReport {
    /// `ok` | `warning` | `error`
    pub status: String,
    pub summary: String,
    pub checked_at: String,
    pub duration_ms: u64,
    pub mailbox: Option<UserMailboxView>,
    pub delivery_mode: String,
    pub checks: Vec<DiagnosticCheck>,
    pub test_message_id: Option<i64>,
    pub test_subject: Option<String>,
}

fn check(
    id: &str,
    label: &str,
    status: &str,
    summary: impl Into<String>,
    detail: impl Into<String>,
) -> DiagnosticCheck {
    DiagnosticCheck {
        id: id.to_string(),
        label: label.to_string(),
        status: status.to_string(),
        summary: summary.into(),
        detail: detail.into(),
    }
}

fn bounded(value: impl Into<String>) -> String {
    value.into().chars().take(600).collect()
}

/// Minimal SMTP server-to-server handshake: read the 220 banner, issue EHLO, consume multiline
/// capabilities, then QUIT. It never sends mail or authenticates, so it is safe as a health probe.
async fn smtp_probe(host: &str, port: u16, helo: &str) -> Result<String, String> {
    let operation = async {
        let stream = TcpStream::connect((host, port))
            .await
            .map_err(|error| format!("连接 {host}:{port} 失败：{error}"))?;
        let mut reader = BufReader::new(stream);
        let mut banner = String::new();
        let read = reader
            .read_line(&mut banner)
            .await
            .map_err(|error| format!("读取 {host}:{port} 欢迎语失败：{error}"))?;
        if read == 0 {
            return Err(format!("{host}:{port} 未返回 SMTP 欢迎语"));
        }
        let banner = banner.trim().to_string();
        if !banner.starts_with("220") {
            return Err(format!("{host}:{port} 未返回 220：{banner}"));
        }
        reader
            .get_mut()
            .write_all(format!("EHLO {helo}\r\n").as_bytes())
            .await
            .map_err(|error| format!("发送 EHLO 失败：{error}"))?;
        let mut capabilities = 0usize;
        loop {
            let mut line = String::new();
            let read = reader
                .read_line(&mut line)
                .await
                .map_err(|error| format!("读取 EHLO 响应失败：{error}"))?;
            if read == 0 {
                return Err("服务器在 EHLO 响应中断开连接".to_string());
            }
            let line = line.trim_end();
            if line == "250" || line.starts_with("250 ") {
                break;
            }
            if !line.starts_with("250-") {
                return Err(format!("EHLO 被拒绝：{line}"));
            }
            capabilities += 1;
            if capabilities > 64 {
                return Err("EHLO 响应行数异常".to_string());
            }
        }
        let _ = reader.get_mut().write_all(b"QUIT\r\n").await;
        Ok(format!(
            "{banner}；EHLO 成功（{} 项扩展能力）",
            capabilities
        ))
    };
    match timeout(PROBE_TIMEOUT, operation).await {
        Ok(result) => result,
        Err(_) => Err(format!(
            "与 {host}:{port} 握手超过 {} 秒",
            PROBE_TIMEOUT.as_secs()
        )),
    }
}

async fn probe_direct_route(
    runtime: &MailRuntimeConfig,
    domain: &str,
    helo: &str,
) -> Result<(String, String), String> {
    let hosts =
        outbound_mail::resolve_mx_hosts(runtime.direct_mx_override.as_deref(), domain).await?;
    let port = runtime.direct_port;
    let mut last_error = "没有可用的 MX 主机".to_string();
    for host in hosts.iter().take(3) {
        match smtp_probe(host, port, helo).await {
            Ok(detail) => return Ok((host.clone(), detail)),
            Err(error) => last_error = error,
        }
    }
    Err(last_error)
}

pub async fn run(state: &AppState, mailbox: &mailboxes::Model) -> AppResult<DiagnosticReport> {
    let started = Instant::now();
    let runtime = mail_settings::load_runtime(&state.db, &state.config).await?;
    let mode = runtime.mode().to_string();
    let checked_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let mut checks = Vec::new();
    let mut test_message_id = None;
    let mut test_subject = None;

    if mailbox.status != mailbox_service::STATUS_ACTIVE {
        checks.push(check(
            "mailbox",
            "发件邮箱",
            "fail",
            "当前邮箱已停用，无法收信或发信。",
            "请管理员在「邮箱管理」中重新启用该邮箱。",
        ));
        return Ok(DiagnosticReport {
            status: "error".to_string(),
            summary: "本次检测未通过：邮箱处于停用状态。".to_string(),
            checked_at,
            duration_ms: started.elapsed().as_millis() as u64,
            mailbox: Some(UserMailboxView::from(mailbox.clone())),
            delivery_mode: mode,
            checks,
            test_message_id,
            test_subject,
        });
    }
    checks.push(check(
        "mailbox",
        "发件邮箱",
        "pass",
        format!("{} 状态正常，已绑定邮箱目录。", mailbox.address),
        "发信时 From 固定为当前登录用户绑定的真实邮箱；本域收件人直接写入其收件箱。",
    ));

    // 1) Inbound: both the runtime switch and a real ESMTP dialogue on the local listener.
    let inbound =
        mta_settings::load(&state.db, &state.config.inbound_smtp, &state.config.mailbox).await?;
    if !inbound.enabled {
        checks.push(check(
            "inbound",
            "收信服务（ESMTP）",
            "fail",
            "后台收信开关处于关闭状态，外部邮件不会被接收。",
            "请管理员在「收信网关」启用真实对外收信后重新检测。",
        ));
    } else {
        let bind = state.config.inbound_smtp.bind.as_str();
        let probe_host = if matches!(bind, "0.0.0.0" | "::" | "[::]") {
            "127.0.0.1"
        } else {
            bind
        };
        let probe_port = state.config.inbound_smtp.port;
        if probe_port == 0 {
            checks.push(check(
                "inbound",
                "收信服务（ESMTP）",
                "fail",
                "入站 SMTP 监听端口未配置。",
                "请配置 INBOUND_SMTP_PORT（生产环境为 25）。",
            ));
        } else {
            match smtp_probe(probe_host, probe_port, &runtime.hostname).await {
                Ok(detail) => checks.push(check(
                    "inbound",
                    "收信服务（ESMTP）",
                    "pass",
                    format!(
                        "本机 Rust ESMTP 在 {probe_host}:{probe_port} 握手成功（对外主机名 {}）。",
                        inbound.hostname
                    ),
                    format!("真实协议探测：{detail}。收件人校验会实时查询邮箱目录并拒绝未知地址。"),
                )),
                Err(error) => checks.push(check(
                    "inbound",
                    "收信服务（ESMTP）",
                    "fail",
                    "无法完成本机 SMTP 握手，收信服务可能未启动或被防火墙拦截。",
                    bounded(error),
                )),
            }
        }
    }

    // 2) Outbound channel configuration and real network probe.
    let mut channel_ready = false;
    let mut can_roundtrip = true;
    match mode.as_str() {
        "relay" => {
            let probe = timeout(
                Duration::from_secs(5),
                outbound_mail::probe_relay_connection(&runtime),
            )
            .await;
            match probe {
                Ok(Ok(true)) => {
                    channel_ready = true;
                    checks.push(check(
                        "outbound_channel",
                        "外发通道（SMTP 中继）",
                        "pass",
                        "Lettre 已连接配置的 SMTP 中继并通过 EHLO 探测。",
                        "外域邮件通过认证中继提交；最终送达取决于中继账号权限与收件方策略。",
                    ));
                }
                Ok(Ok(false)) => checks.push(check(
                    "outbound_channel",
                    "外发通道（SMTP 中继）",
                    "fail",
                    "Lettre 的中继连接测试返回未连接。",
                    "请在后台「发信与诊断配置」检查中继主机、端口、TLS 模式以及账号凭据。",
                )),
                Ok(Err(error)) => checks.push(check(
                    "outbound_channel",
                    "外发通道（SMTP 中继）",
                    "fail",
                    "Lettre 无法连接或认证到 SMTP 中继。",
                    bounded(error),
                )),
                Err(_) => checks.push(check(
                    "outbound_channel",
                    "外发通道（SMTP 中继）",
                    "fail",
                    "SMTP 中继连接探测超过 5 秒。",
                    "请在后台「发信与诊断配置」检查中继主机、端口、TLS 模式以及网络出口。",
                )),
            }
        }
        "direct" => {
            let domain = mailbox
                .address
                .rsplit_once('@')
                .map(|(_, domain)| domain.to_string())
                .unwrap_or_default();
            let probe = timeout(
                Duration::from_secs(6),
                probe_direct_route(&runtime, &domain, &runtime.hostname),
            )
            .await;
            match probe {
                Ok(Ok((host, detail))) => {
                    channel_ready = true;
                    checks.push(check(
                        "outbound_channel",
                        "外发通道（Lettre MX 直投）",
                        "pass",
                        format!(
                            "本域 {domain} 的 MX 指向 {host}，Lettre 到 {}:{} 的 SMTP 握手成功。",
                            host, runtime.direct_port
                        ),
                        format!("真实协议探测：{detail}。"),
                    ));
                }
                Ok(Err(error)) => checks.push(check(
                    "outbound_channel",
                    "外发通道（Lettre MX 直投）",
                    "fail",
                    "无法连接本域 MX，MX 直投出站路径不可用。",
                    bounded(error),
                )),
                Err(_) => checks.push(check(
                    "outbound_channel",
                    "外发通道（Lettre MX 直投）",
                    "fail",
                    "本域 MX 出站探测超过 6 秒。",
                    "请检查 DNS MX 解析与出站 TCP 25 是否可达。",
                )),
            }
            if runtime.direct_mx_override.is_some() {
                checks.push(check(
                    "external_route",
                    "外域直投抽样",
                    "skip",
                    "当前使用受控 MX 路由（MAIL_DIRECT_MX_OVERRIDE），跳过公网抽样。",
                    "受控路由用于测试或指定网关，不能代表任意公网收件域的可达性。",
                ));
            } else if let Some(probe_domain) = runtime.diagnostic_probe_domain.clone() {
                let canary = timeout(Duration::from_secs(5), async {
                    let hosts = outbound_mail::resolve_mx_hosts(None, &probe_domain).await?;
                    let port = runtime.direct_port;
                    let mut last_error = "没有可用的 MX 主机".to_string();
                    for host in hosts.iter().take(2) {
                        match smtp_probe(host, port, &runtime.hostname).await {
                            Ok(detail) => return Ok::<_, String>((host.clone(), detail)),
                            Err(error) => last_error = error,
                        }
                    }
                    Err(last_error)
                })
                .await;
                match canary {
                    Ok(Ok((host, _detail))) => checks.push(check(
                        "external_route",
                        "外域直投抽样",
                        "pass",
                        format!(
                            "已成功连接外网探测域 {probe_domain} 的 MX（{host}）{} 端口。",
                            runtime.direct_port
                        ),
                        "抽样通过说明当前公网出站 25 可达；不同收件域仍可能因反垃圾策略拒收。",
                    )),
                    Ok(Err(error)) => checks.push(check(
                        "external_route",
                        "外域直投抽样",
                        "warn",
                        format!(
                            "无法连接外网探测域 {probe_domain} 的 MX:{}，外域直投可能被云服务器拦截。",
                            runtime.direct_port
                        ),
                        format!(
                            "抽样错误：{}。若需向公网邮箱发信，请申请解封出站 TCP/{}，或在后台改配认证 SMTP 中继。",
                            bounded(error),
                            runtime.direct_port
                        ),
                    )),
                    Err(_) => checks.push(check(
                        "external_route",
                        "外域直投抽样",
                        "warn",
                        format!(
                            "探测 {probe_domain} 的公网 MX:{} 超时，外域直投可能不可用。",
                            runtime.direct_port
                        ),
                        "请检查出站 TCP/25 或配置认证 SMTP 中继；本站域收发闭环不受此抽样结果影响。",
                    )),
                }
            } else {
                checks.push(check(
                    "external_route",
                    "外域直投抽样",
                    "skip",
                    "管理员已关闭外网 MX 抽样探测。",
                    "可在后台「发信与诊断配置」填写一个外网探测域名重新启用；真实本站域收发闭环仍会执行。",
                ));
            }
        }
        _ => {
            can_roundtrip = false;
            checks.push(check(
                "outbound_channel",
                "外发通道",
                "warn",
                "未配置 SMTP 中继或 MX 直投，仅本站用户之间可以收发。",
                "请在后台「发信与诊断配置」选择认证 SMTP 中继或 Lettre MX 直投，并保存后重新检测。",
            ));
        }
    }

    // 3) End-to-end loopback: actually build a Lettre message, send it over the network to the
    // server's own MX/relay, and verify it was accepted into this user's inbox.
    if !can_roundtrip {
        checks.push(check(
            "roundtrip",
            "真实收发闭环",
            "skip",
            "未配置外发通道，未发送测试邮件。",
            "网页端向本站其他有效用户投递仍由数据库直投完成。",
        ));
    } else if mode == "relay" && !channel_ready {
        checks.push(check(
            "roundtrip",
            "真实收发闭环",
            "skip",
            "SMTP 中继不可用，无法执行网络收发闭环。",
            "先修复上方中继连接失败项，再重新检测。",
        ));
    } else {
        let token = nanoid::nanoid!(10);
        let subject = format!("[收发信自检] {token}");
        test_subject = Some(subject.clone());
        let now_text = chrono::Local::now().format("%Y-%m-%d %H:%M:%S %:z");
        let body_text = format!(
            "这是一封由 Hhzx Blog 网页邮局「检测收发信」按钮触发的自动测试邮件。\n\n\
             发件邮箱：{address}\n\
             收件邮箱：{address}\n\
             发件通道：{channel}\n\
             测试编号：{token}\n\
             生成时间：{now_text}\n\n\
             这封邮件由 Rust Lettre 构造并通过真实 SMTP 网络投递回本站 MX，只有被本邮箱收件箱成功保存后才算检测通过。\n\
             你可以保留或删除这封测试邮件。",
            address = mailbox.address,
            channel = outbound_mail::delivery_mode_description(&mode),
        );
        match outbound_mail::send_diagnostic_mail(state, mailbox, &subject, &body_text).await {
            Ok(message_id) => {
                let deadline = Instant::now() + ROUNDTRIP_WAIT;
                let delivered = loop {
                    let found = mail_messages::Entity::find()
                        .filter(mail_messages::Column::MailboxId.eq(mailbox.id))
                        .filter(mail_messages::Column::Subject.eq(&subject))
                        .order_by_desc(mail_messages::Column::Id)
                        .one(&state.db)
                        .await?;
                    if found.is_some() || Instant::now() >= deadline {
                        break found;
                    }
                    sleep(Duration::from_millis(250)).await;
                };
                match delivered {
                    Some(row) => {
                        test_message_id = Some(row.id);
                        checks.push(check(
                            "roundtrip",
                            "真实收发闭环",
                            "pass",
                            format!(
                                "Lettre 已通过 {} 发出测试邮件，且已真实送达本邮箱收件箱（邮件 #{}）。",
                                outbound_mail::delivery_mode_description(&mode),
                                row.id
                            ),
                            format!(
                                "测试主题：{subject}；Message-ID：{}。可在收件箱打开或删除这封测试邮件。",
                                message_id
                            ),
                        ));
                    }
                    None => checks.push(check(
                        "roundtrip",
                        "真实收发闭环",
                        "warn",
                        "Lettre 已将测试邮件提交给发信通道，但 8 秒内尚未在本邮箱收件箱查到。",
                        format!(
                            "测试主题：{subject}。SMTP 中继可能异步投递；稍后查看收件箱，或确认中继能把本站域邮件投递回来。"
                        ),
                    )),
                }
            }
            Err(error) => checks.push(check(
                "roundtrip",
                "真实收发闭环",
                "fail",
                "Lettre 未能通过当前外发通道送出测试邮件。",
                bounded(error),
            )),
        }
    }

    let has_fail = checks.iter().any(|item| item.status == "fail");
    let has_warn = checks.iter().any(|item| item.status == "warn");
    let (status, summary) = if has_fail {
        ("error", "检测未通过：存在失败项，请展开下方明细处理。")
    } else if has_warn {
        if test_message_id.is_some() {
            (
                "warning",
                "本站域真实收发闭环正常；外发通道或公网可达性存在警告项，请查看明细。",
            )
        } else {
            ("warning", "基础检测完成，有需要处理的警告项，请查看明细。")
        }
    } else {
        ("ok", "所有检测通过，收信与发信链路工作正常。")
    };
    Ok(DiagnosticReport {
        status: status.to_string(),
        summary: summary.to_string(),
        checked_at,
        duration_ms: started.elapsed().as_millis() as u64,
        mailbox: Some(UserMailboxView::from(mailbox.clone())),
        delivery_mode: mode,
        checks,
        test_message_id,
        test_subject,
    })
}
