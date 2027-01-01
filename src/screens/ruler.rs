use super::*;

// Same logical track is used for tick marks, pointer mapping and the native thumb.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Ruler {
    x: i32,
    y: i32,
    width: i32,
    home: bool,
}
impl Ruler {
    pub const HOME: Self = Self {
        x: 754,
        y: 386,
        width: 622,
        home: true,
    };
    pub const SETTINGS: Self = Self {
        x: 437,
        y: 579,
        width: 935,
        home: false,
    };
}

fn interval(minimum: i64) -> i64 {
    let mut power = 1;
    loop {
        for unit in [1, 2, 5] {
            if unit * power >= minimum {
                return unit * power;
            }
        }
        power *= 10;
    }
}

impl Screen {
    pub(crate) fn ruler(&mut self, track: Ruler) {
        let Ruler { x, y, width, home } = track;
        let start = i64::from(Memory::MIN.tenths());
        let end = i64::from(Memory::maximum().tenths());
        let range = (end - start).max(1);
        let pos = |step: i64| x + (((step - start) * i64::from(width) + range / 2) / range) as i32;
        let spacing = |px: i64| (range * px + i64::from(width) - 1) / i64::from(width);
        let major = interval(spacing(48));
        let minor = interval(spacing(4));
        let label_y = y + if home { 30 } else { 34 };
        let style = if home { "M14" } else { "M15" };
        self.line(x, y, x + width, y, "#AAAFA7", 1.);
        let mut ticks: Vec<_> = ((start / minor + 1) * minor..end)
            .step_by(minor as usize)
            .collect();
        ticks.insert(0, start);
        if end > start {
            ticks.push(end)
        }
        for value in ticks {
            let at = pos(value);
            let endpoint = value == start || value == end;
            let labeled = endpoint || (value % major == 0 && at - x >= 40 && x + width - at >= 42);
            let height = if labeled {
                if home { 30 } else { 33 }
            } else if (value * 2) % major == 0 {
                20
            } else {
                10
            };
            self.line(
                at,
                y - height,
                at,
                y,
                if labeled { K } else { "#9B9E97" },
                if labeled { 1.6 } else { 1. },
            );
            if labeled {
                let label = if value % 10 == 0 {
                    (value / 10).to_string()
                } else {
                    format!("{}.{}", value / 10, value % 10)
                };
                self.label(
                    at,
                    label_y,
                    &label,
                    style,
                    if endpoint { K } else { G },
                    "middle",
                );
            }
        }
        self.hit(
            x - 8,
            y - if home { 40 } else { 42 },
            width + 16,
            if home { 85 } else { 88 },
            "scale",
        );
    }
}
