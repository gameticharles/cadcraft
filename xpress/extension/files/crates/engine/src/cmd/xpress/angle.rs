//! Bearings as a Ghanaian surveyor types and prints them: whole-circle grid bearings, clockwise from grid north,
//! in degrees, minutes and seconds (`070°12'30"`), as Xpress Survey's src/survey/angles.ts writes and reads them.
//!
//! Read: `070°12'30"`, `70 12 30`, `070-12-30`, `70:12:30`, `70d12'30"`, a quadrant bearing (`N45-30E`,
//! `S 12 30 W`), or decimal degrees (`70.2083`). With `dotted`, a bare decimal is DDD.MMSS (`70.1230` is
//! 70°12'30"), the form most total stations export.

/// Into [0, 360).
pub fn norm360(a: f64) -> f64 {
    let x = a.rem_euclid(360.0);
    if x >= 360.0 { 0.0 } else { x }
}

/// Into (−180, 180].
pub fn norm180(a: f64) -> f64 {
    let x = norm360(a);
    if x > 180.0 { x - 360.0 } else { x }
}

/// A bearing or angle typed by a surveyor, in decimal degrees, or `None` when it is not one.
pub fn parse(input: &str, dotted: bool) -> Option<f64> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    let upper = s.to_ascii_uppercase();
    // A quadrant bearing: N or S, the angle, E or W.
    if let (Some(first), Some(last)) = (upper.chars().next(), upper.chars().last())
        && matches!(first, 'N' | 'S')
        && matches!(last, 'E' | 'W')
        && upper.len() > 2
    {
        let a = parse(&s[1..s.len() - 1], dotted)?;
        if a > 90.0 {
            return None;
        }
        return Some(norm360(match (first, last) {
            ('N', 'E') => a,
            ('S', 'E') => 180.0 - a,
            ('S', 'W') => 180.0 + a,
            _ => 360.0 - a,
        }));
    }
    let negative = s.starts_with('-');
    let body = if negative { &s[1..] } else { s };
    let symbols = |c: char| matches!(c, '°' | 'º' | '\'' | '’' | '′' | '"' | '”' | '″' | 'd' | 'D' | 'm' | 'M' | 's' | 'S');
    let separated = body.chars().any(|c| symbols(c) || c == ' ' || c == '-' || c == ':' || c == '\t');
    let value = if separated {
        let cleaned: String = body.chars().map(|c| if symbols(c) { ' ' } else { c }).collect();
        let parts: Vec<&str> = cleaned.split([' ', '-', ':', '\t']).filter(|p| !p.is_empty()).collect();
        if parts.is_empty() || parts.len() > 3 {
            return None;
        }
        let nums: Vec<f64> = parts.iter().map(|p| p.parse::<f64>()).collect::<std::result::Result<_, _>>().ok()?;
        let (d, m, sec) = (nums[0], nums.get(1).copied().unwrap_or(0.0), nums.get(2).copied().unwrap_or(0.0));
        if nums.len() > 1 && (d.fract() != 0.0 || !(0.0..60.0).contains(&m) || !(0.0..60.0).contains(&sec)) {
            return None;
        }
        if nums.len() > 2 && m.fract() != 0.0 {
            return None;
        }
        d + m / 60.0 + sec / 3600.0
    } else if dotted {
        let (d, frac) = body.split_once('.').unwrap_or((body, ""));
        if d.is_empty() || !d.chars().all(|c| c.is_ascii_digit()) || !frac.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let f = format!("{frac:0<4}");
        let m: f64 = f[0..2].parse().ok()?;
        let sec: f64 = format!("{}.{}", &f[2..4], if f.len() > 4 { &f[4..] } else { "0" }).parse().ok()?;
        if m >= 60.0 || sec >= 60.0 {
            return None;
        }
        d.parse::<f64>().ok()? + m / 60.0 + sec / 3600.0
    } else {
        body.parse::<f64>().ok()?
    };
    value.is_finite().then_some(if negative { -value } else { value })
}

/// Degrees, minutes and seconds of `a` (≥ 0), the seconds rounded to `decimals` and carried up.
pub fn dms(a: f64, decimals: usize) -> (u32, u32, f64) {
    let factor = 10f64.powi(decimals as i32);
    let total = (a.abs() * 3600.0 * factor).round() / factor;
    let d = (total / 3600.0).floor();
    let m = ((total - d * 3600.0) / 60.0).floor();
    let s = total - d * 3600.0 - m * 60.0;
    (d as u32, m as u32, s.max(0.0))
}

/// A whole-circle bearing as plans print it: `070°12'30"` (seconds to `decimals`), or `070°12'` when `seconds` is
/// false. `degree` is the sign used: "°" for the command line, "%%d" for drawn text.
pub fn bearing(a: f64, seconds: bool, decimals: usize, degree: &str) -> String {
    let b = norm360(a);
    if !seconds {
        let total = (b * 60.0).round() as u64 % (360 * 60);
        return format!("{:03}{degree}{:02}'", total / 60, total % 60);
    }
    let (mut d, m, s) = dms(b, decimals);
    if d >= 360 {
        d -= 360;
    }
    let width = if decimals > 0 { decimals + 3 } else { 2 };
    format!("{d:03}{degree}{m:02}'{s:0width$.decimals$}\"")
}

/// An angle (a misclosure, a correction) with its sign: `-0°00'12"`, `0°01'05.5"`.
pub fn signed(a: f64, decimals: usize) -> String {
    let (d, m, s) = dms(a, decimals);
    let width = if decimals > 0 { decimals + 3 } else { 2 };
    format!("{}{d}°{m:02}'{s:0width$.decimals$}\"", if a < 0.0 && (d, m, s) != (0, 0, 0.0) { "-" } else { "" })
}

/// The grid bearing from `a` to `b` (east, north), clockwise from north.
pub fn between(a: (f64, f64), b: (f64, f64)) -> f64 {
    norm360((b.0 - a.0).atan2(b.1 - a.1).to_degrees())
}

/// The point `d` along bearing `brg` (degrees) from `a`.
pub fn ahead(a: (f64, f64), brg: f64, d: f64) -> (f64, f64) {
    let r = brg.to_radians();
    (a.0 + d * r.sin(), a.1 + d * r.cos())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Option<f64>, b: f64) {
        let a = a.unwrap_or(f64::NAN);
        assert!((a - b).abs() < 1e-9, "{a} vs {b}");
    }

    #[test]
    fn reads_the_ways_bearings_are_typed() {
        let b = 70.0 + 12.0 / 60.0 + 30.0 / 3600.0;
        near(parse("070°12'30\"", false), b);
        near(parse("70 12 30", false), b);
        near(parse("070-12-30", false), b);
        near(parse("70:12:30", false), b);
        near(parse("70d12'30\"", false), b);
        near(parse("70.1230", true), b);
        near(parse("70.5", false), 70.5);
        near(parse("70.3", true), 70.5);
        near(parse("N45-30E", false), 45.5);
        near(parse("S 45 30 E", false), 134.5);
        near(parse("S45W", false), 225.0);
        near(parse("N10W", false), 350.0);
        assert_eq!(parse("70 61", false), None);
        assert_eq!(parse("70.6230", true), None);
        assert_eq!(parse("abc", false), None);
        assert_eq!(parse("N100E", false), None);
    }

    #[test]
    fn prints_as_plans_do() {
        assert_eq!(bearing(70.0 + 12.0 / 60.0 + 30.0 / 3600.0, true, 0, "°"), "070°12'30\"");
        assert_eq!(bearing(359.99999, true, 0, "°"), "000°00'00\"");
        assert_eq!(bearing(5.25, false, 0, "%%d"), "005%%d15'");
        assert_eq!(bearing(12.0 + 1.0 / 60.0 + 5.25 / 3600.0, true, 1, "°"), "012°01'05.3\"");
        assert_eq!(signed(-12.0 / 3600.0, 0), "-0°00'12\"");
        assert!((between((0.0, 0.0), (1.0, 1.0)) - 45.0).abs() < 1e-12);
        assert!((between((0.0, 0.0), (-1.0, 0.0)) - 270.0).abs() < 1e-12);
        let p = ahead((10.0, 10.0), 90.0, 5.0);
        assert!((p.0 - 15.0).abs() < 1e-12 && (p.1 - 10.0).abs() < 1e-12);
    }
}
