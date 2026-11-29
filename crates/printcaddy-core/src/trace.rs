//! Outline trace, the same defaults as the live Image to SVG tool.
//! One colour, cut at a threshold, tiny specks dropped, width in millimetres.

#[derive(Clone, Copy, Debug)]
pub struct TraceOptions {
    pub threshold: u8,
    pub invert: bool,
    pub detail: u8,
    pub specks: u32,
    pub width_mm: f32,
}

impl Default for TraceOptions {
    fn default() -> Self {
        Self {
            threshold: 128,
            invert: false,
            detail: 3,
            specks: 8,
            width_mm: 80.0,
        }
    }
}

/// The cut the live tool picks when a picture loads.
pub fn otsu(gray: &[u8]) -> u8 {
    if gray.is_empty() {
        return 128;
    }
    let mut hist = [0u32; 256];
    for value in gray {
        hist[*value as usize] += 1;
    }
    let total = gray.len() as f32;
    let mut sum = 0.0;
    for (tone, count) in hist.iter().enumerate() {
        sum += tone as f32 * *count as f32;
    }
    let mut best = 0.0;
    let mut threshold = 128u8;
    let mut back = 0.0;
    let mut back_sum = 0.0;
    for (tone, count) in hist.iter().enumerate() {
        back += *count as f32;
        if back == 0.0 {
            continue;
        }
        let fore = total - back;
        if fore == 0.0 {
            break;
        }
        back_sum += tone as f32 * *count as f32;
        let mean_back = back_sum / back;
        let mean_fore = (sum - back_sum) / fore;
        let score = back * fore * (mean_back - mean_fore).powi(2);
        if score > best {
            best = score;
            threshold = tone as u8;
        }
    }
    threshold
}

/// Grey pixels, row by row, become one filled SVG outline.
pub fn trace_outline(width: usize, height: usize, gray: &[u8], options: TraceOptions) -> String {
    if width == 0 || height == 0 || gray.len() < width * height {
        return String::new();
    }
    let inside = |x: isize, y: isize| {
        if x < 0 || y < 0 || x >= width as isize || y >= height as isize {
            return false;
        }
        let value = gray[y as usize * width + x as usize];
        let dark = value < options.threshold;
        if options.invert { !dark } else { dark }
    };
    let mut segments = Vec::new();
    for y in 0..height as isize {
        for x in 0..width as isize {
            let here = inside(x, y);
            if here == inside(x + 1, y) && here == inside(x, y + 1) {
                continue;
            }
            if here != inside(x + 1, y) {
                segments.push(((x + 1, y), (x + 1, y + 1)));
            }
            if here != inside(x, y + 1) {
                segments.push(((x, y + 1), (x + 1, y + 1)));
            }
        }
    }
    let loops = chain(&segments);
    let tolerance = match options.detail {
        1 => 3.0,
        2 => 2.0,
        4 => 0.8,
        5 => 0.5,
        _ => 1.2,
    };
    let scale = if width == 0 { 1.0 } else { options.width_mm / width as f32 };
    let mut paths = String::new();
    for mut loop_pts in loops {
        if loop_pts.len() < options.specks.max(3) as usize {
            continue;
        }
        simplify(&mut loop_pts, tolerance);
        if loop_pts.len() < 3 {
            continue;
        }
        paths.push_str("<path d=\"");
        for (index, (x, y)) in loop_pts.iter().enumerate() {
            let sx = *x as f32 * scale;
            let sy = *y as f32 * scale;
            if index == 0 {
                paths.push_str(&format!("M {sx:.2} {sy:.2}"));
            } else {
                paths.push_str(&format!(" L {sx:.2} {sy:.2}"));
            }
        }
        paths.push_str(" Z\" fill=\"#8A98A6\"/>");
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w:.2} {h:.2}\">{paths}</svg>",
        w = width as f32 * scale,
        h = height as f32 * scale
    )
}

fn chain(segments: &[((isize, isize), (isize, isize))]) -> Vec<Vec<(isize, isize)>> {
    use std::collections::HashMap;
    let mut next: HashMap<(isize, isize), Vec<(isize, isize)>> = HashMap::new();
    for (a, b) in segments {
        next.entry(*a).or_default().push(*b);
        next.entry(*b).or_default().push(*a);
    }
    let mut used = std::collections::HashSet::new();
    let mut loops = Vec::new();
    for (start, other) in segments {
        let key = if start <= other { (*start, *other) } else { (*other, *start) };
        if !used.insert(key) {
            continue;
        }
        let mut loop_pts = vec![*start];
        let mut prev = *start;
        let mut cur = *other;
        for _ in 0..segments.len() + 2 {
            loop_pts.push(cur);
            if cur == *start {
                loop_pts.pop();
                break;
            }
            let Some(options) = next.get(&cur) else { break };
            let mut found = None;
            for cand in options {
                if *cand == prev {
                    continue;
                }
                let mark = if cur <= *cand { (cur, *cand) } else { (*cand, cur) };
                if used.contains(&mark) {
                    continue;
                }
                found = Some((*cand, mark));
                break;
            }
            let Some((cand, mark)) = found else { break };
            used.insert(mark);
            prev = cur;
            cur = cand;
        }
        if loop_pts.len() >= 3 && cur == *start {
            loops.push(loop_pts);
        }
    }
    loops
}

fn simplify(points: &mut Vec<(isize, isize)>, tolerance: f32) {
    if tolerance <= 0.5 || points.len() < 4 {
        return;
    }
    let mut kept = Vec::new();
    let mut last = points[0];
    kept.push(last);
    for point in points.iter().skip(1) {
        let dx = (point.0 - last.0) as f32;
        let dy = (point.1 - last.1) as f32;
        if dx * dx + dy * dy >= tolerance * tolerance {
            kept.push(*point);
            last = *point;
        }
    }
    *points = kept;
}
