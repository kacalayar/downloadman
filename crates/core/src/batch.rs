use crate::error::CoreError;

const MAX_BATCH_URLS: usize = 500;

/// Expands a single bracketed numeric URL pattern such as:
/// - `https://example.com/file[001-010].zip`
/// - `https://example.com/part[0-10:2].bin`
///
/// If no `[start-end]` range is present, returns a single-element vector with the trimmed URL.
pub fn expand_url_pattern(input: &str) -> Result<Vec<String>, CoreError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidUrl("URL pattern cannot be empty".to_string()));
    }

    let Some(open) = trimmed.find('[') else {
        return Ok(vec![trimmed.to_string()]);
    };
    let Some(rel_close) = trimmed[open + 1..].find(']') else {
        return Err(CoreError::InvalidUrl("Unclosed '[' in batch URL pattern".to_string()));
    };
    let close = open + 1 + rel_close;

    let prefix = &trimmed[..open];
    let spec = &trimmed[open + 1..close];
    let suffix = &trimmed[close + 1..];

    let (range_part, step_part) = match spec.split_once(':') {
        Some((r, s)) => (r, Some(s)),
        None => (spec, None),
    };
    let Some((start_str, end_str)) = range_part.split_once('-') else {
        return Err(CoreError::InvalidUrl(format!(
            "Invalid range '[{spec}]'; expected [start-end] or [start-end:step]"
        )));
    };

    let start: u64 = start_str
        .trim()
        .parse()
        .map_err(|_| CoreError::InvalidUrl(format!("Invalid range start '{start_str}'")))?;
    let end: u64 = end_str
        .trim()
        .parse()
        .map_err(|_| CoreError::InvalidUrl(format!("Invalid range end '{end_str}'")))?;
    let step: u64 = match step_part {
        Some(s) => s
            .trim()
            .parse()
            .map_err(|_| CoreError::InvalidUrl(format!("Invalid range step '{s}'")))?,
        None => 1,
    };

    if step == 0 {
        return Err(CoreError::InvalidUrl("Batch range step must be >= 1".to_string()));
    }
    if end < start {
        return Err(CoreError::InvalidUrl(
            "Batch range end must be >= start".to_string(),
        ));
    }

    let pad_width = if start_str.trim().starts_with('0') && start_str.trim().len() > 1 {
        start_str.trim().len()
    } else {
        0
    };

    let mut urls = Vec::new();
    let mut current = start;
    while current <= end {
        if urls.len() >= MAX_BATCH_URLS {
            return Err(CoreError::InvalidUrl(format!(
                "Batch pattern exceeds maximum allowed count ({MAX_BATCH_URLS})"
            )));
        }
        let num = if pad_width > 0 {
            format!("{current:0pad_width$}")
        } else {
            current.to_string()
        };
        urls.push(format!("{prefix}{num}{suffix}"));
        current = match current.checked_add(step) {
            Some(v) => v,
            None => break,
        };
    }

    Ok(urls)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_zero_padded_and_stepped_patterns() {
        let padded = expand_url_pattern("https://ex.com/img[001-003].jpg").unwrap();
        assert_eq!(
            padded,
            vec![
                "https://ex.com/img001.jpg",
                "https://ex.com/img002.jpg",
                "https://ex.com/img003.jpg",
            ]
        );

        let stepped = expand_url_pattern("https://ex.com/p[2-8:2].bin").unwrap();
        assert_eq!(
            stepped,
            vec![
                "https://ex.com/p2.bin",
                "https://ex.com/p4.bin",
                "https://ex.com/p6.bin",
                "https://ex.com/p8.bin",
            ]
        );
    }

    #[test]
    fn rejects_invalid_or_huge_patterns() {
        assert!(expand_url_pattern("https://ex.com/a[1-5").is_err());
        assert!(expand_url_pattern("https://ex.com/a[5-1].zip").is_err());
        assert!(expand_url_pattern("https://ex.com/a[1-5:0].zip").is_err());
        assert!(expand_url_pattern("https://ex.com/a[1-1000].zip").is_err());
    }
}
