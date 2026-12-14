// SPDX-FileCopyrightText: 2026 Sébastien Celles
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Calendar dates and durations in local wall-clock time, without time zones.

pub const MS_PER_SECOND: i64 = 1000;
pub const MS_PER_MINUTE: i64 = 60 * MS_PER_SECOND;
pub const MS_PER_HOUR: i64 = 60 * MS_PER_MINUTE;
pub const MS_PER_DAY: i64 = 24 * MS_PER_HOUR;
/// Dates are kept between the years 0 and 9999.
const MIN_MS: i64 = -62_167_219_200_000;
const MAX_MS: i64 = 253_402_300_799_999;

/// A local date and time, in milliseconds since 1970-01-01 00:00.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub ms: i64,
    /// Whether the value carries a time of day, for display.
    pub timed: bool,
}

/// Language of the month and day names a format writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locale {
    #[default]
    English,
    French,
}

impl Locale {
    /// The locale of a language tag such as `fr-FR`; English for any other.
    pub fn from_tag(tag: &str) -> Self {
        let language = tag.split(['-', '_']).next().unwrap_or("");
        if language.eq_ignore_ascii_case("fr") {
            Self::French
        } else {
            Self::English
        }
    }
}

/// Month names (full, short) and day names (full, short, minimal) of a locale.
struct Names {
    months: [&'static str; 12],
    short_months: [&'static str; 12],
    days: [&'static str; 7],
    short_days: [&'static str; 7],
    min_days: [&'static str; 7],
}

const ENGLISH: Names = Names {
    months: [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    short_months: [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    days: [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ],
    short_days: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    min_days: ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"],
};

const FRENCH: Names = Names {
    months: [
        "janvier",
        "février",
        "mars",
        "avril",
        "mai",
        "juin",
        "juillet",
        "août",
        "septembre",
        "octobre",
        "novembre",
        "décembre",
    ],
    short_months: [
        "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
        "déc.",
    ],
    days: [
        "dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi",
    ],
    short_days: ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."],
    min_days: ["di", "lu", "ma", "me", "je", "ve", "sa"],
};

/// A span of calendar months plus a span of milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Duration {
    pub months: i64,
    pub ms: i64,
}

impl Duration {
    /// Approximate length in milliseconds, a month counting 30 days.
    pub fn total_ms(self) -> f64 {
        self.months as f64 * 30.0 * MS_PER_DAY as f64 + self.ms as f64
    }
}

/// Days since 1970-01-01 of a proleptic Gregorian date.
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Year, month (1-12) and day of a day count since 1970-01-01.
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    days_from_civil(year + i64::from(month == 12), month % 12 + 1, 1)
        - days_from_civil(year, month, 1)
}

/// Fields of a date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fields {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub millisecond: i64,
    /// 0 for Sunday to 6 for Saturday.
    pub weekday: i64,
}

impl Date {
    pub fn new(ms: i64, timed: bool) -> Option<Self> {
        (MIN_MS..=MAX_MS)
            .contains(&ms)
            .then_some(Self { ms, timed })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn from_fields(
        year: i64,
        month: i64,
        day: i64,
        hour: i64,
        minute: i64,
        second: i64,
        ms: i64,
        timed: bool,
    ) -> Option<Self> {
        if !(1..=12).contains(&month)
            || day < 1
            || day > days_in_month(year, month)
            || hour > 23
            || minute > 59
            || second > 59
            || !(0..=999).contains(&ms)
            || hour < 0
            || minute < 0
            || second < 0
        {
            return None;
        }
        let total = days_from_civil(year, month, day) * MS_PER_DAY
            + hour * MS_PER_HOUR
            + minute * MS_PER_MINUTE
            + second * MS_PER_SECOND
            + ms;
        Self::new(total, timed)
    }

    pub fn fields(self) -> Fields {
        let days = self.ms.div_euclid(MS_PER_DAY);
        let rest = self.ms.rem_euclid(MS_PER_DAY);
        let (year, month, day) = civil_from_days(days);
        Fields {
            year,
            month,
            day,
            hour: rest / MS_PER_HOUR,
            minute: rest % MS_PER_HOUR / MS_PER_MINUTE,
            second: rest % MS_PER_MINUTE / MS_PER_SECOND,
            millisecond: rest % MS_PER_SECOND,
            weekday: (days + 4).rem_euclid(7),
        }
    }

    /// The same date at midnight.
    pub fn day(self) -> Self {
        Self {
            ms: self.ms.div_euclid(MS_PER_DAY) * MS_PER_DAY,
            timed: false,
        }
    }

    /// Add a duration, months first, clamping the day to the end of the month.
    pub fn plus(self, duration: Duration) -> Option<Self> {
        let mut ms = self.ms;
        if duration.months != 0 {
            let f = self.fields();
            let index = f
                .year
                .checked_mul(12)?
                .checked_add(f.month - 1)?
                .checked_add(duration.months)?;
            let (year, month) = (index.div_euclid(12), index.rem_euclid(12) + 1);
            let day = f.day.min(days_in_month(year, month));
            ms = days_from_civil(year, month, day).checked_mul(MS_PER_DAY)?
                + self.ms.rem_euclid(MS_PER_DAY);
        }
        let timed = self.timed || duration.ms.rem_euclid(MS_PER_DAY) != 0;
        Self::new(ms.checked_add(duration.ms)?, timed)
    }

    /// Parse `YYYY-MM-DD`, optionally followed by `T` or a space and `HH:mm[:ss[.SSS]]`
    /// and an ignored zone suffix.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let b = text.as_bytes();
        let number = |range: std::ops::Range<usize>| -> Option<i64> {
            let part = text.get(range)?;
            part.bytes()
                .all(|c| c.is_ascii_digit())
                .then(|| part.parse().ok())?
        };
        if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
            return None;
        }
        let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
        if b.len() == 10 {
            return Self::from_fields(year, month, day, 0, 0, 0, 0, false);
        }
        if b[10] != b'T' && b[10] != b' ' || b.len() < 16 || b[13] != b':' {
            return None;
        }
        let (hour, minute) = (number(11..13)?, number(14..16)?);
        let mut at = 16;
        let mut second = 0;
        let mut millis = 0;
        if b.get(at) == Some(&b':') {
            second = number(at + 1..at + 3)?;
            at += 3;
            if b.get(at) == Some(&b'.') {
                let start = at + 1;
                let mut end = start;
                while end < b.len() && b[end].is_ascii_digit() {
                    end += 1;
                }
                let digits = text.get(start..end.min(start + 3))?;
                if digits.is_empty() {
                    return None;
                }
                millis = digits.parse::<i64>().ok()? * 10_i64.pow(3 - digits.len() as u32);
                at = end;
            }
        }
        let zone = &text[at..];
        let zone_ok = zone.is_empty()
            || zone == "Z"
            || (zone.len() == 6
                && (zone.starts_with('+') || zone.starts_with('-'))
                && zone.as_bytes()[3] == b':');
        if !zone_ok {
            return None;
        }
        Self::from_fields(year, month, day, hour, minute, second, millis, true)
    }

    /// Default text: the day, with hours and minutes when the date is timed.
    pub fn to_text(self) -> String {
        if self.timed {
            self.format("YYYY-MM-DD HH:mm")
        } else {
            self.format("YYYY-MM-DD")
        }
    }

    /// Format with the usual tokens (`YYYY`, `MM`, `DD`, `HH`, `mm`, `ss`, `dddd`, `[text]`...)
    /// and English names.
    pub fn format(self, pattern: &str) -> String {
        self.format_in(pattern, Locale::English)
    }

    /// Format with the month and day names of `locale`.
    pub fn format_in(self, pattern: &str, locale: Locale) -> String {
        let names = match locale {
            Locale::English => &ENGLISH,
            Locale::French => &FRENCH,
        };
        const TOKENS: [&str; 26] = [
            "YYYY", "YY", "Q", "MMMM", "MMM", "MM", "M", "DDDD", "DDD", "Do", "DD", "D", "dddd",
            "ddd", "dd", "d", "HH", "H", "hh", "h", "mm", "m", "ss", "s", "SSS", "A",
        ];
        let f = self.fields();
        let mut out = String::new();
        let mut rest = pattern;
        while !rest.is_empty() {
            if let Some(inner) = rest.strip_prefix('[') {
                if let Some(end) = inner.find(']') {
                    out.push_str(&inner[..end]);
                    rest = &inner[end + 1..];
                    continue;
                }
            }
            let token = TOKENS
                .iter()
                .find(|t| rest.starts_with(**t))
                .copied()
                .or_else(|| rest.starts_with('a').then_some("a"));
            let Some(token) = token else {
                let c = rest.chars().next().unwrap_or(' ');
                out.push(c);
                rest = &rest[c.len_utf8()..];
                continue;
            };
            let hour12 = if f.hour % 12 == 0 { 12 } else { f.hour % 12 };
            let day_of_year =
                days_from_civil(f.year, f.month, f.day) - days_from_civil(f.year, 1, 1) + 1;
            let text = match token {
                "YYYY" => format!("{:04}", f.year),
                "YY" => format!("{:02}", f.year.rem_euclid(100)),
                "Q" => ((f.month - 1) / 3 + 1).to_string(),
                "MMMM" => names.months[(f.month - 1) as usize].to_owned(),
                "MMM" => names.short_months[(f.month - 1) as usize].to_owned(),
                "MM" => format!("{:02}", f.month),
                "M" => f.month.to_string(),
                "DDDD" => format!("{day_of_year:03}"),
                "DDD" => day_of_year.to_string(),
                "Do" if locale == Locale::French => {
                    format!("{}{}", f.day, if f.day == 1 { "er" } else { "" })
                }
                "Do" => {
                    let suffix = match (f.day % 10, f.day % 100) {
                        (_, 11..=13) => "th",
                        (1, _) => "st",
                        (2, _) => "nd",
                        (3, _) => "rd",
                        _ => "th",
                    };
                    format!("{}{suffix}", f.day)
                }
                "DD" => format!("{:02}", f.day),
                "D" => f.day.to_string(),
                "dddd" => names.days[f.weekday as usize].to_owned(),
                "ddd" => names.short_days[f.weekday as usize].to_owned(),
                "dd" => names.min_days[f.weekday as usize].to_owned(),
                "d" => f.weekday.to_string(),
                "HH" => format!("{:02}", f.hour),
                "H" => f.hour.to_string(),
                "hh" => format!("{hour12:02}"),
                "h" => hour12.to_string(),
                "mm" => format!("{:02}", f.minute),
                "m" => f.minute.to_string(),
                "ss" => format!("{:02}", f.second),
                "s" => f.second.to_string(),
                "SSS" => format!("{:03}", f.millisecond),
                "A" => (if f.hour < 12 { "AM" } else { "PM" }).to_owned(),
                _ => (if f.hour < 12 { "am" } else { "pm" }).to_owned(),
            };
            out.push_str(&text);
            rest = &rest[token.len()..];
        }
        out
    }

    /// Distance from `now` in words, such as `3 days ago` or `in 2 hours`.
    pub fn relative(self, now: Date) -> String {
        let delta = self.ms - now.ms;
        let seconds = (delta.abs() as f64) / 1000.0;
        let minutes = seconds / 60.0;
        let hours = minutes / 60.0;
        let days = hours / 24.0;
        let phrase = |n: f64, one: &str, unit: &str| {
            let n = n.round() as i64;
            if n <= 1 {
                one.to_owned()
            } else {
                format!("{n} {unit}")
            }
        };
        let text = if seconds < 45.0 {
            "a few seconds".to_owned()
        } else if minutes < 45.0 {
            phrase(minutes, "a minute", "minutes")
        } else if hours < 22.0 {
            phrase(hours, "an hour", "hours")
        } else if days < 26.0 {
            phrase(days, "a day", "days")
        } else if days < 320.0 {
            phrase(days / 30.4, "a month", "months")
        } else {
            phrase(days / 365.25, "a year", "years")
        };
        if delta < 0 {
            format!("{text} ago")
        } else {
            format!("in {text}")
        }
    }
}

/// Parse a duration such as `1d`, `2 weeks`, `1h 30m` or `-3M`.
pub fn parse_duration(text: &str) -> Option<Duration> {
    let mut rest = text.trim();
    if rest.is_empty() || rest.len() > 128 {
        return None;
    }
    let mut sign = 1;
    if let Some(after) = rest.strip_prefix('-') {
        sign = -1;
        rest = after.trim_start();
    } else if let Some(after) = rest.strip_prefix('+') {
        rest = after.trim_start();
    }
    let mut total = Duration::default();
    while !rest.is_empty() {
        let digits = rest
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(rest.len());
        let amount: f64 = rest[..digits].parse().ok()?;
        rest = rest[digits..].trim_start();
        let letters = rest
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(rest.len());
        let unit = &rest[..letters];
        rest = rest[letters..]
            .trim_start()
            .trim_start_matches(',')
            .trim_start();
        let months = match unit {
            "y" | "Y" | "year" | "years" | "yr" | "yrs" => Some(12.0),
            "M" | "month" | "months" | "mo" => Some(1.0),
            _ => None,
        };
        if let Some(months) = months {
            if amount.fract() != 0.0 {
                return None;
            }
            total.months = total.months.checked_add((amount * months) as i64)?;
            continue;
        }
        let unit_ms = match unit {
            "w" | "W" | "week" | "weeks" | "wk" | "wks" => 7 * MS_PER_DAY,
            "d" | "D" | "day" | "days" => MS_PER_DAY,
            "h" | "H" | "hour" | "hours" | "hr" | "hrs" => MS_PER_HOUR,
            "m" | "min" | "mins" | "minute" | "minutes" => MS_PER_MINUTE,
            "s" | "S" | "sec" | "secs" | "second" | "seconds" => MS_PER_SECOND,
            "ms" | "millisecond" | "milliseconds" => 1,
            _ => return None,
        };
        let ms = amount * unit_ms as f64;
        if !ms.is_finite() || ms.abs() > 1e15 {
            return None;
        }
        total.ms = total.ms.checked_add(ms.round() as i64)?;
    }
    Some(Duration {
        months: total.months * sign,
        ms: total.ms * sign,
    })
}

/// Words of a duration, such as `3 days` or `2 months 4 hours`.
pub fn duration_text(duration: Duration) -> String {
    let mut parts = Vec::new();
    let negative = duration.months < 0 || (duration.months == 0 && duration.ms < 0);
    let months = duration.months.abs();
    let push = |parts: &mut Vec<String>, n: i64, unit: &str| {
        if n != 0 {
            parts.push(format!("{n} {unit}{}", if n == 1 { "" } else { "s" }));
        }
    };
    push(&mut parts, months / 12, "year");
    push(&mut parts, months % 12, "month");
    let ms = duration.ms.abs();
    push(&mut parts, ms / MS_PER_DAY, "day");
    push(&mut parts, ms % MS_PER_DAY / MS_PER_HOUR, "hour");
    push(&mut parts, ms % MS_PER_HOUR / MS_PER_MINUTE, "minute");
    push(&mut parts, ms % MS_PER_MINUTE / MS_PER_SECOND, "second");
    if parts.is_empty() {
        return "0 seconds".to_owned();
    }
    format!("{}{}", if negative { "-" } else { "" }, parts.join(" "))
}
