pub fn format_bytes(total_bytes: u64) -> String {
    const KIBIBYTE: f64 = 1024.0;
    const MEBIBYTE: f64 = 1024.0 * 1024.0;
    const GIBIBYTE: f64 = 1024.0 * 1024.0 * 1024.0;
    let value = total_bytes as f64;
    if value < KIBIBYTE {
        format!("{total_bytes} B")
    } else if value < MEBIBYTE {
        format!("{:.1} KB", value / KIBIBYTE)
    } else if value < GIBIBYTE {
        format!("{:.0} MB", value / MEBIBYTE)
    } else {
        format!("{:.1} GB", value / GIBIBYTE)
    }
}

pub fn format_transfer_rate(bytes_per_second: f64) -> String {
    let megabits_per_second = bytes_per_second * 8.0 / 1_000_000.0;
    if megabits_per_second >= 100.0 {
        format!("{megabits_per_second:.0} Mb/s")
    } else {
        format!("{megabits_per_second:.1} Mb/s")
    }
}

pub fn format_duration(total_seconds: u64) -> String {
    if total_seconds < 60 {
        return format!("{total_seconds}s");
    }
    let minutes = total_seconds / 60;
    if minutes < 60 {
        return format!("{minutes}m");
    }
    let hours = minutes / 60;
    if hours < 24 {
        return format!("{}h{:02}m", hours, minutes % 60);
    }
    let days = hours / 24;
    format!("{days}d{}h", hours % 24)
}

pub fn format_system_uptime(total_seconds: u64) -> String {
    let days = total_seconds / 86_400;
    let hours = (total_seconds % 86_400) / 3_600;
    if days > 0 {
        format!("{days}d {hours:02}h")
    } else {
        format_duration(total_seconds)
    }
}

pub fn local_utc_offset_seconds() -> i64 {
    #[cfg(unix)]
    {
        // SAFETY: localtime_r writes to the provided tm struct; time_t value is a valid timestamp.
        unsafe {
            let mut time_value: libc::time_t =
                crate::infrastructure::process_control::current_unix_seconds() as libc::time_t;
            let mut broken_down_time: libc::tm = std::mem::zeroed();
            let result = libc::localtime_r(&time_value, &mut broken_down_time);
            if !result.is_null() {
                let _ = &mut time_value;
                return broken_down_time.tm_gmtoff as i64;
            }
        }
        0
    }
    #[cfg(not(unix))]
    {
        0
    }
}

pub struct CivilDateTime {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

pub fn civil_from_unix_seconds(unix_seconds: u64, utc_offset_seconds: i64) -> CivilDateTime {
    let shifted = unix_seconds as i64 + utc_offset_seconds;
    let days_since_epoch = shifted.div_euclid(86_400);
    let seconds_of_day = shifted.rem_euclid(86_400);
    let hour = (seconds_of_day / 3_600) as u32;
    let minute = ((seconds_of_day % 3_600) / 60) as u32;
    let second = (seconds_of_day % 60) as u32;

    let shifted_days = days_since_epoch + 719_468;
    let era = shifted_days.div_euclid(146_097);
    let day_of_era = shifted_days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    } as u32;
    if month <= 2 {
        year += 1;
    }
    CivilDateTime {
        year,
        month,
        day,
        hour,
        minute,
        second,
    }
}

pub fn format_clock_time(unix_seconds: u64) -> String {
    let date_time = civil_from_unix_seconds(unix_seconds, local_utc_offset_seconds());
    format!(
        "{:02}:{:02}:{:02}",
        date_time.hour, date_time.minute, date_time.second
    )
}

pub fn format_date_time(unix_seconds: u64) -> String {
    let date_time = civil_from_unix_seconds(unix_seconds, local_utc_offset_seconds());
    format!(
        "{:02}/{:02}/{} {:02}:{:02}:{:02}",
        date_time.day,
        date_time.month,
        date_time.year,
        date_time.hour,
        date_time.minute,
        date_time.second
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_and_duration() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2 * 1024 * 1024), "2 MB");
        assert_eq!(format_duration(45), "45s");
        assert_eq!(format_duration(3_660), "1h01m");
        assert_eq!(format_duration(90_000), "1d1h");
    }

    #[test]
    fn converts_unix_seconds_to_civil_date_in_utc() {
        let date_time = civil_from_unix_seconds(0, 0);
        assert_eq!(
            (date_time.year, date_time.month, date_time.day),
            (1970, 1, 1)
        );
        let date_time = civil_from_unix_seconds(1_700_000_000, 0);
        assert_eq!(
            (
                date_time.year,
                date_time.month,
                date_time.day,
                date_time.hour,
                date_time.minute,
                date_time.second
            ),
            (2023, 11, 14, 22, 13, 20)
        );
    }
}
