use std::time::Duration;

/// Parse a time span ex: "1h 30m 45s", "2d 3h", "5min", etc.
pub(crate) fn parse_time_span(input: &str) -> Result<Duration, &'static str> {
    let mut total_seconds = 0u64;
    let mut current_number = String::new();
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch.is_ascii_digit() {
            current_number.push(ch);
        } else if ch.is_ascii_alphabetic() {
            // Collect the full unit
            let mut unit = String::new();
            unit.push(ch);

            while let Some(&next_ch) = chars.peek() {
                if next_ch.is_ascii_alphabetic() {
                    unit.push(chars.next().unwrap());
                } else {
                    break;
                }
            }

            // Parse the number and convert based on unit
            let number = parse_number(&current_number)?;
            let unit_seconds = parse_unit(&unit)?;

            total_seconds = total_seconds
                .checked_add(
                    number
                        .checked_mul(unit_seconds)
                        .ok_or("time value overflow")?,
                )
                .ok_or("time value overflow")?;

            current_number.clear();
        } else if ch.is_whitespace() {
            // Skip whitespace
            continue;
        } else {
            return Err("unexpected character");
        }
    }

    // Check if we have a trailing number without a unit
    if !current_number.is_empty() {
        return Err("number without unit");
    }

    if total_seconds == 0 {
        return Err("empty time specification");
    }

    Ok(Duration::from_secs(total_seconds))
}

fn parse_number(s: &str) -> Result<u64, &'static str> {
    if s.is_empty() {
        return Err("missing number");
    }

    s.parse().map_err(|_| "invalid number")
}

fn parse_unit(unit: &str) -> Result<u64, &'static str> {
    match unit {
        "s" | "sec" | "second" | "seconds" => Ok(1),
        "m" | "min" | "minute" | "minutes" => Ok(60),
        "h" | "hr" | "hour" | "hours" => Ok(3600),
        "d" | "day" | "days" => Ok(86400),
        _ => Err("unknown time unit"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_time_span_single_units() {
        assert_eq!(parse_time_span("1s").unwrap(), Duration::from_secs(1));
        assert_eq!(parse_time_span("5sec").unwrap(), Duration::from_secs(5));
        assert_eq!(
            parse_time_span("10second").unwrap(),
            Duration::from_secs(10)
        );
        assert_eq!(
            parse_time_span("2seconds").unwrap(),
            Duration::from_secs(2)
        );

        assert_eq!(parse_time_span("1m").unwrap(), Duration::from_secs(60));
        assert_eq!(parse_time_span("3min").unwrap(), Duration::from_secs(180));
        assert_eq!(
            parse_time_span("5minute").unwrap(),
            Duration::from_secs(300)
        );
        assert_eq!(
            parse_time_span("2minutes").unwrap(),
            Duration::from_secs(120)
        );

        assert_eq!(parse_time_span("1h").unwrap(), Duration::from_secs(3600));
        assert_eq!(parse_time_span("2hr").unwrap(), Duration::from_secs(7200));
        assert_eq!(
            parse_time_span("3hour").unwrap(),
            Duration::from_secs(10800)
        );
        assert_eq!(
            parse_time_span("4hours").unwrap(),
            Duration::from_secs(14400)
        );

        assert_eq!(parse_time_span("1d").unwrap(), Duration::from_secs(86400));
        assert_eq!(
            parse_time_span("2day").unwrap(),
            Duration::from_secs(172800)
        );
        assert_eq!(
            parse_time_span("3days").unwrap(),
            Duration::from_secs(259200)
        );
    }

    #[test]
    fn test_parse_time_span_multiple_units() {
        assert_eq!(
            parse_time_span("1h 30m").unwrap(),
            Duration::from_secs(5400)
        );
        assert_eq!(
            parse_time_span("2h 15m 30s").unwrap(),
            Duration::from_secs(8130)
        );
        assert_eq!(
            parse_time_span("1d 2h 3m 4s").unwrap(),
            Duration::from_secs(93784)
        );
        assert_eq!(
            parse_time_span("5min 20s").unwrap(),
            Duration::from_secs(320)
        );
    }

    #[test]
    fn test_parse_time_span_with_whitespace() {
        assert_eq!(
            parse_time_span("  1h  30m  ").unwrap(),
            Duration::from_secs(5400)
        );
        assert_eq!(
            parse_time_span("1h\t30m").unwrap(),
            Duration::from_secs(5400)
        );
        assert_eq!(
            parse_time_span("1h\n30m").unwrap(),
            Duration::from_secs(5400)
        );
    }

    #[test]
    fn test_parse_time_span_zero_values() {
        assert_eq!(parse_time_span("0s 1m").unwrap(), Duration::from_secs(60));
        assert_eq!(
            parse_time_span("1h 0m").unwrap(),
            Duration::from_secs(3600)
        );
    }

    #[test]
    fn test_parse_time_span_large_values() {
        assert_eq!(parse_time_span("999s").unwrap(), Duration::from_secs(999));
        assert_eq!(
            parse_time_span("100h").unwrap(),
            Duration::from_secs(360000)
        );
    }

    #[test]
    fn test_parse_time_span_errors() {
        assert!(parse_time_span("").is_err());
        assert!(parse_time_span("   ").is_err());
        assert!(parse_time_span("1").is_err()); // number without unit
        assert!(parse_time_span("1x").is_err()); // unknown unit
        assert!(parse_time_span("s").is_err()); // missing number
        assert!(parse_time_span("1s 2").is_err()); // trailing number without unit
        assert!(parse_time_span("abc").is_err()); // invalid input
        assert!(parse_time_span("1s 2x").is_err()); // unknown unit in sequence
        assert!(parse_time_span("-1s").is_err()); // negative number
        assert!(parse_time_span("1.5s").is_err()); // decimal number
        assert!(parse_time_span("@#$").is_err()); // special characters
    }

    #[test]
    fn test_parse_time_span_overflow() {
        // Test potential overflow scenarios
        // minutes
        assert!(parse_time_span(&format!("{}m", u64::MAX / 60)).is_ok());
        assert!(parse_time_span(&format!("{}m", u64::MAX / 60 + 1)).is_err());
        // hours
        assert!(parse_time_span(&format!("{}h", u64::MAX / 3600)).is_ok());
        assert!(parse_time_span(&format!("{}h", u64::MAX / 3600 + 1)).is_err());
        // days
        assert!(parse_time_span(&format!("{}d", u64::MAX / 86400)).is_ok());
        assert!(
            parse_time_span(&format!("{}d", u64::MAX / 86400 + 1)).is_err()
        );
    }

    #[test]
    fn test_parse_number() {
        assert_eq!(parse_number("123").unwrap(), 123);
        assert_eq!(parse_number("0").unwrap(), 0);
        assert_eq!(parse_number("999999").unwrap(), 999999);

        assert!(parse_number("").is_err());
        assert!(parse_number("abc").is_err());
        assert!(parse_number("-123").is_err());
        assert!(parse_number("12.34").is_err());
    }

    #[test]
    fn test_parse_unit() {
        // Seconds
        assert_eq!(parse_unit("s").unwrap(), 1);
        assert_eq!(parse_unit("sec").unwrap(), 1);
        assert_eq!(parse_unit("second").unwrap(), 1);
        assert_eq!(parse_unit("seconds").unwrap(), 1);

        // Minutes
        assert_eq!(parse_unit("m").unwrap(), 60);
        assert_eq!(parse_unit("min").unwrap(), 60);
        assert_eq!(parse_unit("minute").unwrap(), 60);
        assert_eq!(parse_unit("minutes").unwrap(), 60);

        // Hours
        assert_eq!(parse_unit("h").unwrap(), 3600);
        assert_eq!(parse_unit("hr").unwrap(), 3600);
        assert_eq!(parse_unit("hour").unwrap(), 3600);
        assert_eq!(parse_unit("hours").unwrap(), 3600);

        // Days
        assert_eq!(parse_unit("d").unwrap(), 86400);
        assert_eq!(parse_unit("day").unwrap(), 86400);
        assert_eq!(parse_unit("days").unwrap(), 86400);

        // Unknown units
        assert!(parse_unit("x").is_err());
        assert!(parse_unit("week").is_err());
        assert!(parse_unit("").is_err());
    }
}
