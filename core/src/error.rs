use std::fmt;

#[derive(Debug, Clone)]
pub struct CoreError(pub String);

pub type Result<T> = std::result::Result<T, CoreError>;

impl CoreError {
    pub fn new(msg: impl Into<String>) -> Self {
        CoreError(msg.into())
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CoreError {}

impl From<std::io::Error> for CoreError {
    fn from(e: std::io::Error) -> Self {
        CoreError(format!("io: {e}"))
    }
}

impl From<serde_json::Error> for CoreError {
    fn from(e: serde_json::Error) -> Self {
        CoreError(format!("json: {e}"))
    }
}

impl From<ureq::Error> for CoreError {
    fn from(e: ureq::Error) -> Self {
        CoreError(format!("http: {e}"))
    }
}
