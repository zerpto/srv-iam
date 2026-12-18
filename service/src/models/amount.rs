use sea_orm::prelude::Decimal;

/// Most decimals an approval amount may carry (the column has four).
pub const MAX_SCALE: u32 = 4;

/// Reads a decimal string: digits with an optional dot fraction, never
/// negative, no sign, no thousands separator, at most [`MAX_SCALE`] decimals.
/// `None` for anything else.
#[must_use]
pub fn parse(text: &str) -> Option<Decimal> {
    let text = text.trim();
    let valid = !text.is_empty()
        && text.chars().all(|c| c.is_ascii_digit() || c == '.')
        && text.matches('.').count() <= 1
        && !text.starts_with('.')
        && !text.ends_with('.');
    let value: Decimal = valid.then(|| text.parse().ok()).flatten()?;
    (value.scale() <= MAX_SCALE || value == value.round_dp(MAX_SCALE)).then_some(value)
}

/// An amount as the API writes it: a string with at least two decimals.
#[must_use]
pub fn format(amount: &Decimal) -> String {
    let text = format!("{:.4}", amount.round_dp(MAX_SCALE));
    let trimmed = text.trim_end_matches('0');
    let decimals = trimmed.split_once('.').map_or(0, |(_, d)| d.len());
    if decimals >= 2 {
        trimmed.to_string()
    } else {
        format!("{:.2}", amount.round_dp(MAX_SCALE))
    }
}
