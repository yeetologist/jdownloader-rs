use crate::table::Column;
use iced::{Point, Size, window};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, path::Path};

const FILE: &str = "desktop-layout.json";
const VERSION: u32 = 1;
const MAX_BYTES: u64 = 16 * 1024;
pub const MIN: Size = Size::new(900., 600.);
const MAX_SIDE: f32 = 16_384.;
const MAX_OFFSET: f32 = 100_000.;

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("Could not save the window layout in the state directory.")]
    Store,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Widths {
    pub id: u16,
    pub state: u16,
    pub progress: u16,
    pub actions: u16,
}

impl Default for Widths {
    fn default() -> Self {
        Self {
            id: 64,
            state: 102,
            progress: 150,
            actions: 192,
        }
    }
}

impl Widths {
    const fn range(column: Column) -> (u16, u16) {
        match column {
            Column::Id => (40, 160),
            Column::State => (72, 240),
            Column::Progress => (96, 360),
            Column::Actions => (150, 360),
        }
    }

    fn slot(&mut self, column: Column) -> &mut u16 {
        match column {
            Column::Id => &mut self.id,
            Column::State => &mut self.state,
            Column::Progress => &mut self.progress,
            Column::Actions => &mut self.actions,
        }
    }

    pub fn get(self, column: Column) -> u32 {
        u32::from(match column {
            Column::Id => self.id,
            Column::State => self.state,
            Column::Progress => self.progress,
            Column::Actions => self.actions,
        })
    }

    pub fn adjust(&mut self, column: Column, delta: i16) -> bool {
        let (low, high) = Self::range(column);
        let slot = self.slot(column);
        let next = slot.saturating_add_signed(delta).clamp(low, high);
        let changed = next != *slot;
        *slot = next;
        changed
    }

    fn sanitized(mut self) -> Self {
        for column in [Column::Id, Column::State, Column::Progress, Column::Actions] {
            self.adjust(column, 0);
        }
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    version: u32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub x: Option<f32>,
    #[serde(default)]
    pub y: Option<f32>,
    #[serde(default)]
    pub columns: Widths,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            version: VERSION,
            width: 1120.,
            height: 740.,
            x: None,
            y: None,
            columns: Widths::default(),
        }
    }
}

fn side(value: f32, min: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, MAX_SIDE)
    } else {
        fallback
    }
}

fn offset(value: Option<f32>) -> Option<f32> {
    value.filter(|v| v.is_finite() && v.abs() <= MAX_OFFSET)
}

impl Layout {
    pub fn load(state: &Path) -> Self {
        let path = state.join(FILE);
        fs::symlink_metadata(&path)
            .ok()
            .filter(|meta| meta.is_file() && meta.len() <= MAX_BYTES)
            .and_then(|_| fs::read(&path).ok())
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .filter(|layout| layout.version == VERSION)
            .map(Self::sanitized)
            .unwrap_or_default()
    }

    fn sanitized(self) -> Self {
        let fallback = Self::default();
        let (x, y) = match (offset(self.x), offset(self.y)) {
            (Some(x), Some(y)) => (Some(x), Some(y)),
            _ => (None, None),
        };
        Self {
            version: VERSION,
            width: side(self.width, MIN.width, fallback.width),
            height: side(self.height, MIN.height, fallback.height),
            x,
            y,
            columns: self.columns.sanitized(),
        }
    }

    pub fn save(&self, state: &Path) -> Result<(), Error> {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .recursive(true)
            .create(state)
            .map_err(|_| Error::Store)?;
        let bytes = serde_json::to_vec_pretty(&self.sanitized()).map_err(|_| Error::Store)?;
        let mut file = tempfile::NamedTempFile::new_in(state).map_err(|_| Error::Store)?;
        file.write_all(&bytes).map_err(|_| Error::Store)?;
        file.as_file().sync_all().map_err(|_| Error::Store)?;
        file.persist(state.join(FILE)).map_err(|_| Error::Store)?;
        Ok(())
    }

    pub fn resized(&mut self, size: Size) {
        self.width = side(size.width, MIN.width, self.width);
        self.height = side(size.height, MIN.height, self.height);
    }

    pub fn moved(&mut self, point: Point) {
        self.x = offset(Some(point.x));
        self.y = offset(Some(point.y));
        if self.x.is_none() || self.y.is_none() {
            self.x = None;
            self.y = None;
        }
    }

    pub fn window(&self) -> window::Settings {
        let position = match (self.x, self.y) {
            (Some(x), Some(y)) => window::Position::Specific(Point::new(x, y)),
            _ => window::Position::Default,
        };
        window::Settings {
            size: Size::new(self.width, self.height),
            min_size: Some(MIN),
            position,
            ..window::Settings::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_sanitizes_geometry() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        assert_eq!(Layout::load(&state), Layout::default());
        let mut layout = Layout::default();
        layout.resized(Size::new(1400., 100.));
        layout.moved(Point::new(-20., 40.));
        assert!(layout.columns.adjust(Column::Progress, 1000));
        assert!(!layout.columns.adjust(Column::Progress, 10));
        layout.save(&state).unwrap();
        let loaded = Layout::load(&state);
        assert_eq!(loaded, layout);
        assert_eq!((loaded.width, loaded.height), (1400., 600.));
        assert_eq!(loaded.columns.get(Column::Progress), 360);
        let settings = loaded.window();
        assert!(matches!(
            settings.position,
            window::Position::Specific(Point { x, y }) if (x, y) == (-20., 40.)
        ));
        layout.moved(Point::new(f32::NAN, 3.));
        assert_eq!((layout.x, layout.y), (None, None));
    }

    #[test]
    fn rejects_corrupt_or_hostile_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        fs::write(&path, b"{\"version\":1,\"width\":1e9,\"height\":-4,\"x\":5,\"y\":1e12,\"columns\":{\"id\":1,\"state\":999,\"progress\":150,\"actions\":192}}").unwrap();
        let loaded = Layout::load(dir.path());
        assert_eq!((loaded.width, loaded.height), (MAX_SIDE, MIN.height));
        assert_eq!((loaded.x, loaded.y), (None, None));
        assert_eq!((loaded.columns.id, loaded.columns.state), (40, 240));
        fs::write(&path, b"{\"version\":2,\"width\":1000,\"height\":700}").unwrap();
        assert_eq!(Layout::load(dir.path()), Layout::default());
        fs::write(&path, vec![b' '; 20_000]).unwrap();
        assert_eq!(Layout::load(dir.path()), Layout::default());
    }
}
