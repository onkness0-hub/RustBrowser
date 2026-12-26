// SPDX-License-Identifier: MIT

//! Масштаб страницы: фиксированные ступени, как в Chrome.

/// Доступные значения масштаба (1.0 — 100%).
pub const ZOOM_STEPS: &[f64] = &[
    0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0,
];

/// Следующее/предыдущее значение масштаба относительно `current`.
///
/// `delta = 1` — увеличить, `-1` — уменьшить. На краях диапазона значение
/// остаётся крайним. Некорректный `current` считается равным 100%.
pub fn step(current: f64, delta: i32) -> f64 {
    let current = if current.is_finite() && current > 0.0 {
        current
    } else {
        1.0
    };
    let index = ZOOM_STEPS
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (current - **a).abs().total_cmp(&(current - **b).abs()))
        .map(|(index, _)| index as i32)
        .unwrap_or(0);
    let next = (index + delta).clamp(0, ZOOM_STEPS.len() as i32 - 1) as usize;
    ZOOM_STEPS[next]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_steps_from_100_percent() {
        assert_eq!(step(1.0, 1), 1.1);
        assert_eq!(step(1.0, -1), 0.9);
        assert_eq!(step(1.1, 1), 1.25);
        assert_eq!(step(0.9, -1), 0.8);
    }

    #[test]
    fn zoom_clamps_at_limits() {
        assert_eq!(step(3.0, 1), 3.0);
        assert_eq!(step(0.5, -1), 0.5);
        let mut zoom = 1.0;
        for _ in 0..50 {
            zoom = step(zoom, 1);
        }
        assert_eq!(zoom, 3.0);
        for _ in 0..50 {
            zoom = step(zoom, -1);
        }
        assert_eq!(zoom, 0.5);
    }

    #[test]
    fn zoom_snaps_unknown_value_to_nearest_step() {
        assert_eq!(step(1.05, 1), 1.1);
        assert_eq!(step(f64::NAN, 1), 1.1);
        assert_eq!(step(0.0, -1), 0.9);
        assert_eq!(step(-5.0, 0), 1.0);
    }
}
