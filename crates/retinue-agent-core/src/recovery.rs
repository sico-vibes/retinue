//! Provider failure evidence shared by adapters and the daemon. Never logs input.
use crate::RecoveryHintKind;
use chrono::{DateTime, Datelike, Duration, FixedOffset, Local, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Timelike, Utc};
use chrono_tz::{Tz, TZ_VARIANTS};
use serde_json::Value;

/// What a crash is called, whichever agent it was: `provider_recovery` below and the
/// daemon's `retry::note_failure` know one by these words.
const CRASHED: &str = "process exited unexpectedly";

/// What an adapter reports when its process ended during a turn: who it was and, when
/// it is known, how it ended (25 December 2026, R1-10).
pub fn crash_message(agent: &str, ending: Option<&str>) -> String {
    format!("{agent} {CRASHED}{}", ending.map(|ending| format!(" ({ending})")).unwrap_or_default())
}

/// Match documented error codes and specific failure phrases, never a generic
/// mention of quota. Call only on an error payload, not model output.
pub fn provider_recovery(value: &Value) -> Option<RecoveryHintKind> {
    let raw = value.to_string().to_ascii_lowercase();
    if blocked_at_the_edge(&raw) {
        return Some(RecoveryHintKind::Overloaded);
    }
    if says_busy(&raw) && (status(value, 0) == Some(429) || has_word(&raw, "429") || raw.contains("too many requests")) {
        return Some(RecoveryHintKind::Overloaded);
    }
    if status(value, 0) == Some(401)
        || ["unauthorized", "authentication_error", "sign-in expired"]
            .iter()
            .any(|s| raw.contains(s))
    {
        return Some(RecoveryHintKind::AuthRequired);
    }
    if status(value, 0) == Some(429)
        || [
            "ratelimitexceeded",
            "usagelimitexceeded",
            "usage_limit_reached",
            "rate_limit_error",
            "rate limit exceeded",
            "rate limited",
            "too many requests",
            "you've hit your limit",
            "usage limit reached",
            "usage limit exceeded",
            "rate_limit_exceeded",
            "usage_limit_exceeded",
            "rate limit reached",
            "quota exceeded",
            "quota_exceeded",
            "insufficient_quota",
            "you’re out of extra usage",
            "you're out of extra usage",
            "hit your usage limit",
        ]
        .iter()
        .any(|s| raw.contains(s))
        || names_a_spent_limit(&raw)
    {
        return Some(RecoveryHintKind::RateLimited);
    }
    if status(value, 0).is_some_and(|n| (500..=599).contains(&n))
        || [
            "serveroverloaded",
            "overloaded_error",
            "stream disconnected",
            "stream closed unexpectedly",
            CRASHED,
            "connection reset",
            "connection closed",
            "connection was closed",
            "tls handshake",
            "http 500",
            "internal_server_error",
            "internal server error",
            "service unavailable",
            "http 502",
            "http 503",
            "http 504",
        ]
        .iter()
        .any(|s| raw.contains(s))
        || sign_in_unverified(&raw)
    {
        return Some(RecoveryHintKind::Overloaded);
    }
    None
}

/// A network guard (Cloudflare) refused the request before the provider saw it. Claude
/// Code calls every 403 a failed sign-in, but the sign-in is fine and a later try works.
pub fn blocked_at_the_edge(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    has_word(&text, "403")
        && ["cloudflare", "attention required", "just a moment"].iter().any(|mark| text.contains(mark))
}

fn has_word(text: &str, wanted: &str) -> bool {
    text.split(|ch: char| !ch.is_ascii_alphanumeric()).any(|word| word == wanted)
}

/// Whether a 429 is about the service and not this account: some gateways answer it when
/// they are overloaded, and only the body tells the two apart (T3 Code bb572855,
/// 24 December 2026). Anything that names a limit or a quota stays a usage limit.
fn says_busy(raw: &str) -> bool {
    raw.contains("not your usage limit")
        || (["overloaded", "server_error", "capacity"].iter().any(|word| raw.contains(word))
            && !["limit", "quota"].iter().any(|word| raw.contains(word)))
}

/// The subscription limits, which arrive as a sentence with no status: "You've hit your
/// session limit", "hit your 5-hour limit", "Weekly limit reached", "The usage limit
/// has been reached".
fn names_a_spent_limit(raw: &str) -> bool {
    // The sentence is read inside its JSON, where the next field can follow it with no
    // space, so the word ends at the first mark after it (24 December 2026).
    let is_limit = |word: &str| word.split(|ch: char| !ch.is_ascii_alphanumeric()).find(|part| !part.is_empty()) == Some("limit");
    raw.split("hit your ").skip(1).any(|rest| rest.split_whitespace().take(3).any(is_limit))
        || ["session", "weekly", "5-hour", "usage"].iter().any(|window| {
            raw.contains(&format!("{window} limit reached")) || raw.contains(&format!("{window} limit has been reached"))
        })
}

/// Claude Code ended at its start because it could not use its sign-in. It may be over, or
/// another Claude Code process may be renewing it: only `claude auth status` can say.
pub fn sign_in_unverified(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    ["verify your sign-in with anthropic", "your claude session has expired"].iter().any(|evidence| text.contains(evidence))
}

/// The provider refuses the conversation's own history, so every later message in the
/// same provider session fails the same way. Exact sentences only.
pub fn history_refused(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    [
        "no tool call found for",
        "no tool output found for",
        "duplicate item found with id",
        "tool_use ids were found without tool_result",
        "unexpected `tool_use_id` found in `tool_result`",
        "could not process image",
        "image dimensions exceed",
        "image exceeds 5 mb",
        "too many images",
        "text content blocks must be non-empty",
        "appears to violate our usage policy",
    ]
    .iter()
    .any(|evidence| text.contains(evidence))
}

fn status(value: &Value, depth: usize) -> Option<i64> {
    if depth > 6 {
        return None;
    }
    let object = value.as_object()?;
    [
        "status",
        "statusCode",
        "httpStatusCode",
        "api_error_status",
        "code",
    ]
    .iter()
    .filter_map(|key| object.get(*key))
    .filter_map(|v| v.as_i64().or_else(|| v.as_str()?.parse().ok()))
    .find(|n| (100..=599).contains(n))
    .or_else(|| object.values().find_map(|child| status(child, depth + 1)))
}

fn field<'a>(value: &'a Value, names: &[&str], depth: usize) -> Option<&'a Value> {
    if depth > 6 {
        return None;
    }
    if let Some(array) = value.as_array() {
        return array.iter().find_map(|v| field(v, names, depth + 1));
    }
    let object = value.as_object()?;
    object
        .iter()
        .find_map(|(key, value)| {
            names
                .iter()
                .any(|name| key.eq_ignore_ascii_case(name))
                .then_some(value)
        })
        .or_else(|| {
            object
                .values()
                .find_map(|child| field(child, names, depth + 1))
        })
}

fn number(value: &Value, names: &[&str]) -> Option<i64> {
    let v = field(value, names, 0)?;
    v.as_i64().or_else(|| v.as_str()?.parse().ok())
}

/// Keep expired windows negative: callers must never turn them into an
/// immediate retry. Provider absolute reset times take precedence over waits.
pub fn provider_retry_after(value: &Value, now_epoch: i64) -> Option<i64> {
    if let Some(reset) = field(
        value,
        &["resetsAt", "resetAt", "resets_at", "reset_at", "reset_time"],
        0,
    ) {
        let epoch = reset.as_i64().or_else(|| {
            let raw = reset.as_str()?;
            raw.parse().ok().or_else(|| {
                chrono::DateTime::parse_from_rfc3339(raw)
                    .ok()
                    .map(|t| t.timestamp())
            })
        })?;
        let epoch = if epoch > 10_000_000_000 {
            epoch / 1000
        } else {
            epoch
        };
        return Some(epoch.saturating_sub(now_epoch));
    }
    number(
        value,
        &[
            "retry_after",
            "retryAfter",
            "retry_after_secs",
            "retryAfterSecs",
            "retryAfterSeconds",
            "retry-after",
        ],
    )
}

/// How far ahead a reset read from a provider's sentence may be. Anything
/// further is refused rather than trusted (a provider sentence is a hint, not a
/// date on a contract).
const MAX_TEXT_RESET_DAYS: i64 = 8;

/// A usage-limit reset read from the provider's own sentence: "try again at
/// 8:47 PM", "at 20:47", "resets 3pm", "on Dec 31 at 9:00 AM", "in 2 hours 13
/// minutes", "in 45m", or "resets 3pm (America/New_York)" when that is this
/// computer's own IANA zone. Strict: only whole, unambiguous shapes are read,
/// in this computer's local time zone unless the sentence names UTC or this
/// computer's own zone, and only the next future occurrence within eight days.
/// Call only when the failure is already a usage limit and no structured reset
/// time was given.
pub fn provider_reset_from_text(text: &str, now: DateTime<Local>) -> Option<DateTime<Utc>> {
    let local_zone = iana_time_zone::get_timezone().ok().and_then(|name| parse_iana_zone(&name));
    let parsed = parse_reset_text(text)?;
    let now_local = now.naive_local();
    resolve_reset(parsed, now.with_timezone(&Utc), now_local, local_zone, |naive| match Local.from_local_datetime(&naive) {
        LocalResult::Single(value) => Some(value.with_timezone(&Utc)),
        _ => None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParsedReset {
    After(Duration),
    At { date: Option<(u32, u32)>, time: NaiveTime, zone: ParsedZone },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParsedZone {
    Local,
    Fixed(i32),
    Iana(Tz),
}

type ResetResolver<'a> = Box<dyn Fn(NaiveDateTime) -> Option<DateTime<Utc>> + 'a>;

fn parse_iana_zone(token: &str) -> Option<Tz> {
    let token = token.trim().trim_matches(|ch: char| matches!(ch, '(' | ')' | '[' | ']' | ',' | '.'));
    if !token.contains('/') { return None; }
    TZ_VARIANTS.iter().copied().find(|zone| zone.name().eq_ignore_ascii_case(token))
}

fn parse_reset_text(text: &str) -> Option<ParsedReset> {
    let lower = text.to_ascii_lowercase();
    // Relative waits: "in 2 hours 13 minutes", "in 45m".
    let mut from = 0usize;
    let relative = if lower.starts_with("in ") { Some(0usize) } else { None };
    if let Some(at) = relative {
        if let Some(duration) = parse_duration_clause(&lower[at + 3..]) {
            return Some(ParsedReset::After(duration));
        }
    }
    while let Some(found) = lower[from..].find(" in ") {
        let start = from + found + 4;
        if let Some(duration) = parse_duration_clause(&lower[start..]) {
            return Some(ParsedReset::After(duration));
        }
        from = start;
    }
    // Absolute times follow a reset word only: a bare " at " or " on " can
    // read a time that is not a reset ("You hit your usage limit at 3:00 PM").
    // Longer, more specific anchors are tried first so "resets at 3pm" is not
    // read from the shorter "resets " anchor.
    const ANCHORS: &[&str] = &[
        "try again at ", "try again on ", "try again ", "resets at ", "resets on ", "resets ",
        "reset at ", "reset on ", "reset ", "available at ", "available on ", "available ",
        "back at ", "back on ", "back ",
    ];
    for anchor in ANCHORS {
        let mut search = 0usize;
        while let Some(found) = lower[search..].find(anchor) {
            let start = search + found + anchor.len();
            if let Some(parsed) = parse_absolute_clause(&lower[start..]) {
                return Some(parsed);
            }
            search = start;
            if search >= lower.len() { break; }
        }
    }
    None
}

/// One absolute reset after an anchor: an optional date ("on Dec 31"), an
/// optional "at", the time, and an optional explicit UTC/GMT zone. Nothing else
/// may follow in the same clause.
fn parse_absolute_clause(rest: &str) -> Option<ParsedReset> {
    // `p.m.` and `a.m.` carry dots that would otherwise end the clause.
    let normalised = rest
        .replace("a.m.", "am")
        .replace("p.m.", "pm")
        .replace("a.m", "am")
        .replace("p.m", "pm");
    let clause: String = normalised
        .chars()
        .take_while(|ch| !matches!(ch, '.' | '!' | '?' | ';' | '\n' | '\r'))
        .collect();
    let tokens: Vec<String> = clause
        .split_whitespace()
        .map(|token| token.trim_matches(|ch: char| matches!(ch, '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | ',' | '!' | '?')).to_owned())
        .filter(|token| !token.is_empty())
        .collect();
    let mut at = 0usize;
    if tokens.get(at).map(String::as_str) == Some("on") { at += 1; }
    let mut date = None;
    if let Some(month) = tokens.get(at).and_then(|token| month_number(token)) {
        let day_token = tokens.get(at + 1)?;
        let day = day_number(day_token)?;
        let valid = (1..=12).contains(&month)
            && NaiveDate::from_ymd_opt(2000, month, day).is_some();
        if !valid { return None; }
        date = Some((month, day));
        at += 2;
    }
    if tokens.get(at).map(String::as_str) == Some("at") { at += 1; }
    let first = tokens.get(at)?.as_str();
    let second = tokens.get(at + 1).map(String::as_str);
    let (time, consumed) = parse_time_token(first, second)?;
    at += consumed;
    let zone = parse_zone_tokens(&tokens[at..])?;
    Some(ParsedReset::At { date, time, zone })
}

fn month_number(token: &str) -> Option<u32> {
    const MONTHS: &[&str] = &[
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let token = token.trim_end_matches('.');
    if token.len() < 3 { return None; }
    let prefix: String = token.chars().take(3).collect();
    MONTHS.iter().position(|month| *month == prefix).map(|index| index as u32 + 1).filter(|_| {
        // Only whole months and full names: "december" or "dec", never "decade".
        const FULL: &[&str] = &[
            "january", "february", "march", "april", "may", "june", "july", "august",
            "september", "october", "november", "december",
        ];
        token == prefix || FULL.contains(&token)
    })
}

fn day_number(token: &str) -> Option<u32> {
    let digits: String = token.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() || digits.len() > 2 { return None; }
    let suffix = &token[digits.len()..];
    if !matches!(suffix, "" | "st" | "nd" | "rd" | "th") { return None; }
    digits.parse::<u32>().ok().filter(|day| (1..=31).contains(day))
}

/// A time token ("8:47", "20:47", "03:15:20", "3pm", "8:47PM") and an optional
/// separate am/pm token after it. Returns the time and how many tokens it took.
fn parse_time_token(first: &str, next: Option<&str>) -> Option<(NaiveTime, usize)> {
    let first = first.trim();
    let next_marker = next.and_then(marker_of);
    let (body, marker, consumed) = if let Some(marker) = next_marker {
        (first, Some(marker), 2)
    } else if let Some((body, marker)) = split_marker(first) {
        (body, Some(marker), 1)
    } else {
        (first, None, 1)
    };
    let mut parts = body.split(':');
    let hour_text = parts.next()?;
    let minute_text = parts.next();
    let second_text = parts.next();
    if parts.next().is_some() { return None; }
    if hour_text.is_empty() || !hour_text.bytes().all(|b| b.is_ascii_digit()) || hour_text.len() > 2 { return None; }
    let hour: u32 = hour_text.parse().ok()?;
    let minute: u32 = match minute_text {
        Some(text) if text.len() == 2 && text.bytes().all(|b| b.is_ascii_digit()) => text.parse().ok()?,
        Some(_) => return None,
        None => {
            // "3pm" is a time; a bare "3" is ambiguous.
            marker?;
            0
        }
    };
    let second: u32 = match second_text {
        Some(text) if text.len() == 2 && text.bytes().all(|b| b.is_ascii_digit()) => text.parse().ok()?,
        Some(_) => return None,
        None => 0,
    };
    if minute > 59 || second > 59 { return None; }
    let (hour, minute) = match marker {
        Some(is_pm) => {
            if !(1..=12).contains(&hour) { return None; }
            let hour = match (hour, is_pm) {
                (12, false) => 0,
                (12, true) => 12,
                (hour, false) => hour,
                (hour, true) => hour + 12,
            };
            (hour, minute)
        }
        None => {
            // A 24-hour clock time needs its leading zero: "20:47" and "09:05"
            // are unambiguous, "8:47" could be morning or evening.
            if hour_text.len() != 2 || hour > 23 { return None; }
            (hour, minute)
        }
    };
    let time = NaiveTime::from_hms_opt(hour, minute, second)?;
    Some((time, consumed))
}

fn marker_of(token: &str) -> Option<bool> {
    match token.trim_matches('.').to_ascii_lowercase().as_str() {
        "am" => Some(false),
        "pm" => Some(true),
        _ => None,
    }
}

fn split_marker(token: &str) -> Option<(&str, bool)> {
    let lower = token.to_ascii_lowercase();
    if lower.ends_with("am") && token.len() > 2 { return Some((&token[..token.len() - 2], false)); }
    if lower.ends_with("pm") && token.len() > 2 { return Some((&token[..token.len() - 2], true)); }
    None
}

/// An optional explicit zone: only whole unambiguous names are read (UTC, GMT,
/// Z, a UTC/GMT offset, or an IANA name that is this computer's own zone).
/// Zone abbreviations such as EST or CST are refused because they name several
/// zones.
fn parse_zone_tokens(tokens: &[String]) -> Option<ParsedZone> {
    if tokens.is_empty() { return Some(ParsedZone::Local); }
    if tokens.len() != 1 { return None; }
    let raw = tokens[0].trim_matches(|ch: char| matches!(ch, '(' | ')' | ',' | '.'));
    let zone = raw.to_ascii_lowercase();
    if matches!(zone.as_str(), "utc" | "gmt" | "z") { return Some(ParsedZone::Fixed(0)); }
    if let Some(rest) = zone.strip_prefix("utc").or_else(|| zone.strip_prefix("gmt")) {
        let (sign, body) = match rest.chars().next()? {
            '+' => (1i32, &rest[1..]),
            '-' => (-1i32, &rest[1..]),
            _ => return None,
        };
        let (hours, minutes) = match body.split_once(':') {
            Some((hours, minutes)) => (hours, minutes),
            None => (body, "0"),
        };
        if hours.is_empty() || hours.len() > 2 || minutes.len() > 2 { return None; }
        if !hours.bytes().all(|b| b.is_ascii_digit()) || !minutes.bytes().all(|b| b.is_ascii_digit()) { return None; }
        let hours: i32 = hours.parse().ok()?;
        let minutes: i32 = minutes.parse().ok()?;
        if hours > 14 || minutes > 59 { return None; }
        let offset = sign * (hours * 3600 + minutes * 60);
        FixedOffset::east_opt(offset)?;
        return Some(ParsedZone::Fixed(offset));
    }
    Some(ParsedZone::Iana(parse_iana_zone(raw)?))
}

/// "in <number> <unit> ...": whole numbers only, descending or repeated units
/// summed, at least one unit, positive and at most eight days.
fn parse_duration_clause(rest: &str) -> Option<Duration> {
    let clause: String = rest
        .chars()
        .take_while(|ch| !matches!(ch, '.' | '!' | '?' | ';' | '\n' | '\r'))
        .collect();
    let mut pending: Option<i64> = None;
    let mut seconds: i64 = 0;
    let mut any = false;
    for raw in clause.split_whitespace() {
        let token = raw.trim_matches(|ch: char| matches!(ch, ',' | '(' | ')' | '"' | '\''));
        if token.is_empty() { continue; }
        if token.eq_ignore_ascii_case("and") {
            if pending.is_some() { return None; }
            continue;
        }
        if token.bytes().all(|b| b.is_ascii_digit()) {
            if pending.is_some() { return None; }
            let number: i64 = token.parse().ok().filter(|n| (0..=1_000_000).contains(n))?;
            pending = Some(number);
            continue;
        }
        let digits: String = token.chars().take_while(char::is_ascii_digit).collect();
        let (number, unit) = if digits.is_empty() {
            // A bare unit word takes the number before it.
            (pending.take()?, token.to_ascii_lowercase())
        } else {
            if pending.is_some() { return None; }
            (digits.parse().ok().filter(|n| (0..=1_000_000).contains(n))?, token[digits.len()..].to_ascii_lowercase())
        };
        if unit.is_empty() { return None; }
        let unit_secs = match unit.as_str() {
            "s" | "sec" | "secs" | "second" | "seconds" => 1,
            "m" | "min" | "mins" | "minute" | "minutes" => 60,
            "h" | "hr" | "hrs" | "hour" | "hours" => 3600,
            "d" | "day" | "days" => 86_400,
            _ => return None,
        };
        seconds = seconds.checked_add(number.checked_mul(unit_secs)?)?;
        any = true;
    }
    if pending.is_some() || !any || seconds <= 0 { return None; }
    if seconds > MAX_TEXT_RESET_DAYS * 86_400 { return None; }
    Some(Duration::seconds(seconds))
}

fn resolve_reset(
    parsed: ParsedReset,
    now_utc: DateTime<Utc>,
    now_local: NaiveDateTime,
    local_zone: Option<Tz>,
    local: impl Fn(NaiveDateTime) -> Option<DateTime<Utc>>,
) -> Option<DateTime<Utc>> {
    let latest = now_utc + Duration::days(MAX_TEXT_RESET_DAYS);
    match parsed {
        ParsedReset::After(duration) => {
            if duration <= Duration::zero() || duration > Duration::days(MAX_TEXT_RESET_DAYS) { return None; }
            Some(now_utc + duration)
        }
        ParsedReset::At { date, time, zone } => {
            let (reference, resolve): (NaiveDateTime, ResetResolver<'_>) = match zone {
                ParsedZone::Fixed(offset) => {
                    let offset = FixedOffset::east_opt(offset)?;
                    (
                        now_utc.with_timezone(&offset).naive_local(),
                        Box::new(move |naive: NaiveDateTime| offset.from_local_datetime(&naive).single().map(|value| value.with_timezone(&Utc))),
                    )
                }
                ParsedZone::Iana(zone) => {
                    // Another IANA zone is not this computer's zone and is refused.
                    if Some(zone) != local_zone { return None; }
                    (
                        now_utc.with_timezone(&zone).naive_local(),
                        Box::new(move |naive: NaiveDateTime| zone.from_local_datetime(&naive).single().map(|value| value.with_timezone(&Utc))),
                    )
                }
                ParsedZone::Local => (now_local, Box::new(local)),
            };
            let candidates = next_occurrences(reference, date, time);
            for candidate in candidates {
                if let Some(at) = resolve(candidate) {
                    if at > now_utc { return (at <= latest).then_some(at); }
                }
            }
            None
        }
    }
}

/// One or two candidate local datetimes for the next occurrence of a time and
/// an optional month/day. A day-only phrase rolls to the next day; a dated
/// phrase rolls to the next year.
fn next_occurrences(now: NaiveDateTime, date: Option<(u32, u32)>, time: NaiveTime) -> Vec<NaiveDateTime> {
    let mut out = Vec::new();
    match date {
        None => {
            let today = now.date();
            out.push(today.and_time(time));
            if let Some(next) = today.succ_opt() { out.push(next.and_time(time)); }
        }
        Some((month, day)) => {
            for year in [now.year(), now.year() + 1] {
                if let Some(first) = NaiveDate::from_ymd_opt(year, month, day).and_then(|d| d.and_hms_opt(time.hour(), time.minute(), time.second())) {
                    out.push(first);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn p8_provider_usage_limits_preserve_reset_windows() {
        for value in [
            json!({"api_error_status":429,"retry_after":120}),
            json!({"codexErrorInfo":"usageLimitExceeded","resetsAt":1800000120}),
            json!({"code":429,"data":{"retryAfter":120}}),
        ] {
            assert_eq!(
                provider_recovery(&value),
                Some(crate::RecoveryHintKind::RateLimited)
            );
            assert_eq!(provider_retry_after(&value, 1800000000), Some(120));
        }
    }

    #[test]
    fn subscription_limits_without_a_status_are_limits() {
        for message in [
            "You've hit your session limit · resets 3pm",
            "You’ve hit your weekly limit",
            "You've hit your 5-hour limit.",
            "Weekly limit reached",
            "The usage limit has been reached",
        ] {
            assert_eq!(provider_recovery(&json!({"result":message})), Some(RecoveryHintKind::RateLimited), "{message}");
        }
        // A whole result: the sentence ends and the next field follows with no space.
        assert_eq!(provider_recovery(&json!({"result":"You've hit your weekly limit","session_id":"s","usage":{"input_tokens":0}})), Some(RecoveryHintKind::RateLimited));
        assert_eq!(provider_recovery(&json!({"result":"hit your brakes before the speed limit"})), None);
    }

    /// 25 December 2026 (R1-13): any 429 was a usage limit, so a service that was busy for
    /// a moment made the conversation wait for hours.
    #[test]
    fn a_429_that_says_overloaded_is_a_short_retry_and_not_a_limit() {
        for busy in [
            json!({"api_error_status":429,"result":"API Error: 429 {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}"}),
            json!({"message":"429 Too Many Requests","error":{"code":"server_is_overloaded"}}),
            json!({"code":429,"error":{"type":"server_error","message":"Please try again"}}),
            json!({"statusCode":429,"message":"The selected model is at capacity."}),
            json!({"api_error_status":429,"result":"API Error: Server is temporarily limiting requests (not your usage limit) · Rate limited"}),
        ] {
            assert_eq!(provider_recovery(&busy), Some(RecoveryHintKind::Overloaded), "{busy}");
        }
        for limited in [
            json!({"api_error_status":429,"result":"fake provider error"}),
            json!({"status":429,"message":"Overloaded","error":{"type":"rate_limit_error"}}),
            json!({"status":429,"message":"Your quota is used up while the service is overloaded"}),
            json!({"api_error_status":429,"result":"You've hit your weekly limit"}),
        ] {
            assert_eq!(provider_recovery(&limited), Some(RecoveryHintKind::RateLimited), "{limited}");
        }
        // The words alone, with no 429, change nothing.
        assert_eq!(provider_recovery(&json!({"message":"The server room has capacity for ten"})), None);
    }

    #[test]
    fn a_network_block_is_not_a_sign_in_and_a_refused_history_is_named() {
        let blocked = "Failed to authenticate. API Error: 403 Attention Required! | Cloudflare";
        assert_eq!(provider_recovery(&json!({"result":blocked,"error":"authentication_error"})), Some(RecoveryHintKind::Overloaded));
        assert!(!blocked_at_the_edge("API Error: 403 Your account does not have access"));
        assert_eq!(provider_recovery(&json!({"message":"The socket connection was closed unexpectedly"})), Some(RecoveryHintKind::Overloaded));
        assert!(history_refused("API Error: 400 Could not process image"));
        assert!(history_refused("No tool call found for function call output with call_id call_1"));
        assert!(!history_refused("The image was processed"));
    }

    #[test]
    fn p8_nested_status_and_absolute_resets_are_preserved() {
        let error =
            json!({"code":-32000,"data":{"statusCode":429,"resetAt":"2027-01-15T08:02:00Z"}});
        assert_eq!(
            provider_recovery(&error),
            Some(RecoveryHintKind::RateLimited)
        );
        assert_eq!(provider_retry_after(&error, 1800000000), Some(120));
        assert_eq!(
            provider_retry_after(&json!({"headers":{"Retry-After":"120"}}), 1800000000),
            Some(120)
        );
        assert_eq!(
            provider_retry_after(&json!({"errors":[{"retryAfterSecs":120}]}), 1800000000),
            Some(120)
        );
    }

    #[test]
    fn p8_transient_and_permanent_evidence_are_distinct() {
        assert_eq!(
            provider_recovery(&json!({"status":503})),
            Some(crate::RecoveryHintKind::Overloaded)
        );
        assert_eq!(
            provider_recovery(&json!({"message":"stream disconnected before completion"})),
            Some(crate::RecoveryHintKind::Overloaded)
        );
        for message in [
            "invalid API key",
            "insufficient credits",
            "permission denied",
            "please review this quota document",
        ] {
            assert_eq!(provider_recovery(&json!({"message":message})), None);
        }
        assert_eq!(
            provider_retry_after(&json!({"resetsAt":1799999999}), 1800000000),
            Some(-1)
        );
    }

    type LocalParts = (i32, u32, u32, u32, u32);
    type SentenceCase = (&'static str, DateTime<Local>, LocalParts);

    fn local_at(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Local> {
        use chrono::TimeZone;
        Local.with_ymd_and_hms(year, month, day, hour, minute, 0).single().expect("a real local time")
    }

    fn local_parts(at: DateTime<Utc>) -> LocalParts {
        let local = at.with_timezone(&Local);
        (local.year(), local.month(), local.day(), local.hour(), local.minute())
    }

    /// The owner's own sentence: Codex said "try again at 8:47 PM" at 5:27 PM.
    /// The reset is 8:47 PM local that day, never an early attempt and never a
    /// raw UTC time.
    #[test]
    fn the_owners_usage_limit_sentence_gives_8_47_pm_local_that_day() {
        let now = local_at(2026, 12, 28, 17, 27);
        let sentence = "You’ve hit your usage limit. Upgrade to Pro (https://chatgpt.com/explore/pro), visit https://chatgpt.com/settings/usage to purchase more credits or try again at 8:47 PM.";
        let reset = provider_reset_from_text(sentence, now).expect("the provider's sentence is read");
        assert_eq!(local_parts(reset), (2026, 12, 28, 20, 47));
        assert!(reset > now.with_timezone(&Utc), "no early attempt");
    }

    #[test]
    fn ten_usage_limit_sentence_shapes_are_read() {
        let day = local_at(2026, 12, 29, 17, 27);
        let morning = local_at(2026, 12, 29, 8, 0);
        let late = local_at(2026, 12, 29, 23, 50);
        let year_end = local_at(2026, 12, 31, 10, 0);
        let cases: Vec<SentenceCase> = vec![
            ("try again at 8:47 PM", day, (2026, 12, 29, 20, 47)),
            ("You've hit your session limit · resets 3pm", morning, (2026, 12, 29, 15, 0)),
            ("Try again at 20:47", day, (2026, 12, 29, 20, 47)),
            ("Limit reached; resets on Dec 31 at 9:00 AM", day, (2026, 12, 31, 9, 0)),
            ("try again at 12:15 AM", late, (2026, 12, 30, 0, 15)),
            ("resets on Jan 2 at 9:00 AM", year_end, (2027, 1, 2, 9, 0)),
            ("try again at 09:05", morning, (2026, 12, 29, 9, 5)),
            ("resets December 30 at 3:30 PM", day, (2026, 12, 30, 15, 30)),
        ];
        for (text, now, expected) in cases {
            let reset = provider_reset_from_text(text, now).unwrap_or_else(|| panic!("{text} is read"));
            assert_eq!(local_parts(reset), expected, "{text}");
        }
        // Relative waits keep their exact length.
        assert_eq!((provider_reset_from_text("try again in 2 hours 13 minutes", day).unwrap() - day.with_timezone(&Utc)).num_seconds(), 2 * 3600 + 13 * 60);
        assert_eq!((provider_reset_from_text("resets in 45m", day).unwrap() - day.with_timezone(&Utc)).num_seconds(), 45 * 60);
        // A named zone is UTC, not local.
        let utc_now = day.with_timezone(&Utc);
        let mut expected = Utc.with_ymd_and_hms(utc_now.year(), utc_now.month(), utc_now.day(), 23, 55, 0).single().unwrap();
        if expected <= utc_now { expected += Duration::days(1); }
        assert_eq!(provider_reset_from_text("try again at 11:55 PM UTC", day).unwrap(), expected);
    }

    #[test]
    fn ambiguous_or_distant_usage_limit_sentences_are_refused() {
        let day = local_at(2026, 12, 29, 17, 27);
        let first = local_at(2026, 12, 1, 10, 0);
        let refused: Vec<(&str, DateTime<Local>)> = vec![
            ("You've hit your usage limit. Try later.", day),
            ("try again at 8:47", day),
            ("try again at 25:10", day),
            ("try again at 13:00 PM", day),
            ("resets 3pm tomorrow", day),
            ("try again at 8:47 PM EST", day),
            ("try again at 8:47 PM to purchase more", day),
            ("try again in 9 days", day),
            ("try again in 0m", day),
            ("try again in about 5 minutes", day),
            ("resets at 00:75", day),
            ("resets at midday", day),
            ("on Dec 31 at 9:00 AM", first),
        ];
        for (text, now) in refused {
            assert!(provider_reset_from_text(text, now).is_none(), "{text} must be refused");
        }
    }

    /// A zone that jumps from +00:00 to +01:00 at 02:00 local on 29 March 2026.
    /// "3:00 AM" is then 02:00 UTC, an hour and a half from 00:30 UTC — not the
    /// naive two and a half hours.
    #[test]
    fn a_reset_after_a_daylight_saving_change_uses_the_changed_offset() {
        let parsed = parse_reset_text("try again at 3:00 AM").expect("parsed");
        let now_utc = Utc.with_ymd_and_hms(2026, 3, 29, 0, 30, 0).unwrap();
        let now_local = NaiveDate::from_ymd_opt(2026, 3, 29).unwrap().and_hms_opt(0, 30, 0).unwrap();
        let cut = NaiveDate::from_ymd_opt(2026, 3, 29).unwrap().and_hms_opt(2, 0, 0).unwrap();
        let zone = move |naive: NaiveDateTime| -> Option<DateTime<Utc>> {
            let offset = if naive < cut { 0 } else { 1 };
            Some(Utc.from_utc_datetime(&(naive - Duration::hours(offset))))
        };
        let at = resolve_reset(parsed, now_utc, now_local, None, zone).expect("resolved");
        assert_eq!(at, Utc.with_ymd_and_hms(2026, 3, 29, 2, 0, 0).unwrap());
    }

    /// A sentence naming an IANA zone is read only when that zone is this
    /// computer's own; another IANA zone is refused. The zone's own DST rules
    /// resolve the time, not a fixed offset.
    #[test]
    fn an_iana_zone_is_read_only_when_it_is_this_computers_zone() {
        fn reset_in_zone(text: &str, now_utc: DateTime<Utc>, local_zone: &str) -> Option<DateTime<Utc>> {
            let zone: Tz = local_zone.parse().unwrap();
            let parsed = parse_reset_text(text)?;
            let now_local = now_utc.with_timezone(&zone).naive_local();
            resolve_reset(parsed, now_utc, now_local, Some(zone), |naive| {
                zone.from_local_datetime(&naive).single().map(|value| value.with_timezone(&Utc))
            })
        }
        let sentence = "You've hit your session limit · resets 3pm (America/New_York)";
        let now_utc = Utc.with_ymd_and_hms(2026, 12, 29, 12, 0, 0).unwrap();
        let same = reset_in_zone(sentence, now_utc, "America/New_York").expect("this computer's zone is read");
        assert_eq!(same, Utc.with_ymd_and_hms(2026, 12, 29, 20, 0, 0).unwrap(), "3pm EST is 20:00 UTC");
        assert!(reset_in_zone(sentence, now_utc, "Europe/London").is_none(), "another IANA zone is refused");
        // New York moves from EST (UTC-5) to EDT (UTC-4) at 2am on 8 March 2026.
        let spring_day = Utc.with_ymd_and_hms(2026, 3, 8, 12, 0, 0).unwrap();
        let after = reset_in_zone(sentence, spring_day, "America/New_York").expect("read after the change");
        assert_eq!(after, Utc.with_ymd_and_hms(2026, 3, 8, 19, 0, 0).unwrap(), "3pm EDT is 19:00 UTC");
        let day_before = Utc.with_ymd_and_hms(2026, 3, 7, 12, 0, 0).unwrap();
        let before = reset_in_zone(sentence, day_before, "America/New_York").expect("read before the change");
        assert_eq!(before, Utc.with_ymd_and_hms(2026, 3, 7, 20, 0, 0).unwrap(), "3pm EST is 20:00 UTC");
    }

    #[test]
    fn at_or_on_without_a_reset_word_is_not_a_reset() {
        let now = local_at(2026, 12, 29, 10, 0);
        for text in [
            "You hit your usage limit at 3:00 PM.",
            "You hit your usage limit on Dec 31 at 3:00 PM.",
        ] {
            assert!(provider_reset_from_text(text, now).is_none(), "{text} must not be read as a reset");
        }
        assert!(provider_reset_from_text("You hit your usage limit; resets at 3:00 PM.", now).is_some(), "a reset word is still read");
    }
}
