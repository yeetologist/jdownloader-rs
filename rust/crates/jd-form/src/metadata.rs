use crate::InputField;

pub const TYPE_VALUE: &str = "<INPUTFIELD:TYPEVALUE>";
pub const CHECKED: &str = "<INPUTFIELD:CHECKED>";
pub const DISABLED: &str = "<INPUTFIELD:DISABLED>";

const INPUT_TYPES: [&str; 21] = [
    "BUTTON", "CHECKBOX", "COLOR", "DATE", "EMAIL", "FILE", "HIDDEN", "IMAGE", "MONTH", "NUMBER",
    "PASSWORD", "RADIO", "RANGE", "RESET", "SEARCH", "SUBMIT", "TEL", "TEXT", "TIME", "URL",
    "WEEK",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Element {
    Button,
    InputField,
    Select,
    TextArea,
    Unknown,
}

impl Element {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Button => "BUTTON",
            Self::InputField => "INPUTFIELD",
            Self::Select => "SELECT",
            Self::TextArea => "TEXTAREA",
            Self::Unknown => "UNKNOWN",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ElementType {
    Button(&'static str),
    Input(&'static str),
    Select,
    TextArea,
    Unknown {
        element: Option<String>,
        kind: Option<String>,
    },
}

impl ElementType {
    #[must_use]
    pub fn parse(element: Option<&str>, kind: Option<&str>) -> Self {
        let upper = kind.map(str::to_ascii_uppercase);
        let tag = element.map(str::to_ascii_lowercase);
        match tag.as_deref() {
            Some("button") => Self::Button(match upper.as_deref() {
                Some("RESET") => "RESET",
                Some("BUTTON") => "BUTTON",
                _ => "SUBMIT",
            }),
            Some("input") => {
                match INPUT_TYPES
                    .iter()
                    .find(|name| Some(**name) == upper.as_deref())
                {
                    Some(name) => Self::Input(name),
                    None => Self::unknown(element, kind),
                }
            }
            Some("select") => Self::Select,
            Some("textarea") => Self::TextArea,
            _ => Self::unknown(element, kind),
        }
    }

    fn unknown(element: Option<&str>, kind: Option<&str>) -> Self {
        Self::Unknown {
            element: element.map(str::to_owned),
            kind: kind.map(str::to_owned),
        }
    }

    #[must_use]
    pub fn element_kind(&self) -> Element {
        match self {
            Self::Button(_) => Element::Button,
            Self::Input(_) => Element::InputField,
            Self::Select => Element::Select,
            Self::TextArea => Element::TextArea,
            Self::Unknown { .. } => Element::Unknown,
        }
    }

    #[must_use]
    pub fn element(&self) -> Option<&str> {
        match self {
            Self::Unknown { element, .. } => element.as_deref(),
            known => Some(known.element_kind().name()),
        }
    }

    #[must_use]
    pub fn kind(&self) -> Option<&str> {
        match self {
            Self::Button(name) | Self::Input(name) => Some(name),
            Self::Select => Some("SELECT"),
            Self::TextArea => Some("TEXTAREA"),
            Self::Unknown { kind, .. } => kind.as_deref(),
        }
    }

    #[must_use]
    pub fn is_submit(&self) -> bool {
        matches!(self, Self::Button("SUBMIT") | Self::Input("SUBMIT"))
    }

    #[must_use]
    pub fn is_file(&self) -> bool {
        matches!(self, Self::Input("FILE"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedField {
    pub field: InputField,
    pub element_type: ElementType,
    pub properties: Vec<(String, String)>,
}

impl ParsedField {
    #[must_use]
    pub fn is_submit_type(&self) -> bool {
        self.element_type.is_submit()
    }

    #[must_use]
    pub fn property(&self, key: &str) -> Option<&str> {
        self.properties
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    #[must_use]
    pub fn contains_property(&self, key: &str) -> bool {
        self.property(key).is_some()
    }

    #[must_use]
    pub fn is_unchecked(&self) -> bool {
        self.property(CHECKED) == Some("false")
    }

    #[must_use]
    pub fn select_options(&self) -> Vec<&str> {
        (0..)
            .map_while(|index| self.property(&format!("<SELECT:VALUE:{index}>")))
            .collect()
    }

    pub(crate) fn put_property(&mut self, key: String, value: String) {
        match self.properties.iter_mut().find(|(name, _)| *name == key) {
            Some(entry) => entry.1 = value,
            None => self.properties.push((key, value)),
        }
    }
}
