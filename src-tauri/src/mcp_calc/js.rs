// The arithmetic of the webview, where it differs from Rust's: the figures must come out as the TypeScript gave them.

/// `Math.round`: halves go up (toward +infinity), not away from zero.
pub fn round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

/// `Math.round(v * 10) / 10`.
pub fn round1(v: f64) -> f64 {
    round(v * 10.0) / 10.0
}

/// `Math.min(hi, Math.max(lo, v))`.
pub fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    hi.min(lo.max(v))
}

pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// A value stored into a `Uint8ClampedArray`: clamped, rounded half to even.
pub fn clamped_u8(x: f64) -> u8 {
    if x.is_nan() || x <= 0.0 {
        0
    } else if x >= 255.0 {
        255
    } else {
        x.round_ties_even() as u8
    }
}

/// A number as a template literal prints it.
pub fn num(x: f64) -> String {
    if x == 0.0 {
        "0".to_string()
    } else if x.is_nan() {
        "NaN".to_string()
    } else if x.is_infinite() {
        if x > 0.0 { "Infinity".to_string() } else { "-Infinity".to_string() }
    } else {
        format!("{x}")
    }
}

/// Luma of an RGBA pixel, in the order the TypeScript adds the terms.
#[inline]
pub fn luma(r: f64, g: f64, b: f64) -> f64 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// `Math.sign`.
pub fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_like_math_round() {
        assert_eq!(round(2.5), 3.0);
        assert_eq!(round(-2.5), -2.0);
        assert_eq!(round(-2.6), -3.0);
        assert_eq!(round(0.49999999999999994), 0.0);
        assert_eq!(round1(1.25), 1.3);
        assert_eq!(num(-0.0), "0");
        assert_eq!(num(3.0), "3");
        assert_eq!(num(-1.5), "-1.5");
        assert_eq!(clamped_u8(2.5), 2);
        assert_eq!(clamped_u8(3.5), 4);
        assert_eq!(clamped_u8(300.0), 255);
    }
}
