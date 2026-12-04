//! Reading a surface at a point and along a line, and the drawing's lines the tools work along or within.
//!
//! A [`Locator`] buckets the surface's triangles on a grid, so finding the triangle under a point or the triangles
//! a line crosses looks at a few buckets, not every triangle. Along a line the surface is read where the line
//! enters and leaves each triangle: between those points the ground is straight, so the profile is exact.

use cadcraft_doc::{EntityKind, Handle};
use serde_json::Value;

use super::surface::Tin;
use crate::cmd::bad;
use crate::{Result, Session};

/// A point in drawing coordinates.
pub type P2 = (f64, f64);

pub struct Locator<'a> {
    pub tin: &'a Tin,
    min: P2,
    cell: f64,
    cols: usize,
    rows: usize,
    buckets: Vec<Vec<u32>>,
}

impl<'a> Locator<'a> {
    pub fn new(tin: &'a Tin) -> Self {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for s in &tin.stations {
            (x0, y0, x1, y1) = (x0.min(s.x), y0.min(s.y), x1.max(s.x), y1.max(s.y));
        }
        let n = tin.triangles.len().max(1) as f64;
        let cell = (((x1 - x0) * (y1 - y0)).max(1e-9) / n).sqrt().max(1e-6) * 2.0;
        let cols = (((x1 - x0) / cell).floor() as usize + 1).min(4096);
        let rows = (((y1 - y0) / cell).floor() as usize + 1).min(4096);
        let cell = cell.max((x1 - x0) / cols as f64).max((y1 - y0) / rows as f64);
        let mut buckets = vec![Vec::new(); cols * rows];
        for (t, tri) in tin.triangles.iter().enumerate() {
            let ps = tri.map(|i| tin.stations[i]);
            let (bx0, bx1) = (ps.iter().map(|p| p.x).fold(f64::INFINITY, f64::min), ps.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max));
            let (by0, by1) = (ps.iter().map(|p| p.y).fold(f64::INFINITY, f64::min), ps.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max));
            let (c0, c1) = (((bx0 - x0) / cell) as usize, (((bx1 - x0) / cell) as usize).min(cols - 1));
            let (r0, r1) = (((by0 - y0) / cell) as usize, (((by1 - y0) / cell) as usize).min(rows - 1));
            for r in r0..=r1 {
                for c in c0..=c1 {
                    buckets[r * cols + c].push(t as u32);
                }
            }
        }
        Self { tin, min: (x0, y0), cell, cols, rows, buckets }
    }

    /// Drawing coordinates to the surface's own.
    pub fn local(&self, p: P2) -> P2 {
        (p.0 - self.tin.origin[0], p.1 - self.tin.origin[1])
    }

    fn bucket(&self, q: P2) -> Option<&[u32]> {
        let (c, r) = ((q.0 - self.min.0) / self.cell, (q.1 - self.min.1) / self.cell);
        if c < 0.0 || r < 0.0 {
            return None;
        }
        let (c, r) = (c as usize, r as usize);
        (c < self.cols && r < self.rows).then(|| self.buckets[r * self.cols + c].as_slice())
    }

    /// The barycentric weights of `q` (local) in triangle `t`, when it is inside (with a little give).
    fn weights(&self, t: usize, q: P2) -> Option<[f64; 3]> {
        let [a, b, c] = self.tin.triangles[t].map(|i| self.tin.stations[i]);
        let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
        if d.abs() < 1e-18 {
            return None;
        }
        let wa = ((b.y - c.y) * (q.0 - c.x) + (c.x - b.x) * (q.1 - c.y)) / d;
        let wb = ((c.y - a.y) * (q.0 - c.x) + (a.x - c.x) * (q.1 - c.y)) / d;
        let wc = 1.0 - wa - wb;
        let give = -1e-9;
        (wa >= give && wb >= give && wc >= give).then_some([wa, wb, wc])
    }

    /// The ground's height at `p` (drawing coordinates), or `None` off the surface.
    pub fn z_at(&self, p: P2) -> Option<f64> {
        let q = self.local(p);
        for &t in self.bucket(q)? {
            if let Some(w) = self.weights(t as usize, q) {
                let [a, b, c] = self.tin.triangles[t as usize].map(|i| self.tin.stations[i].z);
                return Some(w[0] * a + w[1] * b + w[2] * c);
            }
        }
        None
    }

    /// The ground along `a`→`b` (drawing coordinates): runs of (fraction along, height) where the line is over
    /// the surface, each point where the line enters or leaves a triangle. Gaps (off the surface) split runs.
    pub fn along(&self, a: P2, b: P2) -> Vec<Vec<(f64, f64)>> {
        let (la, lb) = (self.local(a), self.local(b));
        let len = (lb.0 - la.0).hypot(lb.1 - la.1);
        let mut seen = std::collections::HashSet::new();
        let steps = ((len / (self.cell * 0.5)).ceil() as usize).clamp(1, 1_000_000);
        for k in 0..=steps {
            let f = k as f64 / steps as f64;
            let q = (la.0 + f * (lb.0 - la.0), la.1 + f * (lb.1 - la.1));
            // The buckets about the point, so a line along a bucket edge misses none.
            for (dx, dy) in [(0.0, 0.0), (self.cell * 0.5, 0.0), (-self.cell * 0.5, 0.0), (0.0, self.cell * 0.5), (0.0, -self.cell * 0.5)] {
                if let Some(ts) = self.bucket((q.0 + dx, q.1 + dy)) {
                    seen.extend(ts.iter().copied());
                }
            }
        }
        // Each triangle's piece of the line, by clipping to its three sides.
        let mut pieces: Vec<(f64, f64, f64, f64)> = Vec::new();
        for t in seen {
            let tri = self.tin.triangles[t as usize];
            let ps = tri.map(|i| self.tin.stations[i]);
            let ccw = (ps[1].x - ps[0].x) * (ps[2].y - ps[0].y) - (ps[1].y - ps[0].y) * (ps[2].x - ps[0].x) > 0.0;
            let (mut t0, mut t1) = (0.0f64, 1.0f64);
            let mut empty = false;
            for k in 0..3 {
                let (p, q) = if ccw { (ps[k], ps[(k + 1) % 3]) } else { (ps[(k + 1) % 3], ps[k]) };
                // Inside is left of p→q: cross((q − p), (x − p)) ≥ 0, linear in the fraction along the line.
                let f = |x: P2| (q.x - p.x) * (x.1 - p.y) - (q.y - p.y) * (x.0 - p.x);
                let (fa, fb) = (f(la), f(lb));
                let scale = (q.x - p.x).hypot(q.y - p.y) * len.max(1e-12) * 1e-12;
                if fa < -scale && fb < -scale {
                    empty = true;
                    break;
                }
                if (fa - fb).abs() > 0.0 {
                    let cross = fa / (fa - fb);
                    if fa < 0.0 && fb >= 0.0 {
                        t0 = t0.max(cross);
                    } else if fa >= 0.0 && fb < 0.0 {
                        t1 = t1.min(cross);
                    }
                }
            }
            if empty || t1 - t0 <= 1e-12 {
                continue;
            }
            let z = |f: f64| {
                let q = (la.0 + f * (lb.0 - la.0), la.1 + f * (lb.1 - la.1));
                self.weights(t as usize, q).or_else(|| self.weights_loose(t as usize, q)).map(|w| w[0] * ps[0].z + w[1] * ps[1].z + w[2] * ps[2].z)
            };
            if let (Some(z0), Some(z1)) = (z(t0), z(t1)) {
                pieces.push((t0, z0, t1, z1));
            }
        }
        pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
        let gap = 1e-9_f64.max(1e-6 / len.max(1e-9));
        let mut runs: Vec<Vec<(f64, f64)>> = Vec::new();
        for (t0, z0, t1, z1) in pieces {
            match runs.last_mut() {
                Some(run) if run.last().is_some_and(|&(t, _)| t0 <= t + gap) => {
                    if run.last().is_some_and(|&(t, _)| t1 > t) {
                        run.push((t1, z1));
                    }
                }
                _ => runs.push(vec![(t0, z0), (t1, z1)]),
            }
        }
        runs
    }

    /// Weights without the inside test (a point on an edge, by rounding just outside).
    fn weights_loose(&self, t: usize, q: P2) -> Option<[f64; 3]> {
        let [a, b, c] = self.tin.triangles[t].map(|i| self.tin.stations[i]);
        let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
        if d.abs() < 1e-18 {
            return None;
        }
        let wa = ((b.y - c.y) * (q.0 - c.x) + (c.x - b.x) * (q.1 - c.y)) / d;
        let wb = ((c.y - a.y) * (q.0 - c.x) + (a.x - c.x) * (q.1 - c.y)) / d;
        Some([wa, wb, 1.0 - wa - wb])
    }
}

/// The vertices of a line object (polyline, 3D polyline or line) and whether it closes; arcs of a polyline are
/// followed in short chords.
pub fn line_points(s: &Session, handle: &Value, what: &str) -> Result<(Vec<P2>, bool)> {
    let h = handle
        .as_str()
        .and_then(Handle::parse_hex)
        .or_else(|| handle.as_u64().map(Handle))
        .ok_or_else(|| bad(what, format!("{handle} is not an object handle")))?;
    let d = s.doc()?;
    let e = d.entity(h).ok_or_else(|| bad(what, format!("no object {}", h.hex())))?;
    Ok(match &e.kind {
        EntityKind::LwPolyline(pl) => {
            let n = pl.vertices.len();
            let mut pts = Vec::new();
            for i in 0..n {
                let v = &pl.vertices[i];
                pts.push((v.p.x, v.p.y));
                let last = i + 1 == n;
                if last && !pl.closed {
                    break;
                }
                let w = &pl.vertices[(i + 1) % n];
                if v.bulge.abs() > 1e-9 {
                    // The arc's sagitta-true chords: 4·atan(bulge) is the included angle.
                    let angle = 4.0 * v.bulge.atan();
                    let chord = (w.p.x - v.p.x).hypot(w.p.y - v.p.y);
                    let r = chord / (2.0 * (angle / 2.0).sin().abs().max(1e-12));
                    let (mx, my) = ((v.p.x + w.p.x) / 2.0, (v.p.y + w.p.y) / 2.0);
                    let (dx, dy) = ((w.p.x - v.p.x) / chord.max(1e-12), (w.p.y - v.p.y) / chord.max(1e-12));
                    let off = r * (angle / 2.0).cos() * angle.signum();
                    let (cx, cy) = (mx - dy * off, my + dx * off);
                    let a0 = (v.p.y - cy).atan2(v.p.x - cx);
                    let parts = ((angle.abs() / (std::f64::consts::PI / 32.0)).ceil() as usize).max(2);
                    for k in 1..parts {
                        let a = a0 + angle * k as f64 / parts as f64;
                        pts.push((cx + r * a.cos(), cy + r * a.sin()));
                    }
                }
            }
            (pts, pl.closed)
        }
        EntityKind::Polyline3d(pl) => (pl.points.iter().map(|p| (p.x, p.y)).collect(), pl.closed),
        EntityKind::Line(l) => (vec![(l.a.x, l.a.y), (l.b.x, l.b.y)], false),
        _ => return Err(bad(what, "pick a polyline, 3D polyline or line")),
    })
}

/// Whether `p` is inside the ring `poly` (even–odd).
pub fn inside(p: P2, poly: &[P2]) -> bool {
    let mut c = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + n - 1) % n]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            c = !c;
        }
    }
    c
}

/// Signed area of a ring (counter-clockwise positive).
pub fn ring_area(poly: &[P2]) -> f64 {
    let n = poly.len();
    (0..n).map(|i| poly[i].0 * poly[(i + 1) % n].1 - poly[(i + 1) % n].0 * poly[i].1).sum::<f64>() / 2.0
}

/// A ring with its closing point (equal to the first) taken off.
pub fn open_ring(mut pts: Vec<P2>) -> Vec<P2> {
    while pts.len() > 1 && pts.first().zip(pts.last()).is_some_and(|(a, b)| (a.0 - b.0).hypot(a.1 - b.1) < 1e-9) {
        pts.pop();
    }
    pts
}

/// Chainage as surveyors write it: 1+234.56 (thousands, then the rest).
pub fn chainage(d: f64, decimals: usize) -> String {
    let d = d.max(0.0);
    let k = (d / 1000.0).floor();
    format!("{}+{:0w$.p$}", k as i64, d - k * 1000.0, w = if decimals > 0 { 4 + decimals } else { 3 }, p = decimals)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::cmd::xpress::surface::Source;

    fn plane() -> Tin {
        // z = 100 + x/10 over a 50 × 50 square of points 5 apart, about (1000, 2000).
        let mut points = Vec::new();
        for i in 0..=10 {
            for j in 0..=10 {
                let (x, y) = (1000.0 + i as f64 * 5.0, 2000.0 + j as f64 * 5.0);
                points.push([x, y, 100.0 + (x - 1000.0) / 10.0]);
            }
        }
        Tin::build(&Source { points, breaklines: Vec::new() }, None).unwrap()
    }

    #[test]
    fn heights_on_a_plane_are_exact() {
        let tin = plane();
        let at = Locator::new(&tin);
        assert!((at.z_at((1012.3, 2033.3)).unwrap() - 101.23).abs() < 1e-9);
        assert!(at.z_at((990.0, 2010.0)).is_none());
    }

    #[test]
    fn a_line_over_the_surface_reads_it_where_it_crosses_triangles() {
        let tin = plane();
        let at = Locator::new(&tin);
        // From off the surface (x 990) across it to off it again (x 1060).
        let runs = at.along((990.0, 2012.0), (1060.0, 2012.0));
        assert_eq!(runs.len(), 1);
        let run = &runs[0];
        let (t0, z0) = run[0];
        let (t1, z1) = run[run.len() - 1];
        assert!((990.0 + t0 * 70.0 - 1000.0).abs() < 1e-6 && (z0 - 100.0).abs() < 1e-6, "{run:?}");
        assert!((990.0 + t1 * 70.0 - 1050.0).abs() < 1e-6 && (z1 - 105.0).abs() < 1e-6);
        assert!(run.len() > 10);
        assert!(run.windows(2).all(|w| w[1].0 >= w[0].0));
    }

    #[test]
    fn chainages_read_as_surveyors_write_them() {
        assert_eq!(chainage(0.0, 0), "0+000");
        assert_eq!(chainage(1234.5, 0), "1+234");
        assert_eq!(chainage(1234.5, 2), "1+234.50");
        assert_eq!(chainage(20.0, 1), "0+020.0");
    }

    #[test]
    fn rings() {
        let sq = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        assert!(inside((5.0, 5.0), &sq) && !inside((15.0, 5.0), &sq));
        assert_eq!(ring_area(&sq), 100.0);
    }
}
