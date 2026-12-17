use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(
    Clone, Copy, Debug, Default, Eq, PartialEq, Hash, Ord, PartialOrd, Serialize, Deserialize,
)]
#[repr(i32)]
pub enum Priority {
    Lowest = -3,
    Lower = -2,
    Low = -1,
    #[default]
    Default = 0,
    High = 1,
    Higher = 2,
    Highest = 3,
}

impl Priority {
    pub const ALL: [Self; 7] = [
        Self::Highest,
        Self::Higher,
        Self::High,
        Self::Default,
        Self::Low,
        Self::Lower,
        Self::Lowest,
    ];

    #[must_use]
    pub const fn from_signed(value: i32) -> Self {
        match value {
            ..=-3 => Self::Lowest,
            -2 => Self::Lower,
            -1 => Self::Low,
            0 => Self::Default,
            1 => Self::High,
            2 => Self::Higher,
            3.. => Self::Highest,
        }
    }

    #[must_use]
    pub const fn as_signed(self) -> i32 {
        self as i32
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Highest => "Highest",
            Self::Higher => "Higher",
            Self::High => "High",
            Self::Default => "Default",
            Self::Low => "Low",
            Self::Lower => "Lower",
            Self::Lowest => "Lowest",
        }
    }
}

impl fmt::Display for Priority {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[must_use]
pub const fn effective(link: Priority, package: Priority) -> Priority {
    match link {
        Priority::Default => package,
        explicit => explicit,
    }
}

#[must_use]
pub fn sort_activation_requests<T>(
    items: Vec<T>,
    priorities: impl Fn(&T) -> (Priority, Priority),
) -> Vec<T> {
    let mut buckets: [Vec<T>; 7] = std::array::from_fn(|_| Vec::new());
    for item in items {
        let (link, package) = priorities(&item);
        let idx = match effective(link, package) {
            Priority::Highest => 0,
            Priority::Higher => 1,
            Priority::High => 2,
            Priority::Default => 3,
            Priority::Low => 4,
            Priority::Lower => 5,
            Priority::Lowest => 6,
        };
        buckets[idx].push(item);
    }
    let mut out = Vec::new();
    for mut bucket in buckets {
        out.append(&mut bucket);
    }
    out
}
