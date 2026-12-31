//! Where the video window stands, in physical pixels. The video's own shape
//! is kept throughout, and nothing here leaves a screen's work area.

/// The smallest the engine lets its video window be, in logical pixels.
const LEAST: (f64, f64) = (284.0, 160.0);
/// The width and the distance from the corner it first opens with.
const FIRST_WIDTH: f64 = 404.0;
const MARGIN: f64 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Frame {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// A side, or a corner made of two: -1 is left or top, 1 is right or bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Edge(pub i8, pub i8);

/// A screen the window can be on.
#[derive(Clone, Copy, Debug)]
pub(super) struct Screen {
    pub work: Frame,
    pub scale: f64,
}

/// Width over height, within what a window can show.
pub(super) fn shape(width: f64, height: f64) -> f64 {
    let shape = width / height;
    if shape.is_finite() && shape > 0.0 {
        shape.clamp(0.25, 4.0)
    } else {
        16.0 / 9.0
    }
}

fn sized(width: f64, shape: f64, room: (i32, i32), scale: f64) -> (i32, i32) {
    let least = LEAST.0.max(LEAST.1 * shape) * scale;
    let most = f64::from(room.0).min(f64::from(room.1) * shape).max(1.0);
    let width = width.max(least).min(most);
    (
        (width.round() as i32).max(1),
        ((width / shape).round() as i32).max(1),
    )
}

fn within(start: i32, length: i32, from: i32, room: i32) -> i32 {
    start.clamp(from, from + (room - length).max(0))
}

/// `frame` brought to the video's shape and wholly onto the screen.
pub(super) fn settle(frame: Frame, shape: f64, screen: Screen) -> Frame {
    let Screen { work, scale } = screen;
    let (width, height) = sized(
        f64::from(frame.width),
        shape,
        (work.width, work.height),
        scale,
    );
    // It stays in the corner it is nearest to.
    let right = frame.x + frame.width / 2 > work.x + work.width / 2;
    let bottom = frame.y + frame.height / 2 > work.y + work.height / 2;
    let x = if right {
        frame.x + frame.width - width
    } else {
        frame.x
    };
    let y = if bottom {
        frame.y + frame.height - height
    } else {
        frame.y
    };
    Frame {
        x: within(x, width, work.x, work.width),
        y: within(y, height, work.y, work.height),
        width,
        height,
    }
}

/// Another video has begun in the window: about as large as the last.
pub(super) fn reshape(frame: Frame, shape: f64, screen: Screen) -> Frame {
    let area = f64::from(frame.width) * f64::from(frame.height);
    let width = (area * shape).sqrt().round() as i32;
    let grown = Frame {
        x: frame.x
            + if nearest_right(frame, screen) {
                frame.width - width
            } else {
                0
            },
        width,
        ..frame
    };
    settle(grown, shape, screen)
}

fn nearest_right(frame: Frame, Screen { work, .. }: Screen) -> bool {
    frame.x + frame.width / 2 > work.x + work.width / 2
}

/// Where it opens before it has ever been moved.
pub(super) fn first(shape: f64, screen: Screen) -> Frame {
    let Screen { work, scale } = screen;
    let width = (FIRST_WIDTH * scale).round() as i32;
    let height = (f64::from(width) / shape).round() as i32;
    let margin = (MARGIN * scale).round() as i32;
    settle(
        Frame {
            x: work.x + work.width - margin - width,
            y: work.y + work.height - margin - height,
            width,
            height,
        },
        shape,
        screen,
    )
}

/// `frame` pulled by `edge` to the size `wanted`; the opposite side stays.
pub(super) fn pull(
    frame: Frame,
    edge: Edge,
    wanted: (i32, i32),
    shape: f64,
    screen: Screen,
) -> Frame {
    let Screen { work, scale } = screen;
    let by_height = f64::from(wanted.1) * shape;
    let width = match edge {
        Edge(0, _) => by_height,
        Edge(_, 0) => f64::from(wanted.0),
        _ => by_height.max(f64::from(wanted.0)),
    };
    let (right, bottom) = (frame.x + frame.width, frame.y + frame.height);
    let room = (
        match edge.0 {
            0 => work.width,
            1 => work.x + work.width - frame.x,
            _ => right - work.x,
        },
        match edge.1 {
            0 => work.height,
            1 => work.y + work.height - frame.y,
            _ => bottom - work.y,
        },
    );
    let (width, height) = sized(width, shape, room, scale);
    Frame {
        x: match edge.0 {
            0 => within(frame.x, width, work.x, work.width),
            1 => frame.x,
            _ => right - width,
        },
        y: match edge.1 {
            0 => within(frame.y, height, work.y, work.height),
            1 => frame.y,
            _ => bottom - height,
        },
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: f64 = 16.0 / 9.0;
    const SCREEN: Screen = Screen {
        work: Frame {
            x: 2560,
            y: -152,
            width: 1920,
            height: 1040,
        },
        scale: 1.25,
    };

    fn frame(x: i32, y: i32, width: i32, height: i32) -> Frame {
        Frame {
            x,
            y,
            width,
            height,
        }
    }

    fn inside(frame: Frame) {
        let work = SCREEN.work;
        assert!(frame.x >= work.x && frame.y >= work.y, "{frame:?}");
        assert!(frame.x + frame.width <= work.x + work.width, "{frame:?}");
        assert!(frame.y + frame.height <= work.y + work.height, "{frame:?}");
    }

    #[test]
    fn it_opens_in_the_corner_in_the_videos_shape() {
        let wide = first(WIDE, SCREEN);
        assert_eq!((wide.width, wide.height), (505, 284));
        assert_eq!(wide.x + wide.width, 2560 + 1920 - 30);
        for shape in [0.25, 9.0 / 16.0, 1.0, 21.0 / 9.0, 4.0] {
            let frame = first(shape, SCREEN);
            inside(frame);
            let shown = f64::from(frame.width) / f64::from(frame.height);
            assert!((shown / shape - 1.0).abs() < 0.02, "{shape} {frame:?}");
        }
    }

    #[test]
    fn a_place_on_a_screen_that_is_gone_comes_back_into_view() {
        for lost in [
            frame(-3000, 5000, 505, 284),
            frame(9000, 100, 505, 284),
            frame(i32::MIN / 4, 0, 100_000, 3),
        ] {
            inside(settle(lost, WIDE, SCREEN));
        }
        let kept = frame(3000, 100, 640, 360);
        assert_eq!(settle(kept, WIDE, SCREEN), kept);
    }

    #[test]
    fn between_screens_of_different_scale_it_is_never_too_small_nor_moved_away() {
        let main = Screen {
            work: frame(0, 0, 2560, 1392),
            scale: 1.0,
        };
        // The smallest there is on the main screen, dropped on the other one.
        let least = settle(frame(2000, 100, 1, 1), WIDE, main);
        assert_eq!((least.width, least.height), (284, 160));
        let dropped = settle(
            Frame {
                x: 2700,
                y: 0,
                ..least
            },
            WIDE,
            SCREEN,
        );
        assert_eq!(dropped, frame(2700, 0, 356, 200));
        // And brought back, it stays as it is.
        let home = Frame { x: 900, ..dropped };
        assert_eq!(settle(home, WIDE, main), home);
    }

    #[test]
    fn every_edge_keeps_the_shape_and_the_opposite_side() {
        for (dx, dy) in [
            (-1, -1),
            (0, -1),
            (1, -1),
            (-1, 0),
            (1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
        ] {
            for shape in [WIDE, 1.0, 9.0 / 16.0] {
                let start = settle(frame(3200, 100, 420, 360), shape, SCREEN);
                for wanted in [(700, 400), (10, 10), (9000, 9000)] {
                    let pulled = pull(start, Edge(dx, dy), wanted, shape, SCREEN);
                    inside(pulled);
                    let shown = f64::from(pulled.width) / f64::from(pulled.height);
                    assert!((shown / shape - 1.0).abs() < 0.02, "{pulled:?}");
                    assert!(pulled.width >= 355, "{pulled:?}");
                    match dx {
                        1 => assert_eq!(pulled.x, start.x),
                        -1 => assert_eq!(pulled.x + pulled.width, start.x + start.width),
                        _ => {}
                    }
                    match dy {
                        1 => assert_eq!(pulled.y, start.y),
                        -1 => assert_eq!(pulled.y + pulled.height, start.y + start.height),
                        _ => {}
                    }
                }
            }
        }
    }

    #[test]
    fn a_video_of_another_shape_keeps_the_corner_and_about_the_size() {
        let start = first(WIDE, SCREEN);
        let tall = reshape(start, 9.0 / 16.0, SCREEN);
        inside(tall);
        assert_eq!(tall.x + tall.width, start.x + start.width);
        assert_eq!(tall.y + tall.height, start.y + start.height);
        assert!(tall.height > tall.width);
    }

    #[test]
    fn a_video_without_a_size_is_shown_wide() {
        for (width, height) in [(0.0, 0.0), (f64::NAN, 1.0), (1.0, 0.0), (-4.0, 3.0)] {
            assert_eq!(shape(width, height), WIDE);
        }
        assert_eq!(shape(10_000.0, 1.0), 4.0);
    }
}
