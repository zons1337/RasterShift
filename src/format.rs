const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
const UNIT_STEP: f64 = 1024.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NumberStyle {
    pub decimal_comma: bool,
    pub leading_percent: bool,
}

impl NumberStyle {
    pub const ENGLISH: Self = Self {
        decimal_comma: false,
        leading_percent: false,
    };
    pub const TURKISH: Self = Self {
        decimal_comma: true,
        leading_percent: true,
    };

    pub fn file_size(self, bytes: u64) -> String {
        let mut value = bytes as f64;
        let mut unit = 0;
        while value >= UNIT_STEP && unit < UNITS.len() - 1 {
            value /= UNIT_STEP;
            unit += 1;
        }
        let precision = match unit {
            0 => 0,
            _ if value >= 99.95 => 0,
            _ => 1,
        };
        format!("{} {}", self.decimal(value, precision), UNITS[unit])
    }

    pub fn percentage(self, ratio: f64) -> String {
        let percent = ratio.abs() * 100.0;
        let precision =
            usize::from((percent > 0.0 && percent < 9.95) || (percent > 99.0 && percent < 100.0));
        let number = self.decimal(percent, precision);
        if self.leading_percent {
            format!("%{number}")
        } else {
            format!("{number}%")
        }
    }

    fn decimal(self, value: f64, precision: usize) -> String {
        let text = format!("{value:.precision$}");
        if self.decimal_comma {
            text.replace('.', ",")
        } else {
            text
        }
    }
}

#[cfg(test)]
mod tests {
    use super::NumberStyle;

    #[test]
    fn formats_file_sizes_per_locale() {
        assert_eq!(NumberStyle::ENGLISH.file_size(812), "812 B");
        assert_eq!(NumberStyle::ENGLISH.file_size(1_536), "1.5 KB");
        assert_eq!(NumberStyle::TURKISH.file_size(1_536), "1,5 KB");
        assert_eq!(NumberStyle::ENGLISH.file_size(250 * 1024 * 1024), "250 MB");
    }

    #[test]
    fn formats_percentages_per_locale() {
        assert_eq!(NumberStyle::ENGLISH.percentage(0.424), "42%");
        assert_eq!(NumberStyle::TURKISH.percentage(0.424), "%42");
        assert_eq!(NumberStyle::TURKISH.percentage(-0.031), "%3,1");
        assert_eq!(NumberStyle::ENGLISH.percentage(0.9971), "99.7%");
        assert_eq!(NumberStyle::ENGLISH.percentage(1.0), "100%");
    }
}
