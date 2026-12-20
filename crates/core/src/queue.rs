use crate::models::DownloadQueue;
use chrono::{DateTime, Datelike, Local, NaiveTime, Timelike};

/// Checks whether a queue's schedule window permits downloads at `now`.
/// Returns `true` when scheduling is disabled.
pub fn is_queue_schedule_active(queue: &DownloadQueue, now: DateTime<Local>) -> bool {
    if !queue.schedule_enabled {
        return true;
    }

    // Weekday bitmask: Mon=0 .. Sun=6.
    let day_bit = 1u8 << now.weekday().num_days_from_monday();
    if (queue.active_days & day_bit) == 0 {
        return false;
    }

    let current = NaiveTime::from_hms_opt(now.hour(), now.minute(), 0);
    let start = queue
        .start_time_hhmm
        .as_deref()
        .and_then(|s| NaiveTime::parse_from_str(s, "%H:%M").ok());
    let stop = queue
        .stop_time_hhmm
        .as_deref()
        .and_then(|s| NaiveTime::parse_from_str(s, "%H:%M").ok());

    match (current, start, stop) {
        (Some(cur), Some(st), Some(sp)) => {
            if st <= sp {
                cur >= st && cur < sp
            } else {
                // Overnight window (e.g. 23:00 -> 06:00).
                cur >= st || cur < sp
            }
        }
        (Some(cur), Some(st), None) => cur >= st,
        (Some(cur), None, Some(sp)) => cur < sp,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn sample_queue(start: &str, stop: &str, days: u8) -> DownloadQueue {
        DownloadQueue {
            id: "q".to_string(),
            name: "Night".to_string(),
            max_concurrent: 2,
            speed_limit_bps: None,
            schedule_enabled: true,
            start_time_hhmm: Some(start.to_string()),
            stop_time_hhmm: Some(stop.to_string()),
            active_days: days,
            created_at: 0,
        }
    }

    #[test]
    fn handles_same_day_and_overnight_windows() {
        let same_day = sample_queue("09:00", "17:00", 127);
        let t_in = Local.with_ymd_and_hms(2026, 6, 1, 10, 30, 0).unwrap();
        let t_out = Local.with_ymd_and_hms(2026, 6, 1, 18, 0, 0).unwrap();
        assert!(is_queue_schedule_active(&same_day, t_in));
        assert!(!is_queue_schedule_active(&same_day, t_out));

        let overnight = sample_queue("23:00", "06:00", 127);
        let t_late = Local.with_ymd_and_hms(2026, 6, 1, 23, 30, 0).unwrap();
        let t_early = Local.with_ymd_and_hms(2026, 6, 2, 3, 15, 0).unwrap();
        let t_noon = Local.with_ymd_and_hms(2026, 6, 2, 12, 0, 0).unwrap();
        assert!(is_queue_schedule_active(&overnight, t_late));
        assert!(is_queue_schedule_active(&overnight, t_early));
        assert!(!is_queue_schedule_active(&overnight, t_noon));
    }
}
